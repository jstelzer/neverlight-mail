//! Flag changes racing a sync (tla/Flags.tla, #294): once nothing is
//! pending and the cache's Email state is current, the cache shows the
//! server's flags. A sync under a pending change moves the state past it,
//! so whatever settles the change must not leave older flags behind.

use serde_json::{Value, json};

use crate::engine::models::{Folder, ThreadSummary};
use crate::engine::rights::MailboxRights;
use crate::engine::store::CacheHandle;
use crate::engine::sync::sync_email_changes;
use crate::engine::threads::{self, set_thread_flag};
use crate::engine::types::FlagOp;
use crate::fake_jmap::{FakeJmap, Fault};

const ACCOUNT: &str = "a";

/// `m1` in the inbox, as `Email/get` returns it, with `keywords`.
fn m1(keywords: Value) -> Value {
    json!({
        "id": "m1", "threadId": "T1", "mailboxIds": { "inbox": true },
        "keywords": keywords, "from": [{ "email": "carol@example.com" }],
        "subject": "m1", "receivedAt": "2026-01-10T10:00:00Z",
        "size": 100, "hasAttachment": false, "preview": "",
    })
}

fn get(email: Value) -> Value {
    json!({ "state": "e", "list": [email], "notFound": [] })
}

/// `Email/changes`: from `e1`, `m1` changed up to `to`; from `to`, nothing.
fn script_changes(fake: &FakeJmap, to: &'static str) {
    fake.on("Email/changes", move |args| {
        let since = args["sinceState"].as_str().unwrap_or_default().to_owned();
        let updated: Vec<&str> = if since == "e1" { vec!["m1"] } else { vec![] };
        json!({ "oldState": since, "newState": to, "created": [], "updated": updated,
                "destroyed": [], "hasMoreChanges": false })
    });
    fake.on(
        "Thread/get",
        |_| json!({ "state": "t", "list": [{ "id": "T1", "emailIds": ["m1"] }], "notFound": [] }),
    );
}

/// A cache holding `m1` unread and unstarred in the inbox, at Email state `e1`.
async fn cache() -> CacheHandle {
    let cache = CacheHandle::open_in_memory().expect("cache");
    let inbox = Folder {
        name: "inbox".into(),
        path: "inbox".into(),
        unread_count: 0,
        total_count: 0,
        mailbox_id: "inbox".into(),
        role: None,
        sort_order: 0,
        parent_id: None,
        rights: MailboxRights::ALL,
    };
    cache
        .save_folders(ACCOUNT.into(), vec![inbox])
        .await
        .expect("folders");
    let seed = FakeJmap::start().await;
    seed.on("Email/changes", |_| {
        json!({ "oldState": "e0", "newState": "e1",
        "created": ["m1"], "updated": [], "destroyed": [], "hasMoreChanges": false })
    });
    seed.on("Email/get", |_| get(m1(json!({}))));
    seed.on(
        "Thread/get",
        |_| json!({ "state": "t", "list": [{ "id": "T1", "emailIds": ["m1"] }], "notFound": [] }),
    );
    cache
        .set_state(ACCOUNT.into(), "Email".into(), "e0".into())
        .await
        .expect("state");
    sync_email_changes(&seed.client(), &cache, ACCOUNT)
        .await
        .expect("seed");
    cache
}

/// The inbox row as the cache shows it now.
async fn row(cache: &CacheHandle) -> ThreadSummary {
    cache
        .load_thread_row(ACCOUNT.into(), "inbox".into(), "T1".into())
        .await
        .expect("row")
        .expect("listed")
}

/// `m1` as the cache shows it: (read, starred).
async fn shown(cache: &CacheHandle) -> (bool, bool) {
    let conversation = threads::cached_conversation(cache, ACCOUNT, "T1", "inbox")
        .await
        .expect("conversation");
    let m1 = conversation.into_iter().next().expect("m1 cached");
    (m1.is_read, m1.is_starred)
}

/// Star `m1`; the server applies it but the reply is lost, after a sync saw
/// the star. The change failed as far as the app knows, so it reverts:
/// to the server's flags as the sync found them, starred.
#[tokio::test]
async fn a_lost_reply_reverts_to_what_the_sync_saw() {
    let fake = FakeJmap::start().await;
    script_changes(&fake, "e2");
    fake.on("Email/get", |_| get(m1(json!({ "$flagged": true }))));
    fake.on("Email/set", |_| json!({ "updated": { "m1": null } }));
    fake.fail("Email/set", Fault::Drop);
    let cache = cache().await;

    let held = fake.hold("Email/set");
    let starring = tokio::spawn({
        let (client, cache, row) = (fake.client(), cache.clone(), row(&cache).await);
        async move { set_thread_flag(&client, &cache, &row, FlagOp::SetFlagged(true)).await }
    });
    held.arrived().await;
    sync_email_changes(&fake.client(), &cache, ACCOUNT)
        .await
        .expect("sync under the pending star");
    held.release();
    assert!(starring.await.expect("join").is_err(), "the reply was lost");

    sync_email_changes(&fake.client(), &cache, ACCOUNT)
        .await
        .expect("sync");
    assert_eq!(
        shown(&cache).await,
        (false, true),
        "the server's star is lost"
    );
}

/// Mark `m1` read while another device stars it; a sync sees both before
/// the reply lands. Settling the read must not write back the star as it
/// was when the change started.
#[tokio::test]
async fn a_settled_change_keeps_another_devices_change() {
    let fake = FakeJmap::start().await;
    script_changes(&fake, "e3");
    fake.on("Email/get", |_| {
        get(m1(json!({ "$seen": true, "$flagged": true })))
    });
    fake.on("Email/set", |_| json!({ "updated": { "m1": null } }));
    let cache = cache().await;

    let held = fake.hold("Email/set");
    let reading = tokio::spawn({
        let (client, cache, row) = (fake.client(), cache.clone(), row(&cache).await);
        async move { set_thread_flag(&client, &cache, &row, FlagOp::SetSeen(true)).await }
    });
    held.arrived().await;
    sync_email_changes(&fake.client(), &cache, ACCOUNT)
        .await
        .expect("sync under the pending read");
    held.release();
    reading.await.expect("join").expect("read");

    sync_email_changes(&fake.client(), &cache, ACCOUNT)
        .await
        .expect("sync");
    assert_eq!(
        shown(&cache).await,
        (true, true),
        "the other device's star is lost"
    );
}

/// Mark `m1` read; the server applies it, then the task is dropped (the app
/// quits, or a client abandons it) before it settles. A sync sees the read;
/// later the stale change expires, reverting to the server's flags as the
/// sync found them: read.
#[tokio::test]
async fn an_abandoned_change_expires_to_what_the_sync_saw() {
    let fake = FakeJmap::start().await;
    script_changes(&fake, "e2");
    fake.on("Email/get", |_| get(m1(json!({ "$seen": true }))));
    fake.on("Email/set", |_| json!({ "updated": { "m1": null } }));
    let cache = cache().await;

    let held = fake.hold("Email/set");
    let reading = tokio::spawn({
        let (client, cache, row) = (fake.client(), cache.clone(), row(&cache).await);
        async move { set_thread_flag(&client, &cache, &row, FlagOp::SetSeen(true)).await }
    });
    held.arrived().await;
    reading.abort();
    let _ = reading.await;
    held.release();
    sync_email_changes(&fake.client(), &cache, ACCOUNT)
        .await
        .expect("sync under the abandoned read");

    // Five minutes on: expire_pending_ops reverts ops older than its
    // argument; -1 makes this one old enough now.
    cache
        .expire_pending_ops(ACCOUNT.into(), -1)
        .await
        .expect("expire");
    sync_email_changes(&fake.client(), &cache, ACCOUNT)
        .await
        .expect("sync");
    assert_eq!(
        shown(&cache).await,
        (true, false),
        "the server's read is lost"
    );
}
