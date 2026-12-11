//! Integration tests: identity discovery. Sending is in `drafts_sync.rs`.

use neverlight_mail_core::submit;
use neverlight_mail_test_support::connect_client;

#[tokio::test]
async fn fetches_identities() {
    let (_session, client) = connect_client().await;

    let identities = submit::get_identities(&client)
        .await
        .expect("get_identities failed");

    assert!(!identities.is_empty(), "should have at least one identity");

    eprintln!("Identities ({}):", identities.len());
    for id in &identities {
        eprintln!("  {} — {} <{}>", id.id, id.name, id.email);
    }
}
