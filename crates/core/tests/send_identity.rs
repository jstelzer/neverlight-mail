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

/// The vacation response (#178): turned on with a window, subject and
/// text, read back as saved, then put back as it was.
#[tokio::test]
async fn the_vacation_response_is_saved_and_read_back() {
    use neverlight_mail_core::vacation::{self, AutoReply, VacationResponse};

    let (_session, client) = connect_client().await;
    let before = vacation::get(&client)
        .await
        .expect("get")
        .expect("the server offers no vacation response");

    let from: jiff::Timestamp = "2030-07-01T08:00:00Z".parse().unwrap();
    let away = VacationResponse {
        reply: AutoReply::On,
        from: Some(from),
        until: Some(from + jiff::SignedDuration::from_hours(24 * 14)),
        subject: Some("[neverlight test] Away".into()),
        text: "Back in two weeks.\n".into(),
    };
    vacation::set(&client, &away).await.expect("set");
    let read = vacation::get(&client).await.expect("get").expect("offered");
    vacation::set(&client, &before).await.expect("put back");

    assert_eq!(read, away);
}
