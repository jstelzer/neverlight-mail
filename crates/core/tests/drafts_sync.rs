//! Integration tests: copying drafts to the server and resuming them (#10).

mod common;

use common::{connect_client, skip_if_no_env};
use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::drafts::{self, Draft, DraftId, DraftSync};
use neverlight_mail_core::mailbox;
use neverlight_mail_core::models::AttachmentData;
use neverlight_mail_core::store::CacheHandle;
use serde_json::{json, Value};

const ACCOUNT: &str = "acct";

fn draft(subject: &str) -> Draft {
    Draft {
        id: DraftId::new(),
        account_id: ACCOUNT.into(),
        from: String::new(),
        to: "Bob <bob@neverlight.test>, jo".into(),
        cc: String::new(),
        subject: subject.into(),
        body: "First line\nSecond line".into(),
        in_reply_to: None,
        references: None,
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
                "properties": ["subject", "keywords", "mailboxIds", "to", "attachments"],
            }),
            "g",
        )])
        .await
        .expect("Email/get");
    resp.method_responses[0].1["list"].get(0).cloned()
}

fn synced_id(sync: Option<DraftSync>) -> String {
    match sync {
        Some(DraftSync::Synced { server_email_id }) => server_email_id,
        other => panic!("expected a synced draft, got {other:?}"),
    }
}

#[tokio::test]
async fn a_push_replaces_the_last_server_copy() {
    skip_if_no_env!();
    let (_session, client) = connect_client().await;
    let mailbox_id = drafts_mailbox(&client).await;
    let cache = CacheHandle::open_in_memory().expect("cache");
    let mut d = draft("[neverlight test] draft push");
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
    assert_eq!(
        copy["to"][1]["email"], "jo",
        "half-typed recipients are kept"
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
    skip_if_no_env!();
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
    // it destroys in the same request.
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
