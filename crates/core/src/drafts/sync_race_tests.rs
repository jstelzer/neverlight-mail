//! Drafts sync across devices, lost replies and sends (#296,
//! `tla/Drafts.tla`), against a fake server that keeps the emails.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::*;
use crate::engine::drafts::{PushNotice, PushOutcome, SendMailboxes, discard, send};
use crate::engine::session::JmapSession;
use crate::engine::submit::Identity;
use crate::fake_jmap::{FakeJmap, Fault};

const DRAFTS: &str = "mb-drafts";
const SENT: &str = "mb-sent";
const MAILBOXES: SendMailboxes<'static> = SendMailboxes {
    drafts: DRAFTS,
    sent: SENT,
};

/// The account's emails, by id, as created (plus `id`), and its Email
/// state.
#[derive(Default)]
struct Store {
    emails: BTreeMap<String, Value>,
    next: u32,
    state: u32,
    last_query: Vec<String>,
}

type Shared = Arc<Mutex<Store>>;

/// Apply a JMAP patch (`"a/b": value`, null removes) to `email`.
fn patch(email: &mut Value, changes: &Value) {
    for (path, value) in changes.as_object().into_iter().flatten() {
        let (key, sub) = path.split_once('/').expect("a/b");
        let map = email[key].as_object_mut().expect("object");
        match value {
            Value::Null => map.remove(sub),
            v => map.insert(sub.to_owned(), v.clone()),
        };
    }
}

fn serve(fake: &FakeJmap) -> Shared {
    let store: Shared = Arc::default();
    let s = store.clone();
    fake.on_result("Email/set", move |args| {
        let mut st = s.lock().unwrap();
        if let Some(want) = args["ifInState"].as_str()
            && want != st.state.to_string()
        {
            return Err(json!({ "type": "stateMismatch" }));
        }
        let old = st.state.to_string();
        let mut created = serde_json::Map::new();
        for (key, email) in args["create"].as_object().into_iter().flatten() {
            st.next += 1;
            let id = format!("E{}", st.next);
            let mut email = email.clone();
            email["id"] = json!(id);
            st.emails.insert(id.clone(), email);
            created.insert(key.clone(), json!({ "id": id }));
        }
        let (mut destroyed, mut not_destroyed) = (Vec::new(), serde_json::Map::new());
        for id in args["destroy"].as_array().into_iter().flatten() {
            let id = id.as_str().unwrap();
            match st.emails.remove(id) {
                Some(_) => destroyed.push(json!(id)),
                None => {
                    not_destroyed.insert(id.to_owned(), json!({ "type": "notFound" }));
                }
            }
        }
        if !created.is_empty() || !destroyed.is_empty() {
            st.state += 1;
        }
        Ok(
            json!({ "oldState": old, "newState": st.state.to_string(), "created": created,
                   "destroyed": destroyed, "notDestroyed": not_destroyed }),
        )
    });
    let s = store.clone();
    fake.on("Email/get", move |args| {
        let st = s.lock().unwrap();
        let ids: Vec<String> = match args.get("#ids") {
            Some(_) => st.last_query.clone(),
            None => serde_json::from_value(args["ids"].clone()).unwrap(),
        };
        let list: Vec<&Value> = ids.iter().filter_map(|id| st.emails.get(id)).collect();
        let not_found: Vec<&String> = ids
            .iter()
            .filter(|id| !st.emails.contains_key(*id))
            .collect();
        json!({ "state": st.state.to_string(), "list": list, "notFound": not_found })
    });
    let s = store.clone();
    fake.on("Email/query", move |args| {
        let mut st = s.lock().unwrap();
        let filter = &args["filter"];
        let ids: Vec<String> = st
            .emails
            .iter()
            .filter(
                |(_, e)| match (filter["inMailbox"].as_str(), filter["hasKeyword"].as_str()) {
                    (Some(mailbox), None) => e["mailboxIds"].get(mailbox).is_some(),
                    (None, Some(keyword)) => e["keywords"][keyword] == json!(true),
                    _ => panic!("filter {filter}"),
                },
            )
            .map(|(id, _)| id.clone())
            .collect();
        st.last_query = ids.clone();
        json!({ "ids": ids, "position": 0, "total": ids.len(),
                "queryState": st.state.to_string() })
    });
    let s = store.clone();
    fake.on("EmailSubmission/set", move |args| {
        let mut st = s.lock().unwrap();
        let email_id = args["create"]["send"]["emailId"]
            .as_str()
            .unwrap()
            .to_owned();
        let email = st.emails.get_mut(&email_id).expect("the copy sent");
        patch(email, &args["onSuccessUpdateEmail"]["#send"]);
        st.state += 1;
        json!({ "created": { "send": { "id": "S1" } } })
    });
    store
}

fn device(fake: &FakeJmap) -> (JmapClient, CacheHandle) {
    let session = JmapSession {
        supports_submission: true,
        ..JmapSession::for_test(fake.base())
    };
    let client = crate::test_http::client(fake.base(), session);
    (client, CacheHandle::open_in_memory().expect("cache"))
}

fn identities() -> Vec<Identity> {
    vec![Identity {
        id: "I1".into(),
        name: "Me".into(),
        email: "*@example.com".into(),
        may_delete: false,
    }]
}

fn draft(id: &DraftId, body: &str) -> Draft {
    Draft {
        id: id.clone(),
        account_id: "acct".into(),
        from: "me@example.com".into(),
        to: "you@example.com".into(),
        cc: String::new(),
        bcc: String::new(),
        subject: "Plans".into(),
        body: body.into(),
        in_reply_to: None,
        references: None,
        responds_to: None,
    }
}

/// The ids of the emails in `mailbox`, and each one's body.
fn in_mailbox(store: &Shared, mailbox: &str) -> Vec<(String, String)> {
    store
        .lock()
        .unwrap()
        .emails
        .values()
        .filter(|e| e["mailboxIds"].get(mailbox).is_some())
        .map(|e| {
            let id = e["id"].as_str().unwrap().to_owned();
            (
                id,
                e["bodyValues"]["text"]["value"]
                    .as_str()
                    .unwrap()
                    .to_owned(),
            )
        })
        .collect()
}

async fn pushed(client: &JmapClient, cache: &CacheHandle, id: &DraftId) -> PushOutcome {
    push(client, cache, id, DRAFTS)
        .await
        .expect("push")
        .expect("a draft")
}

/// Device A's draft pushed, and device B resuming it.
async fn shared_draft(
    fake: &FakeJmap,
) -> (
    (JmapClient, CacheHandle, DraftId),
    (JmapClient, CacheHandle, DraftId),
) {
    let (a_client, a) = device(fake);
    let a_id = DraftId::new();
    a.save_draft(draft(&a_id, "first")).await.expect("save");
    let PushOutcome {
        sync: DraftSync::Synced { server_email_id },
        ..
    } = pushed(&a_client, &a, &a_id).await
    else {
        panic!("synced");
    };
    let (b_client, b) = device(fake);
    let b_id = import(&b_client, &b, "acct", &server_email_id)
        .await
        .expect("resume");
    ((a_client, a, a_id), (b_client, b, b_id))
}

#[tokio::test]
async fn a_draft_sent_on_another_device_isnt_destroyed_by_a_discard_here() {
    let fake = FakeJmap::start().await;
    let store = serve(&fake);
    let ((a_client, a, a_id), (b_client, b, b_id)) = shared_draft(&fake).await;
    send(&a_client, &a, &a_id, &identities(), MAILBOXES)
        .await
        .expect("sent");
    assert_eq!(in_mailbox(&store, SENT).len(), 1);

    discard(&b_client, &b, &b_id).await.expect("discarded");
    assert_eq!(in_mailbox(&store, SENT).len(), 1, "the sent message stays");
    assert!(b.load_draft(b_id).await.expect("load").is_none());
}

#[tokio::test]
async fn an_edit_of_a_draft_sent_on_another_device_stays_a_draft_and_says_so() {
    let fake = FakeJmap::start().await;
    let store = serve(&fake);
    let ((a_client, a, a_id), (b_client, b, b_id)) = shared_draft(&fake).await;
    send(&a_client, &a, &a_id, &identities(), MAILBOXES)
        .await
        .expect("sent");

    b.save_draft(draft(&b_id, "second thoughts"))
        .await
        .expect("save");
    let outcome = pushed(&b_client, &b, &b_id).await;
    assert_eq!(outcome.notice, Some(PushNotice::AlreadySent));
    assert_eq!(in_mailbox(&store, SENT).len(), 1, "the sent message stays");
    let drafts = in_mailbox(&store, DRAFTS);
    assert_eq!(drafts.len(), 1);
    assert_eq!(drafts[0].1, "second thoughts");
}

#[tokio::test]
async fn a_send_whose_reply_was_lost_then_edited_keeps_the_sent_message() {
    let fake = FakeJmap::start().await;
    let store = serve(&fake);
    let (client, cache) = device(&fake);
    let id = DraftId::new();
    cache.save_draft(draft(&id, "first")).await.expect("save");
    fake.fail("EmailSubmission/set", Fault::LostReply);
    assert!(
        send(&client, &cache, &id, &identities(), MAILBOXES)
            .await
            .is_err()
    );
    assert_eq!(in_mailbox(&store, SENT).len(), 1, "it went");

    // Unqueued and edited, as the outbox's Edit does.
    cache
        .save_draft(draft(&id, "first, again"))
        .await
        .expect("save");
    let outcome = pushed(&client, &cache, &id).await;
    assert_eq!(outcome.notice, Some(PushNotice::AlreadySent));
    assert_eq!(in_mailbox(&store, SENT).len(), 1, "the sent message stays");
}

#[tokio::test]
async fn a_lost_reply_to_a_push_leaves_no_copy_behind() {
    let fake = FakeJmap::start().await;
    let store = serve(&fake);
    let (client, cache) = device(&fake);
    let id = DraftId::new();
    cache.save_draft(draft(&id, "first")).await.expect("save");
    fake.fail("Email/set", Fault::LostReply);
    assert!(push(&client, &cache, &id, DRAFTS).await.is_err());
    assert_eq!(in_mailbox(&store, DRAFTS).len(), 1, "made, unrecorded");

    let outcome = pushed(&client, &cache, &id).await;
    let DraftSync::Synced { server_email_id } = outcome.sync else {
        panic!("{:?}", outcome.sync);
    };
    let drafts = in_mailbox(&store, DRAFTS);
    assert_eq!(drafts.len(), 1, "the unrecorded copy is gone");
    assert_eq!(drafts[0].0, server_email_id);
}

#[tokio::test]
async fn a_lost_reply_to_a_push_then_a_discard_leaves_nothing() {
    let fake = FakeJmap::start().await;
    let store = serve(&fake);
    let (client, cache) = device(&fake);
    let id = DraftId::new();
    cache.save_draft(draft(&id, "first")).await.expect("save");
    fake.fail("Email/set", Fault::LostReply);
    assert!(push(&client, &cache, &id, DRAFTS).await.is_err());

    discard(&client, &cache, &id).await.expect("discarded");
    assert!(
        in_mailbox(&store, DRAFTS).is_empty(),
        "the discarded text isn't back"
    );
}

#[tokio::test]
async fn two_devices_editing_one_draft_keep_both_and_say_so() {
    let fake = FakeJmap::start().await;
    let store = serve(&fake);
    let ((a_client, a, a_id), (b_client, b, b_id)) = shared_draft(&fake).await;
    a.save_draft(draft(&a_id, "A's edit")).await.expect("save");
    assert_eq!(pushed(&a_client, &a, &a_id).await.notice, None);

    b.save_draft(draft(&b_id, "B's edit")).await.expect("save");
    let outcome = pushed(&b_client, &b, &b_id).await;
    assert_eq!(outcome.notice, Some(PushNotice::ChangedElsewhere));
    let mut bodies: Vec<String> = in_mailbox(&store, DRAFTS)
        .into_iter()
        .map(|e| e.1)
        .collect();
    bodies.sort();
    assert_eq!(bodies, ["A's edit", "B's edit"]);

    // Each copy carries a random Message-ID at the sender's domain.
    let ids: Vec<String> = store
        .lock()
        .unwrap()
        .emails
        .values()
        .map(|e| e["messageId"][0].as_str().expect("a Message-ID").to_owned())
        .collect();
    assert!(ids.iter().all(|m| m.ends_with("@example.com")));
    assert_ne!(ids[0], ids[1]);
}
