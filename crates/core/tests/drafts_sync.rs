//! Integration tests: copying drafts to the server and resuming them (#10).

use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::drafts::{
    self, AttachmentRefusal, Discarded, Draft, DraftId, DraftSync, PushOutcome, RespondsTo,
    SendMailboxes,
};
use neverlight_mail_core::error::JmapError;
use neverlight_mail_core::models::AttachmentData;
use neverlight_mail_core::store::CacheHandle;
use neverlight_mail_core::{email, mailbox, submit};
use neverlight_mail_test_support::{connect_as, connect_client};
use serde_json::{Value, json};

const ACCOUNT: &str = "acct";

fn draft(subject: &str) -> Draft {
    Draft {
        id: DraftId::new(),
        account_id: ACCOUNT.into(),
        from: String::new(),
        to: "Bob <bob@neverlight.test>, jo".into(),
        cc: String::new(),
        bcc: String::new(),
        subject: subject.into(),
        body: "First line\nSecond line".into(),
        in_reply_to: None,
        references: None,
        responds_to: None,
    }
}

fn attachment() -> AttachmentData {
    AttachmentData {
        filename: "notes.txt".into(),
        mime_type: "text/plain".into(),
        data: b"draft attachment".to_vec(),
    }
}

async fn drafts_mailbox(client: &JmapClient) -> String {
    let folders = mailbox::fetch_all(client).await.expect("fetch mailboxes");
    mailbox::find_by_role(&folders, "drafts").expect("a Drafts mailbox")
}

/// The server's copy of `email_id`, or `None` if it's gone.
async fn server_copy(client: &JmapClient, email_id: &str) -> Option<Value> {
    let resp = client
        .call(vec![client.method(
            "Email/get",
            json!({
                "ids": [email_id],
                "properties": ["subject", "keywords", "mailboxIds", "to", "header:To:asRaw",
                               "attachments", "messageId"],
            }),
            "g",
        )])
        .await
        .expect("Email/get");
    resp.method_responses[0].1["list"].get(0).cloned()
}

/// A forward marks the message it forwards `$forwarded` (#102, #110), as a
/// reply marks it `$answered` in `a_sent_draft_moves_to_sent_and_arrives`.
#[tokio::test]
#[ignore = "sends mail: needs NEVERLIGHT_MAIL_TEST_RECIPIENT (and _RECIPIENT_TOKEN to check delivery); the server recipes run it"]
async fn a_sent_forward_marks_the_original_forwarded() {
    let recipient =
        std::env::var("NEVERLIGHT_MAIL_TEST_RECIPIENT").expect("NEVERLIGHT_MAIL_TEST_RECIPIENT");
    let (_session, client) = connect_client().await;
    let user = std::env::var("NEVERLIGHT_MAIL_USER").expect("NEVERLIGHT_MAIL_USER");
    let folders = mailbox::fetch_all(&client).await.expect("fetch mailboxes");
    let drafts_id = mailbox::find_by_role(&folders, "drafts").expect("drafts");
    let sent_id = mailbox::find_by_role(&folders, "sent").expect("sent");
    let identities = submit::get_identities(&client).await.expect("identities");
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();

    let original = create_original(&client, &drafts_id, nonce).await;
    let cache = CacheHandle::open_in_memory().expect("cache");
    let mut d = draft(&format!("[neverlight test] forward {nonce}"));
    d.from = user;
    d.to = recipient;
    d.responds_to = Some(RespondsTo::Forward {
        email_id: original.clone(),
    });
    cache.save_draft(d.clone()).await.expect("save");
    let mailboxes = SendMailboxes {
        drafts: &drafts_id,
        sent: &sent_id,
    };
    drafts::send(&client, &cache, &d.id, &identities, mailboxes)
        .await
        .expect("send");

    let forwarded = server_copy(&client, &original).await.expect("the original");
    assert_eq!(forwarded["keywords"]["$forwarded"], true, "{forwarded}");
    assert!(
        forwarded["keywords"].get("$answered").is_none(),
        "{forwarded}"
    );
    drafts::destroy_server_copy(&client, &original)
        .await
        .expect("destroy the original");
}

/// Attachments over the server's per-message limit are refused before
/// anything is uploaded (#99, #110), with the server's own limit in the
/// refusal. Only where that limit is below the 25 MB a draft keeps here
/// (Cyrus 10 MB, James 20 MB); above it, the local cap is what applies, and
/// the server's recipe leaves the test out (#42).
#[tokio::test]
async fn attachments_over_the_servers_limit_are_refused_before_upload() {
    let (_session, client) = connect_client().await;
    let limits = client.attachment_limits();
    let per_email = limits
        .per_email
        .filter(|&n| n < drafts::MAX_ATTACHMENT_BYTES as u64)
        .unwrap_or_else(|| {
            panic!(
                "the server's per-message limit ({:?}) isn't below the local cap: \
                 leave this test out for it",
                limits.per_email
            )
        });
    let drafts_id = drafts_mailbox(&client).await;
    let cache = CacheHandle::open_in_memory().expect("cache");
    let d = draft("[neverlight test] too large");
    cache.save_draft(d.clone()).await.expect("save");
    let big = AttachmentData {
        filename: "big.bin".into(),
        mime_type: "application/octet-stream".into(),
        data: vec![0; per_email as usize + 1],
    };
    cache
        .set_draft_attachments(d.id.clone(), vec![big])
        .await
        .expect("attach");

    let err = drafts::push(&client, &cache, &d.id, &drafts_id)
        .await
        .expect_err("over the server's limit");
    let JmapError::Attachments(refusal) = err else {
        panic!("{err:?}");
    };
    assert_eq!(
        refusal,
        AttachmentRefusal::OverServerTotal {
            total: per_email + 1,
            limit: per_email
        }
    );
    let kept = cache
        .load_draft(d.id.clone())
        .await
        .expect("load")
        .expect("kept");
    assert_eq!(kept.sync, DraftSync::LocalOnly, "nothing went up");
}

/// A message in Drafts for a test draft to reply to.
async fn create_original(client: &JmapClient, drafts_id: &str, nonce: u128) -> String {
    let resp = client
        .call(vec![client.method(
            "Email/set",
            json!({
                "create": { "o": {
                    "mailboxIds": { drafts_id: true },
                    "keywords": { "$seen": true },
                    "from": [{ "email": "carol@neverlight.test" }],
                    "subject": format!("[neverlight test] original {nonce}"),
                    "bodyValues": { "b": { "value": "To be answered" } },
                    "textBody": [{ "partId": "b", "type": "text/plain" }],
                }},
            }),
            "c",
        )])
        .await
        .expect("Email/set");
    resp.method_responses[0].1["created"]["o"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("not created: {}", resp.method_responses[0].1))
        .to_owned()
}

/// The copy a push made, with nothing to tell the user (#296).
fn synced_id(pushed: Option<PushOutcome>) -> String {
    match pushed {
        Some(PushOutcome {
            sync: DraftSync::Synced { server_email_id },
            notice: None,
        }) => server_email_id,
        other => panic!("expected a synced draft, got {other:?}"),
    }
}

#[tokio::test]
async fn a_push_replaces_the_last_server_copy() {
    let (_session, client) = connect_client().await;
    let mailbox_id = drafts_mailbox(&client).await;
    let cache = CacheHandle::open_in_memory().expect("cache");
    let mut d = draft("[neverlight test] draft push");
    d.from = "me@neverlight.test".into();
    cache.save_draft(d.clone()).await.expect("save");

    let first = synced_id(
        drafts::push(&client, &cache, &d.id, &mailbox_id)
            .await
            .expect("push"),
    );
    let copy = server_copy(&client, &first).await.expect("server copy");
    assert_eq!(copy["subject"], d.subject.as_str());
    assert_eq!(copy["keywords"]["$draft"], true);
    assert_eq!(copy["mailboxIds"][&mailbox_id], true);
    // Its own Message-ID, by which a copy whose reply was lost is found
    // (#296).
    let message_id = copy["messageId"][0].as_str().unwrap_or_default();
    assert!(
        message_id.ends_with("@neverlight.test"),
        "the copy keeps its Message-ID: {message_id}"
    );
    // Kept in the header. Whether the server's parsed `to` lists it is up
    // to the server (Stalwart does, Cyrus doesn't); resume reads the header.
    let raw_to = copy["header:To:asRaw"].as_str().unwrap_or_default();
    assert!(
        raw_to.contains("jo"),
        "half-typed recipients are kept: {raw_to}"
    );

    let again = drafts::push(&client, &cache, &d.id, &mailbox_id)
        .await
        .expect("push");
    assert_eq!(synced_id(again), first, "nothing changed, nothing pushed");

    d.subject = "[neverlight test] draft push, edited".into();
    cache.save_draft(d.clone()).await.expect("edit");
    let second = synced_id(
        drafts::push(&client, &cache, &d.id, &mailbox_id)
            .await
            .expect("push"),
    );
    assert_ne!(second, first);
    assert!(
        server_copy(&client, &first).await.is_none(),
        "the old copy is destroyed"
    );
    assert_eq!(
        server_copy(&client, &second).await.expect("new copy")["subject"],
        d.subject.as_str()
    );

    drafts::destroy_server_copy(&client, &second)
        .await
        .expect("clean up");
    drafts::destroy_server_copy(&client, &second)
        .await
        .expect("already gone is fine");
}

#[tokio::test]
async fn attachments_upload_once_and_a_draft_resumes_elsewhere() {
    let (_session, client) = connect_client().await;
    let mailbox_id = drafts_mailbox(&client).await;
    let here = CacheHandle::open_in_memory().expect("cache");
    let mut d = draft("[neverlight test] draft resume");
    d.in_reply_to = Some("parent@neverlight.test".into());
    d.references = Some("root@neverlight.test parent@neverlight.test".into());
    here.save_draft(d.clone()).await.expect("save");
    here.set_draft_attachments(d.id.clone(), vec![attachment()])
        .await
        .expect("attach");

    synced_id(
        drafts::push(&client, &here, &d.id, &mailbox_id)
            .await
            .expect("push"),
    );
    // The second push reuses the first copy's attachment blob, from the copy
    // it replaces.
    d.body.push_str("\nThird line");
    here.save_draft(d.clone()).await.expect("edit");
    let second = synced_id(
        drafts::push(&client, &here, &d.id, &mailbox_id)
            .await
            .expect("push"),
    );
    let copy = server_copy(&client, &second).await.expect("copy");
    assert_eq!(copy["attachments"][0]["name"], "notes.txt");

    // Another device: a different local store resumes the server copy.
    let there = CacheHandle::open_in_memory().expect("cache");
    let id = drafts::import(&client, &there, ACCOUNT, &second)
        .await
        .expect("import");
    let resumed = there
        .load_draft(id.clone())
        .await
        .expect("load")
        .expect("imported");
    assert_eq!(resumed.draft.subject, d.subject);
    assert_eq!(resumed.draft.body, d.body);
    assert_eq!(resumed.draft.to, "Bob <bob@neverlight.test>, jo");
    assert_eq!(resumed.draft.in_reply_to, d.in_reply_to);
    assert_eq!(resumed.draft.references, d.references);
    assert_eq!(resumed.attachments, vec![attachment()]);
    assert_eq!(
        resumed.sync,
        DraftSync::Synced {
            server_email_id: second.clone()
        }
    );
    assert_eq!(
        drafts::import(&client, &there, ACCOUNT, &second)
            .await
            .expect("again"),
        id,
        "importing twice resumes the same draft"
    );

    // Edited there and pushed: the copy here falls behind, and its push
    // can't destroy the copy that is already gone.
    let mut there_draft = resumed.draft;
    there_draft.subject.push_str(", edited elsewhere");
    there
        .save_draft(there_draft.clone())
        .await
        .expect("edit there");
    let third = synced_id(
        drafts::push(&client, &there, &id, &mailbox_id)
            .await
            .expect("push"),
    );
    assert!(server_copy(&client, &second).await.is_none());

    drafts::destroy_server_copy(&client, &third)
        .await
        .expect("clean up");
}

#[tokio::test]
async fn discard_destroys_the_server_copy() {
    let (_session, client) = connect_client().await;
    let mailbox_id = drafts_mailbox(&client).await;
    let cache = CacheHandle::open_in_memory().expect("cache");
    let d = draft("[neverlight test] draft discard");
    cache.save_draft(d.clone()).await.expect("save");
    let copy = synced_id(
        drafts::push(&client, &cache, &d.id, &mailbox_id)
            .await
            .expect("push"),
    );

    let discarded = drafts::discard(&client, &cache, &d.id)
        .await
        .expect("discard");
    assert!(matches!(discarded, Discarded::Everywhere), "{discarded:?}");
    assert!(
        cache
            .load_draft(d.id.clone())
            .await
            .expect("load")
            .is_none()
    );
    assert!(server_copy(&client, &copy).await.is_none());
}

/// Send a draft to `NEVERLIGHT_MAIL_TEST_RECIPIENT`, then sign in as the
/// recipient (`NEVERLIGHT_MAIL_TEST_RECIPIENT_TOKEN`) to confirm delivery.
/// Ignored unless asked for (`--include-ignored`): it sends mail. Every
/// server recipe asks, and sends to a test account (#42).
#[tokio::test]
#[ignore = "sends mail: needs NEVERLIGHT_MAIL_TEST_RECIPIENT (and _RECIPIENT_TOKEN to check delivery); the server recipes run it"]
async fn a_sent_draft_moves_to_sent_and_arrives() {
    let recipient =
        std::env::var("NEVERLIGHT_MAIL_TEST_RECIPIENT").expect("NEVERLIGHT_MAIL_TEST_RECIPIENT");
    let (_session, client) = connect_client().await;
    let user = std::env::var("NEVERLIGHT_MAIL_USER").expect("NEVERLIGHT_MAIL_USER");
    let folders = mailbox::fetch_all(&client).await.expect("fetch mailboxes");
    let drafts_id = mailbox::find_by_role(&folders, "drafts").expect("drafts");
    let sent_id = mailbox::find_by_role(&folders, "sent").expect("sent");
    let identities = submit::get_identities(&client).await.expect("identities");

    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    // The message the draft replies to: its own, so no real mail is marked.
    let original = create_original(&client, &drafts_id, nonce).await;
    let cache = CacheHandle::open_in_memory().expect("cache");
    let mut d = draft(&format!("[neverlight test] sent draft {nonce}"));
    d.from = user.clone();
    d.to = recipient.clone();
    d.responds_to = Some(RespondsTo::Reply {
        email_id: original.clone(),
    });
    cache.save_draft(d.clone()).await.expect("save");
    cache
        .set_draft_attachments(d.id.clone(), vec![attachment()])
        .await
        .expect("attach");
    // An earlier copy, so the send replaces it rather than adding one.
    let earlier = synced_id(
        drafts::push(&client, &cache, &d.id, &drafts_id)
            .await
            .expect("push"),
    );
    d.body.push_str("\nWritten after the last push");
    cache.save_draft(d.clone()).await.expect("edit");

    let mailboxes = SendMailboxes {
        drafts: &drafts_id,
        sent: &sent_id,
    };
    let sent = drafts::send(&client, &cache, &d.id, &identities, mailboxes)
        .await
        .expect("send");
    assert!(
        cache
            .load_draft(d.id.clone())
            .await
            .expect("load")
            .is_none()
    );
    assert!(server_copy(&client, &earlier).await.is_none());
    let copy = server_copy(&client, &sent).await.expect("the sent message");
    assert_eq!(copy["mailboxIds"][&sent_id], true);
    assert!(copy["mailboxIds"].get(&drafts_id).is_none(), "{copy}");
    assert!(copy["keywords"].get("$draft").is_none(), "{copy}");
    assert_eq!(copy["attachments"][0]["name"], "notes.txt");
    // The reply marked the original answered (#102).
    let answered = server_copy(&client, &original).await.expect("the original");
    assert_eq!(answered["keywords"]["$answered"], true, "{answered}");
    drafts::destroy_server_copy(&client, &original)
        .await
        .expect("destroy the original");

    let token = std::env::var("NEVERLIGHT_MAIL_TEST_RECIPIENT_TOKEN")
        .expect("NEVERLIGHT_MAIL_TEST_RECIPIENT_TOKEN, to confirm delivery");
    // The recipient's newest inbox mail, not a search: a search index can
    // trail delivery (Fastmail's by seconds), and James's memory build
    // doesn't match the `[` in the subject at all.
    let (_session, recipient_client) = connect_as(&recipient, &token).await;
    let recipient_folders = mailbox::fetch_all(&recipient_client)
        .await
        .expect("the recipient's mailboxes");
    let inbox_id = mailbox::find_by_role(&recipient_folders, "inbox").expect("an inbox");
    for _ in 0..60 {
        let (newest, _) = email::query_and_get(&recipient_client, &inbox_id, 20, 0)
            .await
            .expect("the recipient's inbox");
        if let Some(arrived) = newest.iter().find(|m| m.subject == d.subject) {
            // Don't leave it piling up in the recipient's inbox.
            email::destroy(&recipient_client, std::slice::from_ref(&arrived.email_id))
                .await
                .expect("destroy the delivered copy");
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    panic!("{recipient} never received {:?}", d.subject);
}
