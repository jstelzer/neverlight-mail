//! A send that outlives its claim (#258): a slow upload, or the app
//! suspended mid-send, while another drain (another app, or this one after
//! a reconnect) takes the expired claim and sends.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::tests::{cache_with_draft, only_item, sending_server};
use super::*;
use crate::fake_jmap::{FakeJmap, Fault};

fn submissions(fake: &FakeJmap) -> usize {
    fake.methods()
        .iter()
        .filter(|m| *m == "EmailSubmission/set")
        .count()
}

/// Past the first drain's claim.
fn later() -> i64 {
    now_ms() + CLAIM_EXPIRES_MS + 60_000
}

#[tokio::test]
async fn a_send_that_outlived_its_claim_doesnt_go_out_twice() {
    let fake = FakeJmap::start().await;
    sending_server(&fake);
    let (cache, id) = cache_with_draft("you@example.com").await;
    queue(&cache, &id).await.expect("queue");

    // A claims it and pushes its copy, which takes past the claim's expiry.
    let a_push = fake.hold("Email/set");
    let a = tokio::spawn({
        let (client, cache) = (fake.client(), cache.clone());
        async move { drain(&client, &cache, "a").await }
    });
    a_push.arrived().await;

    // B takes the expired claim, pushes, and submits; its reply is slow.
    let b_submit = fake.hold("EmailSubmission/set");
    let b = tokio::spawn({
        let (client, cache) = (fake.client(), cache.clone());
        async move { drain_at(&client, &cache, "a", &later).await }
    });
    b_submit.arrived().await;

    // A's push lands; its claim is B's now.
    a_push.release();
    let a = a.await.expect("join").expect("drain A");
    b_submit.release();
    let b = b.await.expect("join").expect("drain B");

    assert_eq!(submissions(&fake), 1, "sent twice: {:?}", fake.methods());
    assert_eq!(b.sent, vec![id], "B, holding the claim, sent it");
    assert!(a.sent.is_empty() && a.failed.is_empty(), "{a:?}");
    assert!(list(&cache, "a").await.expect("list").is_empty());
}

#[tokio::test]
async fn a_late_failure_doesnt_overwrite_the_drain_that_took_over() {
    let fake = FakeJmap::start().await;
    sending_server(&fake);
    let (cache, id) = cache_with_draft("you@example.com").await;
    queue(&cache, &id).await.expect("queue");

    let a_push = fake.hold("Email/set");
    let a = tokio::spawn({
        let (client, cache) = (fake.client(), cache.clone());
        async move { drain(&client, &cache, "a").await }
    });
    a_push.arrived().await;

    // B's push goes through; A's, answered after it, loses its connection.
    fake.pass("Email/set").fail("Email/set", Fault::Drop);
    let b_submit = fake.hold("EmailSubmission/set");
    let b = tokio::spawn({
        let (client, cache) = (fake.client(), cache.clone());
        async move { drain_at(&client, &cache, "a", &later).await }
    });
    b_submit.arrived().await;
    a_push.release();
    let a = a.await.expect("join").expect("drain A");

    // A's failure would requeue it; B is sending it, and still is.
    assert!(a.sent.is_empty() && a.failed.is_empty(), "{a:?}");
    assert!(matches!(
        only_item(&cache).await.state,
        SendState::Sending { .. }
    ));

    b_submit.release();
    let b = b.await.expect("join").expect("drain B");
    assert_eq!(b.sent, vec![id]);
    assert_eq!(submissions(&fake), 1);
}

/// A server that keeps its submissions: each `EmailSubmission/set` that
/// lands is one, and moves the `EmailSubmission` state, which `ifInState`
/// must match (RFC 8620 §5.3). The copy stays a draft in Drafts, so its
/// submissions decide whether it was sent (#155). Returns the emails
/// submitted, in order.
fn keeps_submissions(fake: &FakeJmap) -> Arc<Mutex<Vec<String>>> {
    sending_server(fake);
    let sent: Arc<Mutex<Vec<String>>> = Arc::default();
    let state = |sent: &[String]| format!("es{}", sent.len());
    fake.on_result("EmailSubmission/set", {
        let sent = Arc::clone(&sent);
        move |args| {
            let mut sent = sent.lock().expect("sent");
            if let Some(expected) = args["ifInState"].as_str()
                && expected != state(&sent)
            {
                return Err(json!({ "type": "stateMismatch" }));
            }
            let email = args["create"]["send"]["emailId"]
                .as_str()
                .unwrap_or_default();
            sent.push(email.to_owned());
            Ok(
                json!({ "created": { "send": { "id": format!("S{}", sent.len()) } },
                       "newState": state(&sent) }),
            )
        }
    })
    .on("EmailSubmission/query", {
        let sent = Arc::clone(&sent);
        move |args| {
            let wanted = &args["filter"]["emailIds"];
            let sent = sent.lock().expect("sent");
            let ids: Vec<Value> = (1..=sent.len())
                .filter(|n| {
                    wanted
                        .as_array()
                        .is_some_and(|w| w.contains(&json!(sent[n - 1])))
                })
                .map(|n| json!(format!("S{n}")))
                .collect();
            json!({ "ids": ids })
        }
    })
    .on("EmailSubmission/get", {
        let sent = Arc::clone(&sent);
        move |_| {
            let sent = sent.lock().expect("sent");
            let list: Vec<Value> = (1..=sent.len())
                .map(|n| json!({ "id": format!("S{n}"), "undoStatus": "final" }))
                .collect();
            json!({ "state": state(&sent), "list": list })
        }
    })
    .on("Email/get", |_| {
        json!({ "list": [{ "id": "M1", "keywords": { "$draft": true },
                           "mailboxIds": { "drafts": true } }] })
    });
    sent
}

/// #266: a send renewed, then stalled past its claim's expiry before its
/// submission left (an iPhone suspended right after the renew). Another
/// drain took the claim over, found nothing submitted, and sent; the
/// stalled submission then landed too.
#[tokio::test]
async fn a_submission_that_left_after_its_claim_expired_doesnt_go_out_twice() {
    let fake = FakeJmap::start().await;
    let sent = keeps_submissions(&fake);
    let (cache, id) = cache_with_draft("you@example.com").await;
    queue(&cache, &id).await.expect("queue");

    // A renews and submits; its submission hasn't reached the server.
    let a_submit = fake.hold("EmailSubmission/set");
    let a = tokio::spawn({
        let (client, cache) = (fake.client(), cache.clone());
        async move { drain(&client, &cache, "a").await }
    });
    a_submit.arrived().await;

    // Past A's claim, B takes it over and sends.
    let b = drain_at(&fake.client(), &cache, "a", &later)
        .await
        .expect("drain B");
    assert_eq!(b.sent, vec![id]);

    // A's submission lands now.
    a_submit.release();
    let a = a.await.expect("join").expect("drain A");

    assert_eq!(
        *sent.lock().expect("sent"),
        vec!["M1".to_owned()],
        "sent twice: {:?}",
        fake.methods()
    );
    assert!(a.sent.is_empty() && a.failed.is_empty(), "{a:?}");
    assert!(list(&cache, "a").await.expect("list").is_empty());
}

/// Bcc (#350): a message only to blind copies has recipients.
#[tokio::test]
async fn a_message_only_to_bcc_is_queued() {
    let (cache, id) = cache_with_draft("").await;
    let Some(mut saved) = cache.load_draft(id.clone()).await.expect("load") else {
        panic!("no draft");
    };
    saved.draft.bcc = "hidden@example.com".into();
    cache.save_draft(saved.draft).await.expect("save");
    queue(&cache, &id).await.expect("queue");
    assert_eq!(list(&cache, "a").await.expect("list").len(), 1);
}

#[tokio::test]
async fn a_submission_between_query_and_get_blocks_the_second_send() {
    // A previous sender renewed its claim, then stalled before its request landed.
    let fake = FakeJmap::start().await;
    let sent = keeps_submissions(&fake);
    let (cache, id) = cache_with_draft("you@example.com").await;
    let saved = cache
        .load_draft(id.clone())
        .await
        .expect("load")
        .expect("saved");
    cache
        .mark_draft_synced(id.clone(), "M1".into(), saved.updated_at)
        .await
        .expect("fixture");
    queue(&cache, &id).await.expect("fixture");
    let now = now_ms();
    assert!(
        cache
            .outbox_claim(id.clone(), now, now - CLAIM_EXPIRES_MS)
            .await
            .expect("fixture")
    );
    let mut reads = 0;
    fake.on("EmailSubmission/get", {
        let sent = sent.clone();
        move |args| {
            let mut sent = sent.lock().expect("sent");
            if args["ids"] == json!([]) {
                return json!({"state":format!("es{}",sent.len()),"list":[]});
            }
            assert_eq!(args["#ids"]["resultOf"], "q");
            reads += 1;
            // The second query, in guard(), matched no submissions. A's
            // request lands before the get, so the get has no IDs to look
            // up but returns the advanced state.
            if reads == 2 {
                sent.push("M1".into());
            }
            json!({"state":format!("es{}",sent.len()),"list":[]})
        }
    });
    let drained = drain_at(&fake.client(), &cache, "a", &later)
        .await
        .expect("drain");
    assert!(drained.sent.is_empty());
    assert_eq!(fake.args("EmailSubmission/set")[0]["ifInState"], "es0");
    let sent = sent.lock().expect("fixture").clone();
    assert_eq!(
        sent,
        ["M1"],
        "duplicate, second send used {:?}",
        fake.args("EmailSubmission/set")
    );
}

#[tokio::test]
async fn moving_a_copy_to_trash_keeps_the_unsent_edits() {
    let (cache, id) = cache_with_draft("bob@example.com").await;
    let mut saved = cache
        .load_draft(id.clone())
        .await
        .expect("load")
        .expect("saved");
    cache
        .mark_draft_synced(id.clone(), "M1".into(), saved.updated_at)
        .await
        .expect("fixture");
    saved.draft.body.push_str(" local-only edits");
    cache.save_draft(saved.draft).await.expect("fixture");
    queue(&cache, &id).await.expect("fixture");
    let fake = FakeJmap::start().await;
    sending_server(&fake);
    super::tests::submitted_as(&fake, &[]);
    fake.on(
        "Email/get",
        |_| json!({"list":[{"id":"M1","keywords":{"$draft":true},"mailboxIds":{"trash":true}}]}),
    );
    let drained = drain(&fake.client(), &cache, "a").await.expect("fixture");
    assert!(drained.sent.is_empty());
    assert_eq!(drained.failed[0].0, id);
    assert!(fake.args("EmailSubmission/set").is_empty());
    let kept = cache.load_draft(id).await.expect("load").expect("kept");
    assert!(kept.draft.body.ends_with(" local-only edits"));
}

/// A draft whose copy, `M1`, is in Trash: each send of it fails once, then
/// a new copy, `M2`, is made.
async fn trashed_copy() -> (FakeJmap, CacheHandle, DraftId) {
    let (cache, id) = cache_with_draft("bob@example.com").await;
    let saved = cache.load_draft(id.clone()).await.expect("load");
    let updated_at = saved.expect("saved").updated_at;
    cache
        .mark_draft_synced(id.clone(), "M1".into(), updated_at)
        .await
        .expect("synced");
    queue(&cache, &id).await.expect("queue");
    let fake = FakeJmap::start().await;
    sending_server(&fake);
    super::tests::submitted_as(&fake, &[]);
    fake.on(
        "Email/get",
        |_| json!({"list":[{"id":"M1","keywords":{"$draft":true},"mailboxIds":{"trash":true}}]}),
    )
    .on("Email/set", |args| match args.get("create") {
        Some(_) => json!({ "created": { "draft": { "id": "M2" } } }),
        None => json!({}),
    });
    let drained = drain(&fake.client(), &cache, "a").await.expect("drain");
    assert_eq!(drained.failed.len(), 1, "reported first");
    assert!(fake.args("EmailSubmission/set").is_empty());
    (fake, cache, id)
}

async fn sends_a_new_copy(fake: &FakeJmap, cache: &CacheHandle, id: DraftId) {
    let drained = drain(&fake.client(), cache, "a").await.expect("drain");
    assert_eq!(drained.sent, [id]);
    let sent = fake.args("EmailSubmission/set");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["create"]["send"]["emailId"], "M2");
    assert!(
        fake.args("Email/set")
            .iter()
            .all(|args| args.get("destroy").is_none()),
        "the trashed copy is left where the user put it"
    );
}

#[tokio::test]
async fn retrying_after_the_copy_was_trashed_sends_a_new_one() {
    let (fake, cache, id) = trashed_copy().await;
    retry(&cache, &id).await.expect("retry");
    sends_a_new_copy(&fake, &cache, id).await;
}

#[tokio::test]
async fn editing_after_the_copy_was_trashed_sends_a_new_one() {
    let (fake, cache, id) = trashed_copy().await;
    unqueue(&cache, &id).await.expect("unqueue");
    let mut saved = cache
        .load_draft(id.clone())
        .await
        .expect("load")
        .expect("saved");
    saved.draft.body.push_str(" edited");
    cache.save_draft(saved.draft).await.expect("save");
    queue(&cache, &id).await.expect("queue");
    sends_a_new_copy(&fake, &cache, id).await;
}

#[tokio::test]
async fn a_newer_copy_is_kept_when_the_old_one_changed() {
    let (cache, id) = cache_with_draft("bob@example.com").await;
    let saved = cache.load_draft(id.clone()).await.expect("load");
    let updated_at = saved.expect("saved").updated_at;
    queue(&cache, &id).await.expect("queue");
    let now = now_ms();
    assert!(cache.outbox_claim(id.clone(), now, 0).await.expect("claim"));
    cache
        .mark_draft_synced(id.clone(), "M2".into(), updated_at)
        .await
        .expect("synced");
    cache
        .outbox_fail_copy_changed(id.clone(), now, "changed".into(), "M1".into())
        .await
        .expect("fail");
    let kept = cache.load_draft(id).await.expect("load").expect("kept");
    assert_eq!(
        kept.sync,
        DraftSync::Synced {
            server_email_id: "M2".into()
        }
    );
}
