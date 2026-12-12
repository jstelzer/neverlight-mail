//! Where every HTTP client in the workspace starts, so TLS trust and
//! redirects are decided in one place.
//!
//! **Redirects stay within the origin** (#16). reqwest's default follows up
//! to 10 redirects anywhere, dropping `Authorization` when one leaves the
//! origin, but nothing else: a 307 or 308 sends the request's body again,
//! to the other site. For the token endpoint, that body is the
//! authorization code and the PKCE verifier, or the refresh token. And the
//! client takes the other site's answer as the server's. So a redirect is
//! followed only within the first request's origin (scheme, host, port);
//! one that leaves it isn't, and the 3xx comes back to the caller
//! ([`redirect_target`] names where it pointed).
//!
//! The token and registration endpoints follow none at all (`exchange.rs`,
//! `registration.rs`), and discovery none either (`discovery.rs`): what
//! draft-ietf-mailmaint-oauth-public-08 §3.1 requires for metadata. The
//! draft says nothing about the token and registration endpoints, nor do
//! RFC 6749 or RFC 9700: 9700 §4.12 forbids an authorization server's 307
//! of the user's browser, not a client following one on the back channel.

use reqwest::redirect::{Attempt, Policy};

/// At most this many redirects within the origin, like reqwest's default.
const MAX_REDIRECTS: usize = 10;

/// A `reqwest` client builder that follows redirects within the origin
/// only (see above) and trusts the bundled public roots (webpki-roots) and,
/// only in builds with the `test-ca` feature, the CA in
/// `NEVERLIGHT_MAIL_TEST_CA_PEM`. `just test-stalwart` uses that for its
/// throwaway server's certificate. Shipped builds never enable the feature.
pub fn http_client_builder() -> reqwest::ClientBuilder {
    trust_test_ca(reqwest::Client::builder().redirect(Policy::custom(within_origin)))
}

fn within_origin(attempt: Attempt<'_>) -> reqwest::redirect::Action {
    let Some(first) = attempt.previous().first() else {
        return attempt.stop();
    };
    if first.origin() != attempt.url().origin() {
        return attempt.stop();
    }
    if attempt.previous().len() > MAX_REDIRECTS {
        return attempt.error("too many redirects");
    }
    attempt.follow()
}

/// Where a redirect that wasn't followed pointed, for an error message: the
/// origin only, never the path or query (they can carry codes or tickets).
pub fn redirect_target(resp: &reqwest::Response) -> String {
    resp.headers()
        .get(reqwest::header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|l| resp.url().join(l).ok())
        .map(|u| u.origin().ascii_serialization())
        .unwrap_or_else(|| "an unknown site".into())
}

#[cfg(not(feature = "test-ca"))]
fn trust_test_ca(builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    builder
}

#[cfg(feature = "test-ca")]
fn trust_test_ca(builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    let Ok(pem) = std::env::var("NEVERLIGHT_MAIL_TEST_CA_PEM") else {
        return builder;
    };
    match reqwest::Certificate::from_pem(pem.as_bytes()) {
        Ok(ca) => builder.add_root_certificate(ca),
        Err(e) => {
            log::error!("NEVERLIGHT_MAIL_TEST_CA_PEM is not a PEM certificate: {e}");
            builder
        }
    }
}

#[cfg(test)]
#[path = "http_tests.rs"]
mod tests;
