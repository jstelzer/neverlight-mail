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
