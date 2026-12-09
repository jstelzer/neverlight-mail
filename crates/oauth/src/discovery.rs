//! OAuth metadata discovery per RFC 9728 (protected resource metadata)
//! and RFC 8414 (authorization server metadata).

use crate::types::{Discovered, OAuthError, OAuthMetadata};

/// Discover OAuth authorization server metadata from a protected resource URL.
///
/// Discovery chain:
/// 1. Find the resource metadata (RFC 9728): the `resource_metadata` URL from
///    the `WWW-Authenticate` header of a 401 to an unauthenticated GET of
///    `resource_url` (Fastmail), else the well-known locations built from
///    `resource_url` (Stalwart serves the JMAP session without auth).
/// 2. Take the resource identifier (`resource`) and `authorization_servers[0]`
///    from it.
/// 3. GET `{issuer}/.well-known/oauth-authorization-server` -> `OAuthMetadata`
pub async fn discover_oauth_metadata(resource_url: &str) -> Result<Discovered, OAuthError> {
    let http = crate::http_client_builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(15))
        .build()?;

    // Steps 1 and 2: resource metadata -> issuer
    let found = discover_resource(&http, resource_url).await?;

    // Step 3: Fetch authorization server metadata
    let metadata = fetch_as_metadata(&http, &found.issuer).await?;

    // RFC 9728 requires `resource`; fall back to the URL we were given.
    let resource = found.resource.unwrap_or_else(|| {
        log::warn!("Resource metadata has no `resource`; using {resource_url}");
        resource_url.to_string()
    });
    Ok(Discovered { resource, metadata })
}

/// The parts of protected resource metadata (RFC 9728) we use.
struct ResourceMetadata {
    resource: Option<String>,
    issuer: String,
}

/// Steps 1 and 2: try each resource metadata location in turn and return the
/// first that parses.
async fn discover_resource(
    http: &reqwest::Client,
    resource_url: &str,
) -> Result<ResourceMetadata, OAuthError> {
    let mut candidates = Vec::new();
    match challenge_metadata_url(http, resource_url).await? {
        Challenge::MetadataUrl(url) if same_origin(&url, resource_url) => candidates.push(url),
        Challenge::MetadataUrl(url) => log::warn!(
            "Ignoring resource_metadata {url}: not on the origin of {resource_url}; trying the well-known locations"
        ),
        Challenge::NotOffered(why) => log::info!("{why}; trying the well-known locations"),
    }
    candidates.extend(well_known_resource_metadata_urls(resource_url)?);

    // RFC 9728 §3.3: metadata whose `resource` isn't the resource we asked
    // about must not be used.
    let mut failures = Vec::new();
    for url in candidates {
        match fetch_resource_metadata(http, &url).await {
            Ok(found) => match &found.resource {
                Some(r) if !same_resource(r, resource_url) => {
                    failures.push(format!("{url}: names resource {r}, not {resource_url}"));
                }
                _ => return Ok(found),
            },
            Err(e) => failures.push(format!("{url}: {e}")),
        }
    }
    Err(OAuthError::Discovery(format!(
        "No resource metadata for {resource_url} ({})",
        failures.join("; ")
    )))
}

/// What an unauthenticated GET of the resource said about its metadata.
enum Challenge {
    /// A 401 naming the metadata URL.
    MetadataUrl(String),
    /// Anything else, and why.
    NotOffered(String),
}

/// Step 1: GET the resource URL without auth, parse `WWW-Authenticate` for resource metadata.
async fn challenge_metadata_url(
    http: &reqwest::Client,
    resource_url: &str,
) -> Result<Challenge, OAuthError> {
    let resp = http.get(resource_url).send().await?;

    if resp.status() != reqwest::StatusCode::UNAUTHORIZED {
        return Ok(Challenge::NotOffered(format!(
            "unauthenticated GET {resource_url} returned {}",
            resp.status()
        )));
    }

    let Some(www_auth) = resp
        .headers()
        .get("www-authenticate")
        .and_then(|v| v.to_str().ok())
    else {
        return Ok(Challenge::NotOffered(format!(
            "401 from {resource_url} has no WWW-Authenticate header"
        )));
    };

    // Parse: Bearer resource_metadata="https://..."
    Ok(match parse_resource_metadata_url(www_auth) {
        Ok(url) => Challenge::MetadataUrl(url),
        Err(e) => Challenge::NotOffered(e.to_string()),
    })
}

/// Whether two URLs name the same resource: same scheme, host, port
/// (defaults filled in), query, and path apart from a trailing `/`.
fn same_resource(a: &str, b: &str) -> bool {
    let (Ok(a), Ok(b)) = (reqwest::Url::parse(a), reqwest::Url::parse(b)) else {
        return false;
    };
    a.scheme() == b.scheme()
        && a.host_str() == b.host_str()
        && a.port_or_known_default() == b.port_or_known_default()
        && a.path().trim_end_matches('/') == b.path().trim_end_matches('/')
        && a.query() == b.query()
}

/// Whether two URLs share scheme, host and port.
fn same_origin(a: &str, b: &str) -> bool {
    let (Ok(a), Ok(b)) = (reqwest::Url::parse(a), reqwest::Url::parse(b)) else {
        return false;
    };
    a.origin() == b.origin()
}

/// RFC 9728 §3.1 well-known locations for a resource URL: the suffix goes
/// between the authority and the path. Path-specific first, then the origin.
///   `https://host/jmap/session` →
///   `https://host/.well-known/oauth-protected-resource/jmap/session`,
///   `https://host/.well-known/oauth-protected-resource`
fn well_known_resource_metadata_urls(resource_url: &str) -> Result<Vec<String>, OAuthError> {
    let parsed = reqwest::Url::parse(resource_url).map_err(|e| {
        OAuthError::Discovery(format!("Invalid resource URL '{resource_url}': {e}"))
    })?;
    let origin = parsed.origin().ascii_serialization();
    let root = format!("{origin}/.well-known/oauth-protected-resource");
    let path = parsed.path().trim_matches('/');

    if path.is_empty() {
        Ok(vec![root])
    } else {
        Ok(vec![format!("{root}/{path}"), root])
    }
}

/// Parse `resource_metadata` from a `WWW-Authenticate: Bearer` header value.
fn parse_resource_metadata_url(www_auth: &str) -> Result<String, OAuthError> {
    // Look for resource_metadata="<url>" in the header value
    let needle = "resource_metadata=\"";
    let start = www_auth.find(needle).ok_or_else(|| {
        OAuthError::Discovery(format!(
            "WWW-Authenticate header missing resource_metadata: {www_auth}"
        ))
    })? + needle.len();

    let rest = &www_auth[start..];
    let end = rest
        .find('"')
        .ok_or_else(|| OAuthError::Discovery("Unterminated resource_metadata value".into()))?;

    Ok(rest[..end].to_string())
}

/// Step 2: Fetch protected resource metadata (RFC 9728): its identifier and issuer.
async fn fetch_resource_metadata(
    http: &reqwest::Client,
    url: &str,
) -> Result<ResourceMetadata, OAuthError> {
    let resp = http.get(url).send().await?;

    if !resp.status().is_success() {
        return Err(OAuthError::Discovery(format!(
            "Resource metadata HTTP {}",
            resp.status()
        )));
    }

    let body: serde_json::Value = resp.json().await?;

    let servers = body
        .get("authorization_servers")
        .and_then(|v| v.as_array())
        .ok_or_else(|| {
            OAuthError::Discovery("Missing authorization_servers in resource metadata".into())
        })?;

    let issuer = servers
        .first()
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| OAuthError::Discovery("Empty authorization_servers array".into()))?;
    let resource = body
        .get("resource")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    Ok(ResourceMetadata { resource, issuer })
}

/// Step 3: Fetch authorization server metadata (RFC 8414).
///
/// Per RFC 8414 §3, the well-known URI is constructed by inserting
/// `/.well-known/oauth-authorization-server` after the host (and port),
/// followed by the issuer path. For example:
///   `https://example.com/oauth2/default` →
///   `https://example.com/.well-known/oauth-authorization-server/oauth2/default`
async fn fetch_as_metadata(
    http: &reqwest::Client,
    issuer: &str,
) -> Result<OAuthMetadata, OAuthError> {
    let url = build_as_metadata_url(issuer)?;

    let resp = http.get(&url).send().await?;

    if !resp.status().is_success() {
        return Err(OAuthError::Discovery(format!(
            "AS metadata HTTP {} from {url}",
            resp.status()
        )));
    }

    let metadata: OAuthMetadata = resp
        .json()
        .await
        .map_err(|e| OAuthError::Discovery(format!("Failed to parse AS metadata: {e}")))?;

    // Validate issuer matches
    if metadata.issuer.trim_end_matches('/') != issuer.trim_end_matches('/') {
        return Err(OAuthError::IssuerMismatch {
            expected: issuer.to_string(),
            actual: Some(metadata.issuer.clone()),
        });
    }

    Ok(metadata)
}

/// Build the RFC 8414 well-known URL for an issuer.
///
/// The well-known suffix is inserted between the authority and the issuer path:
///   `https://host/path` → `https://host/.well-known/oauth-authorization-server/path`
fn build_as_metadata_url(issuer: &str) -> Result<String, OAuthError> {
    let parsed = reqwest::Url::parse(issuer)
        .map_err(|e| OAuthError::Discovery(format!("Invalid issuer URL '{issuer}': {e}")))?;

    let scheme = parsed.scheme();
    let host = parsed
        .host_str()
        .ok_or_else(|| OAuthError::Discovery(format!("Issuer URL has no host: {issuer}")))?;
    let origin = match parsed.port() {
        Some(port) => format!("{scheme}://{host}:{port}"),
        None => format!("{scheme}://{host}"),
    };
    let path = parsed.path().trim_matches('/');

    if path.is_empty() {
        Ok(format!("{origin}/.well-known/oauth-authorization-server"))
    } else {
        Ok(format!(
            "{origin}/.well-known/oauth-authorization-server/{path}"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_resource_metadata_url_from_www_authenticate() {
        let header = r#"Bearer resource_metadata="https://api.fastmail.com/.well-known/oauth-protected-resource""#;
        let url = parse_resource_metadata_url(header).unwrap();
        assert_eq!(
            url,
            "https://api.fastmail.com/.well-known/oauth-protected-resource"
        );
    }

    #[test]
    fn parses_resource_metadata_with_extra_params() {
        let header =
            r#"Bearer realm="jmap", resource_metadata="https://example.com/meta", scope="mail""#;
        let url = parse_resource_metadata_url(header).unwrap();
        assert_eq!(url, "https://example.com/meta");
    }

    #[test]
    fn rejects_missing_resource_metadata() {
        let header = "Bearer realm=\"jmap\"";
        assert!(parse_resource_metadata_url(header).is_err());
    }

    #[test]
    fn same_resource_ignores_a_trailing_slash_and_default_ports() {
        assert!(same_resource(
            "https://api.fastmail.com/jmap/session",
            "https://api.fastmail.com:443/jmap/session/"
        ));
    }

    #[test]
    fn same_resource_rejects_other_schemes_hosts_and_paths() {
        let ours = "https://mail.example.com/jmap/session";
        assert!(!same_resource("http://mail.example.com/jmap/session", ours));
        assert!(!same_resource(
            "https://evil.example.com/jmap/session",
            ours
        ));
        assert!(!same_resource("https://mail.example.com/jmap", ours));
        assert!(!same_resource("not a url", ours));
    }

    #[test]
    fn same_origin_compares_scheme_host_and_port() {
        assert!(same_origin(
            "https://api.fastmail.com/.well-known/oauth-protected-resource/jmap/session",
            "https://api.fastmail.com/jmap/session"
        ));
        assert!(!same_origin(
            "https://evil.example.com/.well-known/oauth-protected-resource",
            "https://api.fastmail.com/jmap/session"
        ));
    }

    #[test]
    fn well_known_resource_metadata_urls_try_the_path_then_the_origin() {
        let urls =
            well_known_resource_metadata_urls("http://127.0.0.1:18080/jmap/session").unwrap();
        assert_eq!(
            urls,
            [
                "http://127.0.0.1:18080/.well-known/oauth-protected-resource/jmap/session",
                "http://127.0.0.1:18080/.well-known/oauth-protected-resource",
            ]
        );
    }

    #[test]
    fn well_known_resource_metadata_url_for_a_bare_origin() {
        let urls = well_known_resource_metadata_urls("https://mail.example.com/").unwrap();
        assert_eq!(
            urls,
            ["https://mail.example.com/.well-known/oauth-protected-resource"]
        );
    }

    #[test]
    fn builds_as_metadata_url_no_path() {
        let url = build_as_metadata_url("https://auth.example.com").unwrap();
        assert_eq!(
            url,
            "https://auth.example.com/.well-known/oauth-authorization-server"
        );
    }

    #[test]
    fn builds_as_metadata_url_with_trailing_slash() {
        let url = build_as_metadata_url("https://auth.example.com/").unwrap();
        assert_eq!(
            url,
            "https://auth.example.com/.well-known/oauth-authorization-server"
        );
    }

    #[test]
    fn builds_as_metadata_url_with_path() {
        let url = build_as_metadata_url("https://example.com/oauth2/default").unwrap();
        assert_eq!(
            url,
            "https://example.com/.well-known/oauth-authorization-server/oauth2/default"
        );
    }

    #[test]
    fn builds_as_metadata_url_with_port_and_path() {
        let url = build_as_metadata_url("https://example.com:8443/tenant/v2").unwrap();
        assert_eq!(
            url,
            "https://example.com:8443/.well-known/oauth-authorization-server/tenant/v2"
        );
    }
}
