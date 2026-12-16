//! A send that outlives its claim (#258): a slow upload, or the app
//! suspended mid-send, while another drain (another app, or this one after
//! a reconnect) takes the expired claim and sends.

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
