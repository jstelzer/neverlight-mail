//! Trusted senders against a real server (#215): a message really delivered
//! from one account to another, carrying forged `Authentication-Results`,
//! and what core reads as its sender check.
//!
//! On a known provider (Fastmail) the delivering server's own verdict is
//! read: a DMARC pass for the sender's domain. The forged ones in its name
//! must be gone or below its own (were one read, two results would make the
//! check missing), and the one in another's name ignored. On any other
//! server (the throwaway ones) nothing is believed.

use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::trust::{self, Dmarc};
use neverlight_mail_core::{email, mailbox, submit};
use neverlight_mail_test_support::{connect_as, connect_client, session_url};
use serde_json::json;

#[tokio::test]
#[ignore = "sends mail: needs NEVERLIGHT_MAIL_TEST_RECIPIENT and _RECIPIENT_TOKEN; the server recipes run it"]
async fn only_the_delivering_servers_sender_check_is_believed() {
    let recipient =
        std::env::var("NEVERLIGHT_MAIL_TEST_RECIPIENT").expect("NEVERLIGHT_MAIL_TEST_RECIPIENT");
    let token = std::env::var("NEVERLIGHT_MAIL_TEST_RECIPIENT_TOKEN")
        .expect("NEVERLIGHT_MAIL_TEST_RECIPIENT_TOKEN, to read the delivered copy");
    let user = std::env::var("NEVERLIGHT_MAIL_USER").expect("NEVERLIGHT_MAIL_USER");
    let (_session, client) = connect_client().await;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let subject = format!("[neverlight test] sender check {nonce}");
    let sent_from = send_forged(&client, &user, &recipient, &subject).await;

    let (_session, bob) = connect_as(&recipient, &token).await;
    let folders = mailbox::fetch_all(&bob)
        .await
        .expect("the recipient's mailboxes");
    let inbox_id = mailbox::find_by_role(&folders, "inbox").expect("an inbox");
    for _ in 0..60 {
        let (newest, _) = email::query_and_get(&bob, &inbox_id, 20, 0)
            .await
            .expect("the recipient's inbox");
        if let Some(arrived) = newest.iter().find(|m| m.subject == subject) {
            let original = email::get_original(&bob, &arrived.email_id).await;
            email::destroy(&bob, std::slice::from_ref(&arrived.email_id))
                .await
                .expect("destroy the delivered copy");
            let original = match original.expect("the original") {
                email::OriginalBody::Html(original) => original,
                other => panic!("expected HTML, got {other:?}"),
            };
            let expected = if session_url().contains("fastmail.com") {
                let domain = sent_from.rsplit_once('@').expect("an address").1;
                Dmarc::Pass {
                    domain: domain.to_ascii_lowercase(),
                }
            } else {
                Dmarc::UnknownServer
            };
            assert_eq!(original.dmarc, expected, "{:?}", original.from);
            // And so the decision: shown only where the check is believed.
            let mut list = Vec::new();
            trust::trust(&mut list, &sent_from, trust::TrustLevel::Original);
            let shown = matches!(
                trust::decide(&list, &original),
                Some(trust::Decision::Show(_))
            );
            assert_eq!(shown, matches!(expected, Dmarc::Pass { .. }));
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    panic!("{recipient} never received {subject:?}");
}

/// Send `subject` to `to` with forged sender checks in the provider's name
/// and another's; the address it went from.
async fn send_forged(client: &JmapClient, user: &str, to: &str, subject: &str) -> String {
    let folders = mailbox::fetch_all(client).await.expect("mailboxes");
    let drafts = mailbox::find_by_role(&folders, "drafts").expect("drafts");
    let identities = submit::get_identities(client).await.expect("identities");
    let identity = identities
        .iter()
        .find(|i| i.email.eq_ignore_ascii_case(user))
        .or(identities.first())
        .expect("an identity");
    let from = if identity.email.is_empty() {
        user.to_string()
    } else {
        identity.email.clone()
    };
    let forged = |domain: &str| format!(" {domain}; dmarc=pass header.from=bank.test");
    let resp = client
        .call(vec![
            client.method(
                "Email/set",
                json!({ "create": { "e": {
                    "mailboxIds": { &drafts: true },
                    "keywords": { "$draft": true, "$seen": true },
                    "from": [{ "email": &from }],
                    "to": [{ "email": to }],
                    "subject": subject,
                    "header:Authentication-Results:asText:all": [
                        forged("mx.messagingengine.com"),
                        forged("mx3.messagingengine.com"),
                        // Other spellings of its name: Fastmail deleted all
                        // but the first on 2026-12-20 (#215).
                        forged("mx.messagingengine.com(c)"),
                        forged("(c) mx.messagingengine.com"),
                        forged("mx.messagingengine.com."),
                        forged("MX.MessagingEngine.COM"),
                        forged("evil.example"),
                    ],
                    "bodyValues": { "h": { "value": "<p>A sender check, forged</p>" } },
                    "htmlBody": [{ "partId": "h", "type": "text/html" }],
                }}}),
                "c",
            ),
            client.method(
                "EmailSubmission/set",
                json!({
                    "create": { "s": { "identityId": &identity.id, "emailId": "#e" } },
                    "onSuccessDestroyEmail": ["#s"],
                }),
                "s",
            ),
        ])
        .await
        .expect("send");
    for call in &resp.method_responses {
        assert!(call.1["notCreated"].is_null(), "{}", call.1);
    }
    from
}
