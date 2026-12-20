//! The outbox against a real server (#11): a message queued while the server
//! can't be reached waits, then goes out once it can.

use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::drafts::{self, Draft, DraftId, SendState, outbox};
use neverlight_mail_core::error::Recovery;
use neverlight_mail_core::{email, mailbox, submit, sync};
use neverlight_mail_test_support::{connect_as, connect_client, session_url, test_cache};
use serde_json::{Value, json};

/// Queue a message with the server unreachable, drain (it waits, queued),
/// then drain connected: it's sent, in Sent and out of the outbox. Sends to
/// `NEVERLIGHT_MAIL_TEST_RECIPIENT`; delivery itself is
/// `a_sent_draft_moves_to_sent_and_arrives`'s to check.
#[tokio::test]
#[ignore = "sends mail: needs NEVERLIGHT_MAIL_TEST_RECIPIENT; the server recipes run it"]
async fn a_message_queued_offline_is_sent_after_reconnecting() {
    let recipient =
        std::env::var("NEVERLIGHT_MAIL_TEST_RECIPIENT").expect("NEVERLIGHT_MAIL_TEST_RECIPIENT");
    let user = std::env::var("NEVERLIGHT_MAIL_USER").expect("NEVERLIGHT_MAIL_USER");
    let (session, client) = connect_client().await;
    let account = client.account_id.clone();
    let cache = test_cache();
    sync::sync_mailboxes(&client, &cache, &account)
        .await
        .expect("mailboxes");
    let folders = mailbox::fetch_all(&client).await.expect("fetch mailboxes");
    let sent_id = mailbox::find_by_role(&folders, "sent").expect("sent");

    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let subject = format!("[neverlight test] outbox {nonce}");
    let id = DraftId::new();
    cache
        .save_draft(Draft {
            id: id.clone(),
            account_id: account.clone(),
            from: user,
            to: recipient,
            cc: String::new(),
            bcc: String::new(),
            subject: subject.clone(),
            body: "Queued offline, sent on reconnecting".into(),
            in_reply_to: None,
            references: None,
            responds_to: None,
        })
        .await
        .expect("save");
    outbox::queue(&cache, &id).await.expect("queue");

    // Offline: the same session, but its API at an address nothing answers.
    let mut unreachable = session.clone();
    unreachable.api_url = "http://127.0.0.1:9/jmap/".into();
    let offline = JmapClient::new(session_url(), &unreachable, "Bearer offline".into())
        .expect("offline client");
    let err = outbox::drain(&offline, &cache, &account)
        .await
        .expect_err("nothing can be sent offline");
    assert!(
        matches!(err.recovery(), Recovery::Reconnect | Recovery::RetryLater),
        "{err:?}"
    );
    let waiting = outbox::list(&cache, &account).await.expect("list");
    assert_eq!(waiting.len(), 1, "{waiting:?}");
    assert!(
        matches!(waiting[0].state, SendState::Queued { .. }),
        "{waiting:?}"
    );

    let drained = outbox::drain(&client, &cache, &account)
        .await
        .expect("drain");
    assert_eq!(drained.sent, vec![id.clone()], "{drained:?}");
    assert_eq!(drained.next_attempt_at, None);
    assert!(
        outbox::list(&cache, &account)
            .await
            .expect("list")
            .is_empty()
    );
    assert!(cache.load_draft(id).await.expect("load").is_none());

    // The newest Sent mail, not a search (James's doesn't match the `[`).
    let (newest, _) = email::query_and_get(&client, &sent_id, 20, 0)
        .await
        .expect("Sent");
    let sent = newest
        .iter()
        .find(|m| m.subject == subject)
        .unwrap_or_else(|| panic!("{subject} isn't in Sent"));
    let resp = client
        .call(vec![client.method(
            "Email/get",
            json!({ "ids": [&sent.email_id], "properties": ["keywords"] }),
            "g",
        )])
        .await
        .expect("get");
    let keywords = &resp.method_responses[0].1["list"][0]["keywords"];
    assert!(keywords.get("$draft").is_none(), "{keywords}");
    drafts::destroy_server_copy(&client, &sent.email_id)
        .await
        .expect("clean up the sent copy");
}

/// A message with no From (#128): the drain takes one from the server, its
/// identities' address, else the signed-in username. On Cyrus, alice's one
/// identity has no address, so she sends as her username.
#[tokio::test]
#[ignore = "sends mail: needs NEVERLIGHT_MAIL_TEST_RECIPIENT; the server recipes run it"]
async fn a_message_without_a_from_is_sent_as_the_account() {
    let recipient =
        std::env::var("NEVERLIGHT_MAIL_TEST_RECIPIENT").expect("NEVERLIGHT_MAIL_TEST_RECIPIENT");
    let (_session, client) = connect_client().await;
    let account = client.account_id.clone();
    let cache = test_cache();
    sync::sync_mailboxes(&client, &cache, &account)
        .await
        .expect("mailboxes");
    let folders = mailbox::fetch_all(&client).await.expect("fetch mailboxes");
    let sent_id = mailbox::find_by_role(&folders, "sent").expect("sent");
    let identities = submit::get_identities(&client).await.expect("identities");
    let expected = submit::sender_choices(&[], &identities, &client.signed_in_as())
        .into_iter()
        .next()
        .expect("the server gives the account an address");

    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let subject = format!("[neverlight test] no from {nonce}");
    let id = DraftId::new();
    cache
        .save_draft(Draft {
            id: id.clone(),
            account_id: account.clone(),
            from: String::new(),
            to: recipient,
            cc: String::new(),
            bcc: String::new(),
            subject: subject.clone(),
            body: "Queued with no From".into(),
            in_reply_to: None,
            references: None,
            responds_to: None,
        })
        .await
        .expect("save");
    outbox::queue(&cache, &id).await.expect("queue");
    let drained = outbox::drain(&client, &cache, &account)
        .await
        .expect("drain");
    assert_eq!(drained.sent, vec![id], "{drained:?}");

    let (newest, _) = email::query_and_get(&client, &sent_id, 20, 0)
        .await
        .expect("Sent");
    let sent = newest
        .iter()
        .find(|m| m.subject == subject)
        .unwrap_or_else(|| panic!("{subject} isn't in Sent"));
    assert!(
        sent.from.to_lowercase().contains(&expected.to_lowercase()),
        "sent from {:?}, expected {expected}",
        sent.from
    );
    drafts::destroy_server_copy(&client, &sent.email_id)
        .await
        .expect("clean up the sent copy");
}

/// Bcc (#350): a message only to a blind copy goes out through the outbox and
/// reaches it; the delivered copy has no Bcc header (the server removes it,
/// RFC 8621 §7.5), and the sender's Sent copy keeps it.
#[tokio::test]
#[ignore = "sends mail: needs NEVERLIGHT_MAIL_TEST_RECIPIENT and _RECIPIENT_TOKEN; the server recipes run it"]
async fn a_blind_copy_arrives_without_the_header() {
    let recipient =
        std::env::var("NEVERLIGHT_MAIL_TEST_RECIPIENT").expect("NEVERLIGHT_MAIL_TEST_RECIPIENT");
    let token = std::env::var("NEVERLIGHT_MAIL_TEST_RECIPIENT_TOKEN")
        .expect("NEVERLIGHT_MAIL_TEST_RECIPIENT_TOKEN, to confirm delivery");
    let user = std::env::var("NEVERLIGHT_MAIL_USER").expect("NEVERLIGHT_MAIL_USER");
    let (_session, client) = connect_client().await;
    let account = client.account_id.clone();
    let cache = test_cache();
    sync::sync_mailboxes(&client, &cache, &account)
        .await
        .expect("mailboxes");
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let subject = format!("[neverlight test] blind copy {nonce}");
    let id = DraftId::new();
    cache
        .save_draft(Draft {
            id: id.clone(),
            account_id: account.clone(),
            from: user,
            to: String::new(),
            cc: String::new(),
            bcc: recipient.clone(),
            subject: subject.clone(),
            body: "Only a blind copy".into(),
            in_reply_to: None,
            references: None,
            responds_to: None,
        })
        .await
        .expect("save");
    outbox::queue(&cache, &id).await.expect("queue");
    outbox::drain(&client, &cache, &account)
        .await
        .expect("drain");
    let sent = outbox::list(&cache, &account).await.expect("list");
    assert!(sent.is_empty(), "still queued: {sent:?}");

    let folders = mailbox::fetch_all(&client).await.expect("fetch mailboxes");
    let sent_id = mailbox::find_by_role(&folders, "sent").expect("sent");
    let (in_sent, _) = email::query_and_get(&client, &sent_id, 20, 0)
        .await
        .expect("Sent");
    let ours = in_sent
        .iter()
        .find(|m| m.subject == subject)
        .expect("the Sent copy");
    let copy = bcc_of(&client, &ours.email_id).await;
    assert_eq!(copy["bcc"][0]["email"], recipient.as_str(), "{copy}");

    let (_session, recipient_client) = connect_as(&recipient, &token).await;
    let recipient_folders = mailbox::fetch_all(&recipient_client)
        .await
        .expect("the recipient's mailboxes");
    let inbox_id = mailbox::find_by_role(&recipient_folders, "inbox").expect("an inbox");
    for _ in 0..60 {
        let (newest, _) = email::query_and_get(&recipient_client, &inbox_id, 20, 0)
            .await
            .expect("the recipient's inbox");
        if let Some(arrived) = newest.iter().find(|m| m.subject == subject) {
            let delivered = bcc_of(&recipient_client, &arrived.email_id).await;
            email::destroy(&recipient_client, std::slice::from_ref(&arrived.email_id))
                .await
                .expect("destroy the delivered copy");
            assert!(
                delivered["header:Bcc"].is_null() && delivered["bcc"].is_null(),
                "the delivered copy names its blind copies: {delivered}"
            );
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    panic!("{recipient} never received {subject:?}");
}

/// A message's Bcc, parsed and raw.
async fn bcc_of(client: &JmapClient, email_id: &str) -> Value {
    let resp = client
        .call(vec![client.method(
            "Email/get",
            json!({ "ids": [email_id], "properties": ["bcc", "header:Bcc"] }),
            "g",
        )])
        .await
        .expect("Email/get");
    resp.method_responses[0].1["list"][0].clone()
}
