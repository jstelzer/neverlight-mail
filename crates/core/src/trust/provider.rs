//! Mail servers whose `Authentication-Results` can be told from a sender's
//! (#215): those known to delete incoming ones in their own name. An
//! account on one is recognized by its JMAP session's host.

/// A provider: the session host's domain, and the authserv-id domain its
/// mail servers write.
struct Provider {
    session_domain: &'static str,
    authserv_domain: &'static str,
}

/// Checked by sending forged headers through each (2026-12-20: Fastmail).
const KNOWN: &[Provider] = &[Provider {
    session_domain: "fastmail.com",
    authserv_domain: "messagingengine.com",
}];

/// The authserv-id domain of the provider `client`'s account is on (by its
/// session URL's host), if known.
pub(crate) fn of_client(client: &crate::engine::client::JmapClient) -> Option<&'static str> {
    let url = reqwest::Url::parse(&client.session_url).ok()?;
    authserv_domain(url.host_str()?)
}

/// The authserv-id domain of the provider at `session_host`, if known.
pub(crate) fn authserv_domain(session_host: &str) -> Option<&'static str> {
    KNOWN
        .iter()
        .find(|p| in_domain(session_host, p.session_domain))
        .map(|p| p.authserv_domain)
}

/// Whether `name` is `domain` or a host in it, case aside.
pub(crate) fn in_domain(name: &str, domain: &str) -> bool {
    let name = name.trim().trim_end_matches('.').to_ascii_lowercase();
    name == domain
        || name
            .strip_suffix(domain)
            .is_some_and(|host| host.ends_with('.'))
}
