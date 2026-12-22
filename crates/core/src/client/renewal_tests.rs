//! Renewing before expiry, against a recording token endpoint and a store
//! in memory.

use super::*;
use crate::engine::session::JmapSession;
use crate::test_http::{self, serve_each};
use crate::test_secrets::{Memory, answer, tokens};

#[test]
fn a_token_is_renewed_in_the_last_tenth_of_its_life_at_most_five_minutes_early() {
    let now = Instant::now();
    assert_eq!(due_at(now, 3600), now + Duration::from_secs(3300));
    assert_eq!(due_at(now, 600), now + Duration::from_secs(540));
    assert_eq!(due_at(now, 0), now);
}

/// A client signed in as `account`, renewing through `endpoint`.
fn renewing_client(endpoint: &str, store: &'static Memory, expires_in: u64) -> JmapClient {
    let grant = Grant {
        account_id: "acct",
        token_endpoint: endpoint,
        client_id: "client",
        resource: "https://mail.example.com",
        scope: None,
    };
    let base = "http://127.0.0.1:9";
    test_http::client(base, JmapSession::for_test(base))
        .with_renewal(Renewal::after(&grant, store, expires_in))
}

fn leak(store: Memory) -> &'static Memory {
    Box::leak(Box::new(store))
}

#[tokio::test]
async fn a_token_with_life_left_is_used_as_is() {
    let (base, mut bodies) = serve_each(vec![]).await;
    let client = renewing_client(
        &format!("{base}/token"),
        leak(Memory::holding("acct", "r1")),
        3600,
    );

    assert_eq!(client.auth_header().await, "Bearer t");
    assert!(bodies.try_recv().is_err(), "no token request");
}

#[tokio::test]
async fn a_token_about_to_expire_is_renewed_before_the_request() {
    let (base, mut bodies) = serve_each(vec![tokens("a2", "r2")]).await;
    let store = leak(Memory::holding("acct", "r1"));
    let client = renewing_client(&format!("{base}/token"), store, 3600);
    client.renewal.as_ref().unwrap().make_due();

    assert_eq!(client.auth_header().await, "Bearer a2");
    assert_eq!(store.stored("acct").as_deref(), Some("r2"), "stored first");
    assert!(bodies.recv().await.is_some());
    assert!(
        !client.renewal.as_ref().unwrap().due(),
        "due again in ~55 min"
    );
}

#[tokio::test]
async fn requests_that_find_it_due_together_renew_once() {
    let (base, mut bodies) = serve_each(vec![tokens("a2", "r2"), tokens("a3", "r3")]).await;
    let store = leak(Memory::holding("acct", "r1"));
    let client = renewing_client(&format!("{base}/token"), store, 3600);
    client.renewal.as_ref().unwrap().make_due();

    let other = client.clone();
    let (a, b) = tokio::join!(client.auth_header(), other.auth_header());
    assert_eq!((a.as_str(), b.as_str()), ("Bearer a2", "Bearer a2"));
    assert!(bodies.recv().await.is_some());
    assert!(bodies.try_recv().is_err(), "one token request");
    assert_eq!(store.stored("acct").as_deref(), Some("r2"));
}

#[tokio::test]
async fn a_failed_renewal_keeps_the_current_token_and_waits_to_retry() {
    let (base, _bodies) = serve_each(vec![answer("503 Service Unavailable", "{}")]).await;
    let store = leak(Memory::holding("acct", "r1"));
    let client = renewing_client(&format!("{base}/token"), store, 3600);
    client.renewal.as_ref().unwrap().make_due();

    assert_eq!(client.auth_header().await, "Bearer t");
    assert_eq!(store.stored("acct").as_deref(), Some("r1"));
    assert!(
        !client.renewal.as_ref().unwrap().due(),
        "not again until RETRY_AFTER"
    );
}

/// #365: another process gets the current credential and when to stop using
/// it, never the means to renew it; and the credential never shows in Debug.
#[tokio::test]
async fn access_is_the_current_token_until_it_would_be_renewed() {
    let (base, mut bodies) = serve_each(vec![]).await;
    let client = renewing_client(
        &format!("{base}/token"),
        leak(Memory::holding("acct", "r1")),
        3600,
    );
    let before = jiff::Timestamp::now();
    let access = client.access().await;
    assert_eq!(access.authorization, "Bearer t");
    assert_eq!(access.account_id, client.account_id);
    assert!(!access.api_url.is_empty());
    let until = access.valid_until.expect("an OAuth token expires");
    let left = until.duration_since(before).as_secs();
    assert!(
        (3290..=3300).contains(&left),
        "renewal time, 5 min early: {left}"
    );
    assert!(bodies.try_recv().is_err(), "nothing renewed");
    assert!(!format!("{access:?}").contains("Bearer"), "never in Debug");
}

#[tokio::test]
async fn a_token_that_doesnt_expire_has_no_end() {
    let base = "http://127.0.0.1:9";
    let client = test_http::client(base, JmapSession::for_test(base));
    assert_eq!(client.access().await.valid_until, None);
}
