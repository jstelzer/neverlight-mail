//! Integration tests: identity discovery. Sending is in `drafts_sync.rs`.

use neverlight_mail_core::submit;
use neverlight_mail_test_support::{connect_client, skip_if_no_env};

#[tokio::test]
async fn fetches_identities() {
    skip_if_no_env!();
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
