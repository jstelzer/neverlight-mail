use serde_json::{Value, json};

use super::*;
use crate::engine::drafts::Draft;
use crate::engine::models::Folder;
use crate::engine::rights::MailboxRights;
use crate::engine::session::JmapSession;
use crate::fake_jmap::{FakeJmap, Fault};
use crate::test_http::{self, Step};

const ME: &str = "me@example.com";

fn answer(method: &str, args: Value, call_id: &str) -> Vec<Step> {
    vec![test_http::json_response(&json!({
        "methodResponses": [[method, args, call_id]],
        "sessionState": "s1",
    }))]
}

fn identities(email: &str) -> Vec<Step> {
    answer(
        "Identity/get",
        json!({ "list": [{ "id": "i1", "name": "Me", "email": email, "mayDelete": false }] }),
        "i0",
    )
}

fn folder(id: &str) -> Folder {
    Folder {
        name: id.into(),
        path: id.into(),
        unread_count: 0,
        total_count: 0,
        mailbox_id: id.into(),
        role: Some(id.into()),
        sort_order: 0,
        parent_id: None,
        rights: MailboxRights::ALL,
    }
}

/// A cache with Drafts and Sent, and draft `d1` to `to`.
pub(super) async fn cache_with_draft(to: &str) -> (CacheHandle, DraftId) {
    let cache = CacheHandle::open_in_memory().expect("cache");
    cache
        .save_folders("a".into(), vec![folder("drafts"), folder("sent")])
        .await
        .expect("folders");
    let id = DraftId("d1".into());
    cache
        .save_draft(Draft {
            id: id.clone(),
            account_id: "a".into(),
            from: ME.into(),
            to: to.into(),
            cc: String::new(),
            bcc: String::new(),
            subject: "Hello".into(),
            body: "Body".into(),
            in_reply_to: None,
            references: None,
            responds_to: None,
        })
        .await
        .expect("draft");
    (cache, id)
}

pub(super) async fn only_item(cache: &CacheHandle) -> OutboxItem {
    let mut items = list(cache, "a").await.expect("list");
    assert_eq!(items.len(), 1, "{items:?}");
    items.remove(0)
}

fn methods(bodies: &mut tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>) -> Vec<String> {
    let mut seen = Vec::new();
    while let Ok(body) = bodies.try_recv() {
        let req: Value = serde_json::from_slice(&body).expect("json");
        seen.push(req["methodCalls"][0][0].as_str().unwrap_or("?").to_owned());
    }
    seen
}

#[test]
fn backoff_grows_then_holds_at_fifteen_minutes() {
    let secs: Vec<i64> = (1..=6).map(|n| backoff(n) / 1000).collect();
    assert_eq!(secs, [30, 60, 120, 300, 900, 900]);
}

#[tokio::test]
async fn a_draft_without_recipients_is_not_queued() {
    let (cache, id) = cache_with_draft("").await;
    assert!(matches!(
        queue(&cache, &id).await,
        Err(SendError::NoRecipients)
    ));
    let (cache, id) = cache_with_draft("bob").await;
    assert!(matches!(
        queue(&cache, &id).await,
        Err(SendError::Recipients(_))
    ));
    assert!(list(&cache, "a").await.expect("list").is_empty());
}

#[tokio::test]
async fn a_queued_message_is_sent_and_leaves_the_outbox() {
    let (cache, id) = cache_with_draft("you@example.com").await;
    queue(&cache, &id).await.expect("queue");
    let (base, mut bodies) = test_http::serve_each(vec![
        identities(ME),
        answer(
            "Email/set",
            json!({ "created": { "draft": { "id": "M1" } } }),
            "s",
        ),
        // Not submitted yet, in state es0 (#266).
        vec![test_http::json_response(&json!({
            "methodResponses": [
                ["EmailSubmission/get", { "state": "es0", "list": [] }, "before"],
                ["EmailSubmission/query", { "ids": [] }, "q"],
                ["EmailSubmission/get", { "state": "es0", "list": [] }, "g"],
            ],
            "sessionState": "s1",
        }))],
        answer(
            "EmailSubmission/set",
            json!({ "created": { "send": { "id": "S1" } } }),
            "s",
        ),
    ])
    .await;
    let client = test_http::client(&base, JmapSession::for_test(&base));

    let drained = drain(&client, &cache, "a").await.expect("drain");

    assert_eq!(drained.sent, vec![id.clone()]);
    assert!(drained.failed.is_empty());
    assert_eq!(drained.next_attempt_at, None);
    assert!(list(&cache, "a").await.expect("list").is_empty());
    assert!(cache.load_draft(id).await.expect("load").is_none());
    assert_eq!(
        methods(&mut bodies),
        [
            "Identity/get",
            "Email/set",
            "EmailSubmission/get",
            "EmailSubmission/set"
        ]
    );
    // The next new message starts on the From just sent from (#152).
    assert_eq!(cache.sent_from("a".into()).await.expect("sent from"), [ME]);
}

#[tokio::test]
async fn offline_it_waits_and_tries_again_later() {
    let (cache, id) = cache_with_draft("you@example.com").await;
    queue(&cache, &id).await.expect("queue");
    // Identities arrive, then the connection drops before the push answers.
    let (base, _bodies) = test_http::serve_each(vec![identities(ME), vec![]]).await;
    let client = test_http::client(&base, JmapSession::for_test(&base));

    let before = now_ms();
    let drained = drain(&client, &cache, "a").await.expect("drain");

    assert!(drained.sent.is_empty() && drained.failed.is_empty());
    let item = only_item(&cache).await;
    let SendState::Queued {
        attempts,
        next_attempt_at,
        last_error,
    } = item.state
    else {
        panic!("{item:?}");
    };
    assert_eq!(attempts, 1);
    assert!(next_attempt_at >= before + backoff(1), "{next_attempt_at}");
    assert!(last_error.is_some());
    assert_eq!(drained.next_attempt_at, Some(next_attempt_at));
    assert!(cache.load_draft(id).await.expect("load").is_some());
}

#[tokio::test]
async fn a_refused_send_fails_until_retried() {
    let (cache, id) = cache_with_draft("you@example.com").await;
    queue(&cache, &id).await.expect("queue");
    // No identity may send as me@example.com.
    let (base, _bodies) = test_http::serve_each(vec![identities("other@example.com")]).await;
    let client = test_http::client(&base, JmapSession::for_test(&base));

    let drained = drain(&client, &cache, "a").await.expect("drain");

    assert_eq!(drained.failed.len(), 1);
    assert_eq!(drained.next_attempt_at, None);
    let SendState::Failed { attempts, error } = only_item(&cache).await.state else {
        panic!("not failed");
    };
    assert_eq!(attempts, 1);
    assert!(error.contains(ME), "{error}");
    assert!(
        cache
            .sent_from("a".into())
            .await
            .expect("sent from")
            .is_empty(),
        "nothing was sent, so nothing to remember"
    );

    retry(&cache, &id).await.expect("retry");
    assert!(matches!(
        only_item(&cache).await.state,
        SendState::Queued { attempts: 0, .. }
    ));
}

#[tokio::test]
async fn a_copy_that_already_left_drafts_is_not_sent_again() {
    let (cache, id) = cache_with_draft("you@example.com").await;
    let saved = cache
        .load_draft(id.clone())
        .await
        .expect("load")
        .expect("saved");
    cache
        .mark_draft_synced(id.clone(), "M9".into(), saved.updated_at)
        .await
        .expect("synced");
    queue(&cache, &id).await.expect("queue");
    // Sent before the app died: in Sent, no $draft.
    let (base, mut bodies) = test_http::serve_each(vec![
        identities(ME),
        answer(
            "Email/get",
            json!({ "list": [{ "id": "M9", "keywords": { "$seen": true },
                               "mailboxIds": { "sent": true } }] }),
            "g",
        ),
    ])
    .await;
    let client = test_http::client(&base, JmapSession::for_test(&base));

    let drained = drain(&client, &cache, "a").await.expect("drain");

    assert_eq!(drained.sent, vec![id.clone()]);
    assert!(cache.load_draft(id).await.expect("load").is_none());
    assert_eq!(methods(&mut bodies), ["Identity/get", "Email/get"]);
}

#[tokio::test]
async fn a_message_another_app_is_sending_is_left_alone() {
    let (cache, id) = cache_with_draft("you@example.com").await;
    queue(&cache, &id).await.expect("queue");
    let now = now_ms();
    assert!(
        cache
            .outbox_claim(id.clone(), now, now - CLAIM_EXPIRES_MS)
            .await
            .expect("claim")
    );
    // No server: a drain that tried anything would fail.
    let (base, _bodies) = test_http::serve_each(vec![]).await;
    let client = test_http::client(&base, JmapSession::for_test(&base));

    let drained = drain(&client, &cache, "a").await.expect("drain");

    assert!(drained.sent.is_empty());
    assert_eq!(drained.next_attempt_at, Some(now + CLAIM_EXPIRES_MS));
    assert_eq!(
        unqueue(&cache, &id).await.expect("unqueue"),
        Unqueued::Sending
    );
}

// A submission whose reply is lost (#155), against the fake server.

/// A fake that answers identities, creates the draft copy `M1` (and
/// updates it), and accepts its submission as `S1`.
pub(super) fn sending_server(fake: &FakeJmap) {
    fake.on(
        "Identity/get",
        |_| json!({ "list": [{ "id": "i1", "name": "Me", "email": ME, "mayDelete": false }] }),
    )
    .on("Email/set", |args| match args.get("create") {
        Some(_) => json!({ "created": { "draft": { "id": "M1" } } }),
        None => json!({ "updated": { "M1": null } }),
    })
    .on(
        "EmailSubmission/set",
        |_| json!({ "created": { "send": { "id": "S1" } } }),
    )
    // Listing the drafts for copies a push left (#296): none.
    .on("Email/query", |_| json!({ "ids": [] }))
    .on("Email/get", |_| json!({ "state": "e1", "list": [] }));
}

/// Queue `d1` and drain once, losing the submission's reply: the message
/// waits in the outbox, its copy `M1` on the server. Then retry it, so the
/// next drain is due now.
async fn lost_reply(fake: &FakeJmap) -> (CacheHandle, DraftId) {
    let (cache, id) = cache_with_draft("you@example.com").await;
    queue(&cache, &id).await.expect("queue");
    fake.fail("EmailSubmission/set", Fault::Drop);
    let drained = drain(&fake.client(), &cache, "a").await.expect("drain");
    assert!(drained.sent.is_empty(), "{drained:?}");
    assert!(matches!(
        only_item(&cache).await.state,
        SendState::Queued { attempts: 1, .. }
    ));
    retry(&cache, &id).await.expect("retry");
    (cache, id)
}

/// The server's submissions of `M1`, each an ID and its `undoStatus`,
/// answered to the query and to the get that reads it back.
pub(super) fn submitted_as(fake: &FakeJmap, submissions: &[(&str, &str)]) {
    let ids: Vec<Value> = submissions.iter().map(|(id, _)| json!(id)).collect();
    let list: Vec<Value> = submissions
        .iter()
        .map(|(id, status)| json!({ "id": id, "undoStatus": status }))
        .collect();
    fake.on("EmailSubmission/query", move |_| json!({ "ids": ids }))
        .on(
            "EmailSubmission/get",
            move |_| json!({ "state": "es", "list": list }),
        );
}

/// The copy as the server keeps it when the submission's changes weren't
/// applied: still a draft, in Drafts.
fn copy_still_a_draft(fake: &FakeJmap) {
    fake.on("Email/get", |_| {
        json!({ "list": [{ "id": "M1", "keywords": { "$draft": true },
                           "mailboxIds": { "drafts": true } }] })
    });
}

#[tokio::test]
async fn a_submission_whose_reply_was_lost_is_not_sent_again() {
    let fake = FakeJmap::start().await;
    sending_server(&fake);
    let (cache, id) = lost_reply(&fake).await;
    copy_still_a_draft(&fake);
    submitted_as(&fake, &[("S1", "final")]);

    let drained = drain(&fake.client(), &cache, "a").await.expect("drain");

    assert_eq!(drained.sent, vec![id.clone()]);
    assert!(list(&cache, "a").await.expect("list").is_empty());
    assert!(cache.load_draft(id).await.expect("load").is_none());
    assert_eq!(
        fake.args("EmailSubmission/set").len(),
        1,
        "submitted once, never again"
    );
    assert_eq!(
        fake.args("EmailSubmission/query")[0]["filter"],
        json!({ "emailIds": ["M1"] })
    );
    // The copy is moved to Sent, as the submission would have.
    let repair = fake.args("Email/set").pop().expect("repair");
    assert_eq!(
        repair["update"]["M1"],
        json!({ "mailboxIds/drafts": null, "mailboxIds/sent": true,
                "keywords/$draft": null, "keywords/$seen": true })
    );
}

#[tokio::test]
async fn a_submission_that_never_arrived_is_sent() {
    let fake = FakeJmap::start().await;
    sending_server(&fake);
    let (cache, id) = lost_reply(&fake).await;
    copy_still_a_draft(&fake);
    submitted_as(&fake, &[]);

    let drained = drain(&fake.client(), &cache, "a").await.expect("drain");

    assert_eq!(drained.sent, vec![id]);
    assert_eq!(fake.args("EmailSubmission/set").len(), 2);
    assert_eq!(cache.sent_from("a".into()).await.expect("sent from"), [ME]);
}

#[tokio::test]
async fn a_server_that_cant_list_submissions_leaves_it_to_the_copy() {
    // No EmailSubmission/query: the fake answers unknownMethod.
    let fake = FakeJmap::start().await;
    sending_server(&fake);
    let (cache, id) = lost_reply(&fake).await;
    copy_still_a_draft(&fake);

    let drained = drain(&fake.client(), &cache, "a").await.expect("drain");

    assert_eq!(drained.sent, vec![id]);
    assert_eq!(fake.args("EmailSubmission/set").len(), 2);
}

#[tokio::test]
async fn while_the_submissions_cant_be_read_nothing_is_sent() {
    let fake = FakeJmap::start().await;
    sending_server(&fake);
    let (cache, id) = lost_reply(&fake).await;
    copy_still_a_draft(&fake);
    submitted_as(&fake, &[("S1", "final")]);
    fake.fail("EmailSubmission/query", Fault::Method("serverFail"));

    let drained = drain(&fake.client(), &cache, "a").await.expect("drain");

    assert!(drained.sent.is_empty() && drained.failed.is_empty());
    assert_eq!(fake.args("EmailSubmission/set").len(), 1);
    assert!(matches!(
        only_item(&cache).await.state,
        SendState::Queued { attempts: 1, .. }
    ));
    assert!(cache.load_draft(id).await.expect("load").is_some());
}

// A submission canceled in another app after its reply was lost (#240).

#[tokio::test]
async fn a_submission_canceled_elsewhere_fails_instead_of_counting_as_sent() {
    let fake = FakeJmap::start().await;
    sending_server(&fake);
    let (cache, id) = lost_reply(&fake).await;
    copy_still_a_draft(&fake);
    submitted_as(&fake, &[("S1", "canceled")]);

    let drained = drain(&fake.client(), &cache, "a").await.expect("drain");

    assert!(drained.sent.is_empty(), "{drained:?}");
    assert_eq!(drained.failed.len(), 1, "{drained:?}");
    let SendState::Failed { error, .. } = only_item(&cache).await.state else {
        panic!("not failed");
    };
    assert!(error.contains("canceled"), "{error}");
    assert!(cache.load_draft(id).await.expect("load").is_some(), "kept");
    assert_eq!(fake.args("EmailSubmission/set").len(), 1, "not sent again");
    let gets = fake.args("EmailSubmission/get");
    assert_eq!(gets.last().expect("get")["#ids"]["resultOf"], "q");
    // The copy isn't moved to Sent: only the push's create, no repair.
    assert!(
        fake.args("Email/set")
            .iter()
            .all(|args| args.get("update").is_none()),
        "{:?}",
        fake.args("Email/set")
    );
}

#[tokio::test]
async fn a_canceled_send_that_is_retried_is_sent() {
    let fake = FakeJmap::start().await;
    sending_server(&fake);
    let (cache, id) = lost_reply(&fake).await;
    copy_still_a_draft(&fake);
    submitted_as(&fake, &[("S1", "canceled")]);
    let drained = drain(&fake.client(), &cache, "a").await.expect("drain");
    assert_eq!(drained.failed.len(), 1, "{drained:?}");

    retry(&cache, &id).await.expect("retry");
    let drained = drain(&fake.client(), &cache, "a").await.expect("drain");

    assert_eq!(drained.sent, vec![id.clone()], "{drained:?}");
    assert_eq!(fake.args("EmailSubmission/set").len(), 2, "sent once more");
    assert!(cache.load_draft(id).await.expect("load").is_none());
}

#[tokio::test]
async fn a_new_cancellation_after_a_retry_is_reported_again() {
    let fake = FakeJmap::start().await;
    sending_server(&fake);
    let (cache, id) = lost_reply(&fake).await;
    copy_still_a_draft(&fake);
    submitted_as(&fake, &[("S1", "canceled")]);
    drain(&fake.client(), &cache, "a").await.expect("drain");
    retry(&cache, &id).await.expect("retry");
    // The retry's submission is lost and canceled too.
    fake.fail("EmailSubmission/set", Fault::Drop);
    drain(&fake.client(), &cache, "a").await.expect("drain");
    retry(&cache, &id).await.expect("retry");
    submitted_as(&fake, &[("S1", "canceled"), ("S2", "canceled")]);

    let drained = drain(&fake.client(), &cache, "a").await.expect("drain");

    assert!(drained.sent.is_empty(), "{drained:?}");
    assert_eq!(drained.failed.len(), 1, "{drained:?}");
}

#[tokio::test]
async fn one_live_submission_among_canceled_ones_is_a_send() {
    let fake = FakeJmap::start().await;
    sending_server(&fake);
    let (cache, id) = lost_reply(&fake).await;
    copy_still_a_draft(&fake);
    submitted_as(&fake, &[("S0", "canceled"), ("S1", "pending")]);

    let drained = drain(&fake.client(), &cache, "a").await.expect("drain");

    assert_eq!(drained.sent, vec![id]);
    assert_eq!(fake.args("EmailSubmission/set").len(), 1);
}
