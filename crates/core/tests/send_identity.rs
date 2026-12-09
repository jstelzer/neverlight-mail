//! Integration tests: identity discovery and email sending.

mod common;

use common::{connect_as, connect_client, skip_if_no_env};
use neverlight_mail_core::address::Recipient;
use neverlight_mail_core::{email, mailbox, submit};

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

#[tokio::test]
async fn send_test_email() {
    skip_if_no_env!();
    if std::env::var("NEVERLIGHT_MAIL_TEST_SEND").as_deref() != Ok("true") {
        eprintln!("SKIP: NEVERLIGHT_MAIL_TEST_SEND not set to 'true'");
        return;
    }

    let (_session, client) = connect_client().await;
    let user = std::env::var("NEVERLIGHT_MAIL_USER").unwrap();

    let folders = mailbox::fetch_all(&client).await.expect("fetch_all");
    let drafts_id = mailbox::find_by_role(&folders, "drafts").expect("no drafts");
    let sent_id = mailbox::find_by_role(&folders, "sent").expect("no sent");

    let identities = submit::get_identities(&client).await.expect("identities");
    let identity = &identities[0];

    let req = submit::SendRequest {
        identity_id: &identity.id,
        from: &identity.email,
        to: &[Recipient::new(user.clone())],
        cc: &[],
        subject: "[neverlight-mail-core test] Integration test email",
        text_body: "This is an automated test email from neverlight-mail-core integration tests.\n\nIf you see this, EmailSubmission/set is working.",
        html_body: None,
        drafts_mailbox_id: &drafts_id,
        sent_mailbox_id: &sent_id,
        in_reply_to: None,
        references: None,
        attachments: &[],
    };

    let email_id = submit::send(&client, &req).await.expect("send failed");

    assert!(!email_id.is_empty(), "should return created email ID");
    eprintln!("Sent test email: id={email_id}");
}

/// Send from the signed-in user to `NEVERLIGHT_MAIL_TEST_RECIPIENT`. With
/// `NEVERLIGHT_MAIL_TEST_RECIPIENT_TOKEN` (the recipient's password or token)
/// it also signs in as the recipient and waits for the message to arrive.
///
/// Nothing is sent unless both NEVERLIGHT_MAIL_TEST_SEND=true and a recipient
/// are set. `just test-stalwart` sets them to a local account
/// (bob@neverlight.test), so delivery never leaves the container.
#[tokio::test]
async fn send_to_recipient() {
    skip_if_no_env!();
    if std::env::var("NEVERLIGHT_MAIL_TEST_SEND").as_deref() != Ok("true") {
        eprintln!("SKIP: NEVERLIGHT_MAIL_TEST_SEND not set to 'true'");
        return;
    }
    let Ok(recipient) = std::env::var("NEVERLIGHT_MAIL_TEST_RECIPIENT") else {
        eprintln!("SKIP: NEVERLIGHT_MAIL_TEST_RECIPIENT not set");
        return;
    };

    let (_session, client) = connect_client().await;
    let user = std::env::var("NEVERLIGHT_MAIL_USER").expect("NEVERLIGHT_MAIL_USER");

    let folders = mailbox::fetch_all(&client).await.expect("fetch_all");
    let drafts_id = mailbox::find_by_role(&folders, "drafts").expect("no drafts");
    let sent_id = mailbox::find_by_role(&folders, "sent").expect("no sent");

    let identities = submit::get_identities(&client).await.expect("identities");
    let identity = submit::find_identity_for_address(&identities, &user)
        .unwrap_or_else(|| identities.first().expect("no identities"));

    // Unique, so the recipient finds this message and not an earlier run's.
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let subject = format!("[neverlight-mail-core test] delivery {nonce}");

    let to = [Recipient::new(recipient.clone())];
    let req = submit::SendRequest {
        identity_id: &identity.id,
        from: &identity.email,
        to: &to,
        cc: &[],
        subject: &subject,
        text_body: "Automated delivery test from the neverlight-mail-core integration tests.",
        html_body: None,
        drafts_mailbox_id: &drafts_id,
        sent_mailbox_id: &sent_id,
        in_reply_to: None,
        references: None,
        attachments: &[],
    };
    eprintln!("Sending {subject:?} from {} to {recipient}", identity.email);
    let email_id = submit::send(&client, &req).await.expect("send failed");
    assert!(!email_id.is_empty(), "should return created email ID");

    let Ok(recipient_token) = std::env::var("NEVERLIGHT_MAIL_TEST_RECIPIENT_TOKEN") else {
        eprintln!("Not checking delivery: NEVERLIGHT_MAIL_TEST_RECIPIENT_TOKEN not set");
        return;
    };
    let (_session, inbox_client) = connect_as(&recipient, &recipient_token).await;
    let filter = email::SearchFilter {
        subject: Some(subject.clone()),
        ..Default::default()
    };
    for _ in 0..40 {
        let (found, _) = email::search(&inbox_client, &filter, 5)
            .await
            .expect("recipient search failed");
        if let Some(m) = found.iter().find(|m| m.subject == subject) {
            assert!(
                m.from.contains(&identity.email),
                "delivered message should be from {}, got {}",
                identity.email,
                m.from
            );
            eprintln!("Delivered to {recipient}: {} from {}", m.email_id, m.from);
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    panic!("{subject:?} did not reach {recipient} within 10s");
}
