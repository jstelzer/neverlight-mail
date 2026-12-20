use super::*;
use crate::engine::drafts::{Draft, SavedDraft};
use crate::engine::drafts::{SendState, outbox};
use crate::engine::session::JmapSession;
use crate::fake_jmap::FakeJmap;

/// A client whose every request fails before leaving the machine (no
/// retries): anything that reaches the network is an error.
fn offline_client() -> JmapClient {
    let session = JmapSession {
        supports_submission: true,
        ..JmapSession::for_test("not a url")
    };
    JmapClient::new("not a url".into(), &session, "Bearer x".into()).expect("client")
}

/// A catch-all identity: it allows any address at the domain.
fn identities() -> Vec<Identity> {
    vec![Identity {
        id: "I1".into(),
        name: "Me".into(),
        email: "*@example.com".into(),
        may_delete: false,
    }]
}

async fn saved(cache: &CacheHandle, to: &str) -> DraftId {
    saved_from(cache, "me@example.com", to).await
}

async fn saved_from(cache: &CacheHandle, from: &str, to: &str) -> DraftId {
    let draft = Draft {
        id: DraftId::new(),
        account_id: "acct".into(),
        from: from.into(),
        to: to.into(),
        cc: String::new(),
        bcc: String::new(),
        subject: "s".into(),
        body: "b".into(),
        in_reply_to: None,
        references: None,
        responds_to: None,
    };
    cache.save_draft(draft.clone()).await.expect("save");
    draft.id
}

const MAILBOXES: SendMailboxes<'static> = SendMailboxes {
    drafts: "mb-drafts",
    sent: "mb-sent",
};

#[tokio::test]
async fn unfinished_recipients_stop_a_send_before_the_server() {
    let cache = CacheHandle::open_in_memory().expect("cache");
    let client = offline_client();
    let half = saved(&cache, "Bob <bob@example.com>, jo").await;
    let none = saved(&cache, " ").await;
    let no_sender = saved_from(&cache, "", "bob@example.com").await;
    let elsewhere = saved_from(&cache, "me@elsewhere.test", "bob@example.com").await;
    let ids = identities();

    let err = send(&client, &cache, &half, &ids, MAILBOXES).await;
    assert!(matches!(err, Err(SendError::Recipients(_))), "{err:?}");
    let err = send(&client, &cache, &none, &ids, MAILBOXES).await;
    assert!(matches!(err, Err(SendError::NoRecipients)), "{err:?}");
    let err = send(&client, &cache, &no_sender, &ids, MAILBOXES).await;
    assert!(matches!(err, Err(SendError::NoSender)), "{err:?}");
    let err = send(&client, &cache, &elsewhere, &ids, MAILBOXES).await;
    assert!(
        matches!(err, Err(SendError::NoIdentity(ref a)) if a == "me@elsewhere.test"),
        "{err:?}"
    );
    let gone = send(&client, &cache, &DraftId::new(), &ids, MAILBOXES).await;
    assert!(matches!(gone, Err(SendError::NoDraft(_))), "{gone:?}");

    let kept: Option<SavedDraft> = cache.load_draft(half).await.expect("load");
    assert_eq!(kept.map(|d| d.sync), Some(DraftSync::LocalOnly));
}

#[tokio::test]
async fn an_attachment_over_the_servers_limit_stops_the_send_before_any_upload() {
    let cache = CacheHandle::open_in_memory().expect("cache");
    let id = saved(&cache, "bob@example.com").await;
    let photo = crate::engine::models::AttachmentData {
        filename: "photo.jpg".into(),
        mime_type: "image/jpeg".into(),
        data: vec![0; 2048],
    };
    cache
        .set_draft_attachments(id.clone(), vec![photo])
        .await
        .expect("attach");
    // An offline client: had the check not stopped it, the upload would
    // fail as a transport error instead.
    let session = JmapSession {
        supports_submission: true,
        max_size_upload: Some(1024),
        ..JmapSession::for_test("not a url")
    };
    let client = JmapClient::new("not a url".into(), &session, "Bearer x".into()).expect("client");

    let err = send(&client, &cache, &id, &identities(), MAILBOXES).await;
    let Err(SendError::Api(JmapError::Attachments(refusal))) = err else {
        panic!("{err:?}");
    };
    assert_eq!(
        refusal,
        AttachmentRefusal::FileTooLarge {
            filename: "photo.jpg".into(),
            size: 2048,
            limit: 1024
        }
    );
}

#[test]
fn sending_a_reply_marks_the_original_answered_and_a_forward_forwarded() {
    let client = offline_client();
    let reply = RespondsTo::Reply {
        email_id: "M1".into(),
    };
    let forward = RespondsTo::Forward {
        email_id: "M2".into(),
    };
    let MethodCall(name, args, _) = mark_original_call(&client, &reply);
    assert_eq!(name, "Email/set");
    assert_eq!(
        args["update"],
        json!({ "M1": { "keywords/$answered": true } })
    );
    let MethodCall(_, args, _) = mark_original_call(&client, &forward);
    assert_eq!(
        args["update"],
        json!({ "M2": { "keywords/$forwarded": true } })
    );
}

#[tokio::test]
async fn a_failed_send_keeps_the_draft() {
    let cache = CacheHandle::open_in_memory().expect("cache");
    let id = saved(&cache, "bob@example.com").await;
    let err = send(&offline_client(), &cache, &id, &identities(), MAILBOXES).await;
    assert!(matches!(err, Err(SendError::Api(_))), "{err:?}");
    let kept = cache.load_draft(id).await.expect("load").expect("kept");
    assert_eq!(
        kept.draft.from, "me@example.com",
        "the From as typed, not *@example.com"
    );
}

#[tokio::test]
async fn discarding_offline_still_deletes_the_local_draft() {
    let cache = CacheHandle::open_in_memory().expect("cache");
    let client = offline_client();
    let never_pushed = saved(&cache, "bob@example.com").await;
    assert!(matches!(
        discard(&client, &cache, &never_pushed).await,
        Ok(Discarded::Everywhere)
    ));
    assert!(
        cache
            .load_draft(never_pushed)
            .await
            .expect("load")
            .is_none()
    );
}

// The server's refusals (RFC 8621 §7.5, #155), against the fake server.

/// A fake that creates the draft copy and refuses its submission with
/// `refused` (the `notCreated` entry).
async fn refusing_server(refused: Value) -> FakeJmap {
    let fake = FakeJmap::start().await;
    fake.on(
        "Email/set",
        |_| json!({ "created": { "draft": { "id": "M1" } } }),
    )
    .on(
        "EmailSubmission/set",
        move |_| json!({ "notCreated": { "send": refused.clone() } }),
    );
    fake
}

#[tokio::test]
async fn each_refusal_is_named_and_the_draft_kept() {
    let cases = [
        (
            json!({ "type": "forbiddenFrom" }),
            SendRefusal::ForbiddenFrom("me@example.com".into()),
            "The server doesn't let this account send as me@example.com",
        ),
        (
            json!({ "type": "forbiddenMailFrom" }),
            SendRefusal::ForbiddenMailFrom("me@example.com".into()),
            "The server won't send with me@example.com as the sender",
        ),
        (
            json!({ "type": "forbiddenToSend", "description": "Sending suspended" }),
            SendRefusal::ForbiddenToSend(Some("Sending suspended".into())),
            "The server doesn't let this account send mail: Sending suspended",
        ),
        (
            json!({ "type": "tooManyRecipients", "maxRecipients": 50 }),
            SendRefusal::TooManyRecipients { max: Some(50) },
            "Too many recipients: the server takes at most 50",
        ),
        (
            json!({ "type": "noRecipients" }),
            SendRefusal::NoRecipients,
            "The server found no recipients",
        ),
        (
            json!({ "type": "invalidRecipients",
                    "invalidRecipients": ["bob@example.com", "jo@example.com"] }),
            SendRefusal::InvalidRecipients(vec!["bob@example.com".into(), "jo@example.com".into()]),
            "The server refused: bob@example.com, jo@example.com",
        ),
    ];
    for (refused, want, text) in cases {
        let fake = refusing_server(refused).await;
        let cache = CacheHandle::open_in_memory().expect("cache");
        let id = saved(&cache, "bob@example.com, jo@example.com").await;

        let err = send(&fake.client(), &cache, &id, &identities(), MAILBOXES).await;

        let Err(SendError::Refused(got)) = err else {
            panic!("{want:?}: {err:?}");
        };
        assert_eq!(got, want);
        let err = SendError::Refused(got);
        assert_eq!(err.to_string(), text);
        assert_eq!(err.recovery(), Recovery::Permanent);
        let kept = cache.load_draft(id).await.expect("load").expect("kept");
        assert_eq!(
            kept.sync,
            DraftSync::Synced {
                server_email_id: "M1".into()
            },
            "{want:?}: the draft and its server copy stay"
        );
        assert!(
            cache
                .sent_from("acct".into())
                .await
                .expect("sent from")
                .is_empty()
        );
    }
}

#[tokio::test]
async fn a_refused_send_fails_in_the_outbox_and_isnt_retried() {
    let fake = refusing_server(json!({ "type": "forbiddenFrom" })).await;
    fake.on("Identity/get", |_| {
        json!({ "list": [{ "id": "I1", "name": "Me", "email": "*@example.com", "mayDelete": false }] })
    });
    let cache = CacheHandle::open_in_memory().expect("cache");
    cache
        .save_folders("acct".into(), vec![folder("drafts"), folder("sent")])
        .await
        .expect("folders");
    let id = saved(&cache, "bob@example.com").await;
    outbox::queue(&cache, &id).await.expect("queue");

    let drained = outbox::drain(&fake.client(), &cache, "acct")
        .await
        .expect("drain");

    let want = "The server doesn't let this account send as me@example.com";
    assert_eq!(drained.failed, vec![(id.clone(), want.to_owned())]);
    assert_eq!(drained.next_attempt_at, None, "a refusal isn't retried");
    let items = outbox::list(&cache, "acct").await.expect("list");
    assert!(
        matches!(&items[0].state, SendState::Failed { error, .. } if error == want),
        "{items:?}"
    );
    assert!(cache.load_draft(id).await.expect("load").is_some());
}

fn folder(role: &str) -> crate::engine::models::Folder {
    crate::engine::models::Folder {
        name: role.into(),
        path: role.into(),
        unread_count: 0,
        total_count: 0,
        mailbox_id: format!("mb-{role}"),
        role: Some(role.into()),
        sort_order: 0,
        parent_id: None,
        rights: crate::engine::rights::MailboxRights::ALL,
    }
}
