//! Moves racing a sync (tla/Moves.tla, #305): once the cache's Email state
//! is current, the moved email is listed where the server has it. A sync
//! that saw the move saves the row in its new folder and moves the state
//! past it, so the move's own cleanup must not take that row away.

use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

use crate::engine::models::{Folder, ThreadSummary};
use crate::engine::rights::MailboxRights;
use crate::engine::store::CacheHandle;
use crate::engine::sync::sync_email_changes;
use crate::engine::threads::move_thread;
use crate::fake_jmap::{FakeJmap, Fault};

const ACCOUNT: &str = "a";

/// `Email/get`'s answer: `m1` in `mailbox`.
fn m1_in(mailbox: &str) -> Value {
    json!({ "state": "e", "notFound": [], "list": [{
        "id": "m1", "threadId": "T1", "mailboxIds": { mailbox: true },
        "keywords": {}, "from": [{ "email": "carol@example.com" }],
        "subject": "m1", "receivedAt": "2026-01-10T10:00:00Z",
        "size": 100, "hasAttachment": false, "preview": "",
    }] })
}

/// `Email/changes`: `m1` changed at each state before `last`, one state at
/// a time; from `last`, nothing.
fn script_changes(fake: &FakeJmap, last: u32) {
    fake.on("Email/changes", move |args| {
        let since = args["sinceState"].as_str().unwrap_or_default().to_owned();
        let at: u32 = since.trim_start_matches('e').parse().expect("state");
        let updated: Vec<&str> = if at < last { vec!["m1"] } else { vec![] };
        json!({ "oldState": since, "newState": format!("e{}", last.min(at + 1)),
                "created": [], "updated": updated, "destroyed": [],
                "hasMoreChanges": false })
    });
    fake.on("Email/set", |_| json!({ "updated": { "m1": null } }));
    fake.on(
        "Thread/get",
        |_| json!({ "state": "t", "list": [{ "id": "T1", "emailIds": ["m1"] }], "notFound": [] }),
    );
}

fn folder(name: &str) -> Folder {
    Folder {
        name: name.into(),
        path: name.into(),
        unread_count: 0,
        total_count: 0,
        mailbox_id: name.into(),
        role: None,
        sort_order: 0,
        parent_id: None,
        rights: MailboxRights::ALL,
    }
}

/// A cache holding `m1` in the inbox, at Email state `e1`.
async fn cache() -> CacheHandle {
    let cache = CacheHandle::open_in_memory().expect("cache");
    cache
        .save_folders(ACCOUNT.into(), vec![folder("inbox"), folder("archive")])
        .await
        .expect("folders");
    cache
        .set_state(ACCOUNT.into(), "Email".into(), "e0".into())
        .await
        .expect("state");
    let seed = FakeJmap::start().await;
    script_changes(&seed, 1);
    seed.on("Email/get", |_| m1_in("inbox"));
    sync(&seed, &cache).await;
    cache
}

async fn sync(fake: &FakeJmap, cache: &CacheHandle) {
    sync_email_changes(&fake.client(), cache, ACCOUNT)
        .await
        .expect("sync");
}

/// `m1`'s row in `mailbox`'s list, if it's there.
async fn row(cache: &CacheHandle, mailbox: &str) -> Option<ThreadSummary> {
    cache
        .load_thread_row(ACCOUNT.into(), mailbox.into(), "T1".into())
        .await
        .expect("row")
}

async fn assert_only_in_archive(cache: &CacheHandle) {
    assert!(row(cache, "inbox").await.is_none(), "still in the inbox");
    assert!(
        row(cache, "archive").await.is_some(),
        "gone from the archive"
    );
}

/// The move's own push starts a sync that lands before the move's reply:
/// the row it saved in the archive stays.
#[tokio::test]
async fn a_sync_that_saw_the_move_before_its_reply_keeps_the_email() {
    let fake = FakeJmap::start().await;
    script_changes(&fake, 2);
    fake.on("Email/get", |_| m1_in("archive"));
    let cache = cache().await;

    let held = fake.hold("Email/set");
    let moving = tokio::spawn({
        let (client, cache) = (fake.client(), cache.clone());
        let row = row(&cache, "inbox").await.expect("listed");
        async move { move_thread(&client, &cache, &row, "archive").await }
    });
    held.arrived().await;
    sync(&fake, &cache).await;
    held.release();
    moving.await.expect("join").expect("move");

    sync(&fake, &cache).await;
    assert_only_in_archive(&cache).await;
}

/// A sync that read the email before the move lands before its reply: the
/// email leaves the inbox with the move all the same, not a sync later (the
/// Mac looks for it there and would report the move as failed).
#[tokio::test]
async fn a_sync_that_missed_the_move_doesnt_keep_it_in_the_old_folder() {
    let fake = FakeJmap::start().await;
    script_changes(&fake, 2);
    let got = AtomicUsize::new(0);
    fake.on("Email/get", move |_| {
        m1_in(match got.fetch_add(1, Ordering::SeqCst) {
            0 => "inbox",
            _ => "archive",
        })
    });
    let cache = cache().await;

    let held = fake.hold("Email/set");
    let moving = tokio::spawn({
        let (client, cache) = (fake.client(), cache.clone());
        let row = row(&cache, "inbox").await.expect("listed");
        async move { move_thread(&client, &cache, &row, "archive").await }
    });
    held.arrived().await;
    sync(&fake, &cache).await;
    assert!(row(&cache, "inbox").await.is_some(), "read before the move");
    held.release();
    moving.await.expect("join").expect("move");

    assert_only_in_archive(&cache).await;
}

/// The server moved it but the reply was lost: the row stays where it was
/// until the next sync, which has the move.
#[tokio::test]
async fn a_move_whose_reply_was_lost_shows_after_the_next_sync() {
    let fake = FakeJmap::start().await;
    script_changes(&fake, 2);
    fake.on("Email/get", |_| m1_in("archive"));
    fake.fail("Email/set", Fault::LostReply);
    let cache = cache().await;

    let row = row(&cache, "inbox").await.expect("listed");
    let moved = move_thread(&fake.client(), &cache, &row, "archive").await;
    assert!(moved.is_err(), "the reply was lost");

    sync(&fake, &cache).await;
    assert_only_in_archive(&cache).await;
}

/// A sync that read the email before the move saves it after: back in the
/// inbox, but its state is from before the move too, so the next has it.
#[tokio::test]
async fn a_sync_that_read_before_the_move_is_corrected_by_the_next() {
    let fake = FakeJmap::start().await;
    script_changes(&fake, 3);
    let got = AtomicUsize::new(0);
    fake.on("Email/get", move |_| {
        m1_in(match got.fetch_add(1, Ordering::SeqCst) {
            0 => "inbox",
            _ => "archive",
        })
    });
    let cache = cache().await;

    let held = fake.hold("Email/get");
    let syncing = tokio::spawn({
        let (client, cache) = (fake.client(), cache.clone());
        async move { sync_email_changes(&client, &cache, ACCOUNT).await }
    });
    held.arrived().await;
    let listed = row(&cache, "inbox").await.expect("listed");
    move_thread(&fake.client(), &cache, &listed, "archive")
        .await
        .expect("move");
    assert!(row(&cache, "inbox").await.is_none(), "removed at once");
    held.release();
    syncing.await.expect("join").expect("sync");

    sync(&fake, &cache).await;
    assert_only_in_archive(&cache).await;
}
