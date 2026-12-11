//! Shared helpers for neverlight-mail-core's integration tests against a live
//! JMAP server. Its own crate, a dev-dependency of core, so each test binary
//! can use any subset without dead-code warnings (#32).
//!
//! Requires environment variables:
//!   NEVERLIGHT_MAIL_JMAP_TOKEN  — Fastmail API token (fmu1-...), or a password for basic auth
//!   NEVERLIGHT_MAIL_USER        — Account email address
//!   NEVERLIGHT_MAIL_SESSION_URL — JMAP session URL (optional; defaults to Fastmail)
//!
//! Sending tests also need NEVERLIGHT_MAIL_TEST_SEND=true; see send_identity.rs.
//!
//! `just test-integration` runs them against Fastmail; `just test-stalwart`
//! against a throwaway local Stalwart server.

use neverlight_mail_core::session::JmapSession;
use neverlight_mail_core::store::CacheHandle;

const FASTMAIL_SESSION_URL: &str = "https://api.fastmail.com/jmap/session";

/// The server under test: `NEVERLIGHT_MAIL_SESSION_URL`, else Fastmail.
pub fn session_url() -> String {
    std::env::var("NEVERLIGHT_MAIL_SESSION_URL")
        .unwrap_or_else(|_| FASTMAIL_SESSION_URL.to_string())
}

/// Return from the test, with a note, unless the server credentials are set.
#[macro_export]
macro_rules! skip_if_no_env {
    () => {
        if std::env::var("NEVERLIGHT_MAIL_JMAP_TOKEN").is_err()
            || std::env::var("NEVERLIGHT_MAIL_USER").is_err()
        {
            eprintln!("SKIP: NEVERLIGHT_MAIL_JMAP_TOKEN or NEVERLIGHT_MAIL_USER not set");
            return;
        }
    };
}
/// Connect as `NEVERLIGHT_MAIL_USER`.
pub async fn connect_client() -> (JmapSession, neverlight_mail_core::client::JmapClient) {
    let token = std::env::var("NEVERLIGHT_MAIL_JMAP_TOKEN").expect("NEVERLIGHT_MAIL_JMAP_TOKEN");
    let user = std::env::var("NEVERLIGHT_MAIL_USER").expect("NEVERLIGHT_MAIL_USER");
    connect_as(&user, &token).await
}

/// Connect as `user`: bearer for a Fastmail API token (`fmu1-`), else basic
/// auth with `token` as the password.
pub async fn connect_as(
    user: &str,
    token: &str,
) -> (JmapSession, neverlight_mail_core::client::JmapClient) {
    let url = session_url();

    if token.starts_with("fmu1-") {
        JmapSession::connect_with_token(&url, token)
            .await
            .expect("Bearer auth failed")
    } else {
        JmapSession::connect_with_basic(&url, user, token)
            .await
            .expect("Basic auth failed")
    }
}

/// An empty cache for one test. In memory: a file would carry sync state
/// from one run to the next, and a server reset (a new test container with
/// the same account id) would answer that state with changes from a mailbox
/// set the cache never saw.
pub fn test_cache() -> CacheHandle {
    CacheHandle::open_in_memory().expect("open cache")
}
