//! What draft-ietf-mailmaint-oauth-public-08 requires of a client before it
//! trusts a server: the issuer identifier (§3.1), the server's metadata
//! (§3.2, §3.4), which resource indicator to send and whether a token may go
//! to the resource at all (§5.2, §7.1), the redirect URI to register (§4.2),
//! and the scopes to ask for (§4.1, §4.4, §5.1). No I/O here.

use reqwest::Url;

use crate::types::{OAuthError, OAuthMetadata, ScopeRequest};

/// The scope OpenID Connect servers want before they issue a refresh token.
const OFFLINE_ACCESS: &str = "offline_access";

/// Whether a URL's scheme is safe to send a code or a token to: https.
/// Tests also allow http on the loopback interface, for the recording server
/// (`test_server.rs`); other builds never do.
pub(crate) fn secure(url: &Url) -> bool {
    url.scheme() == "https"
        || (cfg!(test)
            && url.scheme() == "http"
            && url.host_str().is_some_and(|h| h == "127.0.0.1"))
}

/// §3.1: an issuer identifier is an https URL with no userinfo, query or
/// fragment, no `.` or `..` path segment and no percent-encoded unreserved
/// character. Anything else aborts the flow.
pub(crate) fn check_issuer(issuer: &str) -> Result<Url, OAuthError> {
    let bad = |why: &str| {
        Err(OAuthError::Discovery(format!(
            "The issuer identifier {issuer} isn't usable: {why}"
        )))
    };
    let Ok(url) = Url::parse(issuer) else {
        return bad("not a URL");
    };
    if !secure(&url) {
        return bad("not https");
    }
    if !url.username().is_empty() || url.password().is_some() {
        return bad("it has userinfo");
    }
    if issuer.contains('?') {
        return bad("it has a query");
    }
    if issuer.contains('#') {
        return bad("it has a fragment");
    }
    // The parsed URL has already removed dot segments, so read the text.
    let after_scheme = issuer.split_once("://").map_or("", |(_, rest)| rest);
    let path = after_scheme.find('/').map_or("", |i| &after_scheme[i..]);
    if path.split('/').any(|s| s == "." || s == "..") {
        return bad("its path has a . or .. segment");
    }
    if encodes_unreserved(issuer) {
        return bad("it percent-encodes an unreserved character");
    }
    Ok(url)
}

/// Whether `s` has a `%XX` that decodes to an unreserved character
/// (RFC 3986 §2.3), which is never to be encoded.
fn encodes_unreserved(s: &str) -> bool {
    s.as_bytes().windows(3).any(|w| {
        w[0] == b'%'
            && std::str::from_utf8(&w[1..])
                .ok()
                .and_then(|h| u8::from_str_radix(h, 16).ok())
                .is_some_and(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
    })
}

/// §3.2 and §3.4: the metadata names `issuer` exactly, has every required
/// property with the values this profile needs, and every endpoint a code
/// or token goes to is https. Every problem found is reported at once.
pub(crate) fn check_metadata(metadata: &OAuthMetadata, issuer: &str) -> Result<(), OAuthError> {
    if metadata.issuer != issuer {
        return Err(OAuthError::IssuerMismatch {
            expected: issuer.to_string(),
            actual: Some(metadata.issuer.clone()),
        });
    }
    let mut problems = Vec::new();
    let must_include = |list: &[String], value: &str, property: &str| {
        (!list.iter().any(|v| v == value)).then(|| format!("{property} lacks {value}"))
    };
    problems.extend(must_include(
        &metadata.response_types_supported,
        "code",
        "response_types_supported",
    ));
    for grant in ["authorization_code", "refresh_token"] {
        problems.extend(must_include(
            &metadata.grant_types_supported,
            grant,
            "grant_types_supported",
        ));
    }
    problems.extend(must_include(
        &metadata.token_endpoint_auth_methods_supported,
        "none",
        "token_endpoint_auth_methods_supported",
    ));
    problems.extend(must_include(
        &metadata.code_challenge_methods_supported,
        "S256",
        "code_challenge_methods_supported",
    ));
    if metadata.scopes_supported.is_empty() {
        problems.push("no scopes_supported".into());
    }
    if !metadata.authorization_response_iss_parameter_supported {
        problems.push("authorization_response_iss_parameter_supported isn't true".into());
    }
    let endpoints = [
        (
            "registration_endpoint",
            Some(&metadata.registration_endpoint),
        ),
        (
            "authorization_endpoint",
            Some(&metadata.authorization_endpoint),
        ),
        ("token_endpoint", Some(&metadata.token_endpoint)),
        ("revocation_endpoint", metadata.revocation_endpoint.as_ref()),
    ];
    for (property, value) in endpoints {
        let Some(value) = value else { continue };
        if !Url::parse(value).is_ok_and(|u| secure(&u)) {
            problems.push(format!("{property} {value} isn't an https URL"));
        }
    }
    if problems.is_empty() {
        return Ok(());
    }
    Err(OAuthError::Discovery(format!(
        "{issuer} doesn't follow the mail OAuth profile \
         (draft-ietf-mailmaint-oauth-public-08 §3.2): {}",
        problems.join("; ")
    )))
}

/// §5.2 and §7.1: the resource indicator to send for the endpoint at
/// `location`, which is also the check that a token from this server may go
/// there at all.
///
/// With `protected_resources`, it's the entry that matches `location` (same
/// scheme, host and port; the entry's path a prefix of its path at a `/`),
/// the longest if several do; with none matching, the endpoint isn't this
/// server's, and the flow stops. Without the list, it's `location` without
/// query or fragment, if that's https and its host may get the token.
/// -08 allows any host with the issuer's registrable domain; this crate has
/// no Public Suffix List, so it allows only the issuer's own host name
/// (never an IP address), a narrower rule that fails closed (§9).
pub(crate) fn resource_indicator(
    metadata: &OAuthMetadata,
    location: &str,
) -> Result<String, OAuthError> {
    let not_permitted = |why: String| {
        Err(OAuthError::Discovery(format!(
            "{} may not receive tokens from {}: {why}",
            location, metadata.issuer
        )))
    };
    let Ok(mut url) = Url::parse(location) else {
        return not_permitted("not a URL".into());
    };
    if let Some(entries) = &metadata.protected_resources {
        let best = entries
            .iter()
            .filter_map(|e| Some((e, protected_path(e, &url)?)))
            .max_by_key(|(_, path_len)| *path_len);
        return match best {
            Some((entry, _)) => Ok(entry.clone()),
            None => not_permitted(format!(
                "it isn't one of the server's protected_resources ({})",
                entries.join(", ")
            )),
        };
    }
    if !secure(&url) {
        return not_permitted("it isn't https".into());
    }
    let issuer_host = Url::parse(&metadata.issuer)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned));
    // `domain()` is `None` for an IP address.
    let same_host = url
        .domain()
        .is_some_and(|host| host.contains('.') && Some(host) == issuer_host.as_deref());
    if !same_host {
        return not_permitted(
            "the server publishes no protected_resources, and its host isn't the issuer's".into(),
        );
    }
    url.set_query(None);
    url.set_fragment(None);
    Ok(url.to_string())
}

/// If `entry` (a protected_resources value) matches `url` (§5.2), the
/// length of its path, to pick the longest. Hostname entries (non-HTTP
/// protocols) never match a URL.
fn protected_path(entry: &str, url: &Url) -> Option<usize> {
    let entry = Url::parse(entry).ok()?;
    let path = entry.path().trim_end_matches('/');
    let rest = url.path().strip_prefix(path)?;
    let at_boundary = rest.is_empty() || rest.starts_with('/');
    (entry.scheme() == url.scheme()
        && entry.host() == url.host()
        && entry.port_or_known_default() == url.port_or_known_default()
        && at_boundary)
        .then_some(path.len())
}

/// §4.2 and §5.1: a loopback redirect URI is registered without its port
/// (`http://127.0.0.1/callback`); the authorization request adds the port
/// the listener got, which the server must accept. Others are registered as
/// they are.
pub(crate) fn registered_redirect_uri(redirect_uri: &str) -> String {
    let Ok(mut url) = Url::parse(redirect_uri) else {
        return redirect_uri.to_string();
    };
    let loopback =
        url.scheme() == "http" && matches!(url.host_str(), Some("127.0.0.1") | Some("[::1]"));
    if !loopback || url.set_port(None).is_err() {
        return redirect_uri.to_string();
    }
    url.to_string()
}

/// The scopes one sign-in asks for: the consumer's required ones, its
/// optional ones (#176: features, welcome if granted), plus `offline_access`
/// when the server lists it (§4.1, §5.1: OpenID Connect servers issue no
/// refresh token without it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Scopes {
    /// What the consumer needs (e.g. the mail scope).
    required: Vec<String>,
    /// What the consumer would like; asked for whether or not the server's
    /// metadata lists it (Fastmail grants Masked Email without listing it).
    optional: Vec<String>,
    /// Asked for too, but not needed.
    offline_access: bool,
}

impl Scopes {
    pub(crate) fn for_server(metadata: &OAuthMetadata, scope: ScopeRequest<'_>) -> Self {
        let required: Vec<String> = scope
            .required
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let mut optional: Vec<String> = Vec::new();
        for s in scope.optional.split_whitespace() {
            if s != OFFLINE_ACCESS
                && !required.iter().any(|r| r == s)
                && !optional.iter().any(|o| o == s)
            {
                optional.push(s.to_owned());
            }
        }
        let offline_access = !required.iter().any(|s| s == OFFLINE_ACCESS)
            && metadata
                .scopes_supported
                .iter()
                .any(|s| s == OFFLINE_ACCESS);
        Self {
            required,
            optional,
            offline_access,
        }
    }

    /// The scope to register and to authorize.
    pub(crate) fn requested(&self) -> String {
        let mut all = self.required.clone();
        all.extend(self.optional.iter().cloned());
        if self.offline_access {
            all.push(OFFLINE_ACCESS.into());
        }
        all.join(" ")
    }

    /// The optional scopes still asked for, space-separated.
    pub(crate) fn optional(&self) -> String {
        self.optional.join(" ")
    }

    /// These scopes without the optional ones: what to register again with
    /// when a server refuses them (#176).
    pub(crate) fn without_optional(&self) -> Option<Self> {
        if self.optional.is_empty() {
            return None;
        }
        Some(Self {
            optional: Vec::new(),
            ..self.clone()
        })
    }

    /// §4.4: the registration's scope wins. Keep only what the server
    /// registered; without a scope it needs, the sign-in can't work.
    pub(crate) fn registered(self, registered: Option<&str>) -> Result<Self, OAuthError> {
        let Some(registered) = registered else {
            return Ok(self);
        };
        let has = |s: &str| registered.split_whitespace().any(|r| r == s);
        if let Some(missing) = self.required.iter().find(|s| !has(s)) {
            return Err(OAuthError::Registration(format!(
                "The server registered the client without the {missing} scope (it registered \"{registered}\")"
            )));
        }
        Ok(Self {
            offline_access: self.offline_access && has(OFFLINE_ACCESS),
            optional: self.optional.into_iter().filter(|s| has(s)).collect(),
            ..self
        })
    }

    /// Whether the authorization request should carry `prompt=consent`
    /// (§5.1: OpenID Connect wants it with `offline_access`).
    pub(crate) fn wants_consent(&self) -> bool {
        self.offline_access
    }
}

#[cfg(test)]
#[path = "profile_tests.rs"]
mod tests;
