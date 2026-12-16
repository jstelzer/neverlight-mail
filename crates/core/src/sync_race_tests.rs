//! Sync racing other writes of the same emails, and recovering from a reset
//! (tla/Sync.tla): the Email state token must never vouch for a change the
//! cache doesn't hold, or the next sync starts past it and nothing fetches
//! that email again until it changes once more.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

use super::{sync_email_changes, sync_mailboxes};
use crate::engine::models::Folder;
use crate::engine::rights::MailboxRights;
use crate::engine::store::CacheHandle;
use crate::engine::threads;
use crate::fake_jmap::FakeJmap;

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

fn changes(since: &str, new: &str, updated: &[&str]) -> Value {
    json!({ "oldState": since, "newState": new, "created": [], "updated": updated,
            "destroyed": [], "hasMoreChanges": false })
}

/// A cache holding `m1` unread in the inbox, caught up to Email state `e1`.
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
    // Seeded by a sync of its own: m1 arrives at e1.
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

/// `m1` as the cache has it now.
async fn cached_m1(cache: &CacheHandle) -> crate::engine::models::MessageSummary {
    let conversation = threads::cached_conversation(cache, ACCOUNT, "T1", "inbox")
        .await
        .expect("conversation");
    conversation.into_iter().next().expect("m1 cached")
}

async fn email_state(cache: &CacheHandle) -> Option<String> {
    cache
        .get_state(ACCOUNT.into(), "Email".into())
        .await
        .expect("state")
}

/// A conversation fetched before `m1` was read elsewhere, whose reply lands
/// after the sync that saw the read: its older copy mustn't replace the
/// newer one under the newer state.
#[tokio::test]
async fn a_conversation_fetched_before_a_change_doesnt_undo_it() {
    let fake = FakeJmap::start().await;
    fake.on("Email/changes", |args| match args["sinceState"].as_str() {
        Some("e1") => changes("e1", "e2", &["m1"]),
        _ => changes("e2", "e2", &[]),
    });
    fake.on(
        "Thread/get",
        |_| json!({ "state": "t", "list": [{ "id": "T1", "emailIds": ["m1"] }], "notFound": [] }),
    );
    // The conversation's first Email/get (#ids, after Thread/get) was
    // answered by the server before the read; the sync's (ids), and any
    // conversation fetch after, see it.
    let before_read = Arc::new(AtomicUsize::new(0));
    fake.on("Email/get", move |args| match args.get("#ids") {
        Some(_) if before_read.fetch_add(1, Ordering::SeqCst) == 0 => get(m1(json!({}))),
        _ => get(m1(json!({ "$seen": true }))),
    });
    let cache = cache().await;

    let held = fake.hold("Thread/get");
    let opening = tokio::spawn({
        let (client, cache) = (fake.client(), cache.clone());
        async move { threads::load_conversation(&client, &cache, ACCOUNT, "T1", "inbox").await }
    });
    held.arrived().await;
    sync_email_changes(&fake.client(), &cache, ACCOUNT)
        .await
        .expect("sync");
    assert!(cached_m1(&cache).await.is_read, "the sync applied the read");
    held.release();
    let _ = opening.await.expect("join");

    // Nothing changes after: the next sync has nothing to fetch.
    sync_email_changes(&fake.client(), &cache, ACCOUNT)
        .await
        .expect("sync");
    assert_eq!(email_state(&cache).await.as_deref(), Some("e2"));
    assert!(
        cached_m1(&cache).await.is_read,
        "the read the cache's state vouches for is lost"
    );
    let fetched = fake.methods().iter().filter(|m| *m == "Thread/get").count();
    assert_eq!(fetched, 2, "the overtaken conversation is fetched again");
}

/// The same for a thread-list page: one fetched before the read, landing
/// after the sync that saw it, is fetched again instead of saved.
#[tokio::test]
async fn a_page_fetched_before_a_change_doesnt_undo_it() {
    let fake = FakeJmap::start().await;
    fake.on("Email/changes", |args| match args["sinceState"].as_str() {
        Some("e1") => changes("e1", "e2", &["m1"]),
        _ => changes("e2", "e2", &[]),
    });
    fake.on("Email/query", |_| {
        json!({ "queryState": "q", "ids": ["m1"], "position": 0, "canCalculateChanges": false })
    });
    fake.on(
        "Thread/get",
        |_| json!({ "state": "t", "list": [{ "id": "T1", "emailIds": ["m1"] }], "notFound": [] }),
    );
    // The first page's two Email/gets (#ids) were answered before the read.
    let before_read = Arc::new(AtomicUsize::new(0));
    fake.on("Email/get", move |args| match args.get("#ids") {
        Some(_) if before_read.fetch_add(1, Ordering::SeqCst) < 2 => get(m1(json!({}))),
        _ => get(m1(json!({ "$seen": true }))),
    });
    let cache = cache().await;

    let held = fake.hold("Email/query");
    let paging = tokio::spawn({
        let (client, cache) = (fake.client(), cache.clone());
        async move { threads::threads_page(&client, &cache, ACCOUNT, "inbox", None, 50).await }
    });
    held.arrived().await;
    sync_email_changes(&fake.client(), &cache, ACCOUNT)
        .await
        .expect("sync");
    held.release();
    let page = paging.await.expect("join").expect("page");

    assert_eq!(page.threads.len(), 1);
    assert_eq!(email_state(&cache).await.as_deref(), Some("e2"));
    assert!(cached_m1(&cache).await.is_read, "the page undid the read");
    let fetched = fake
        .methods()
        .iter()
        .filter(|m| *m == "Email/query")
        .count();
    assert_eq!(fetched, 2, "the overtaken page is fetched again");
}

/// Two syncs from the same state: the one that saw less commits last. Its
/// older state and copy mustn't replace the newer ones, or a third sync,
/// started from the newer state, carries the cache past the change it lost.
#[tokio::test]
async fn a_sync_that_saw_less_doesnt_undo_one_that_saw_more() {
    let fake = FakeJmap::start().await;
    // e2: m1 read. e3: m1 read and starred.
    let asked = Arc::new(AtomicUsize::new(0));
    fake.on("Email/changes", {
        let asked = asked.clone();
        move |args| match args["sinceState"].as_str() {
            Some("e1") if asked.fetch_add(1, Ordering::SeqCst) == 0 => changes("e1", "e2", &["m1"]),
            Some("e1") => changes("e1", "e3", &["m1"]),
            _ => changes("e3", "e3", &[]),
        }
    });
    // Answered in the order the server answers them: the first sync's (held,
    // so answered last) was the server's answer at e2.
    let got = Arc::new(AtomicUsize::new(0));
    fake.on("Email/get", move |_| {
        match got.fetch_add(1, Ordering::SeqCst) {
            0 => get(m1(json!({ "$seen": true, "$flagged": true }))),
            _ => get(m1(json!({ "$seen": true }))),
        }
    });
    let cache = cache().await;

    // The first sync asks for changes since e1, sees e2, and its fetch waits.
    let first_get = fake.hold("Email/get");
    let first = tokio::spawn({
        let (client, cache) = (fake.client(), cache.clone());
        async move { sync_email_changes(&client, &cache, ACCOUNT).await }
    });
    first_get.arrived().await;
    // A second sync from e1 sees e3 and commits it.
    sync_email_changes(&fake.client(), &cache, ACCOUNT)
        .await
        .expect("second sync");
    assert!(cached_m1(&cache).await.is_starred, "the second applied e3");
    // A third starts from e3; its Email/changes waits.
    let third_changes = fake.hold("Email/changes");
    let third = tokio::spawn({
        let (client, cache) = (fake.client(), cache.clone());
        async move { sync_email_changes(&client, &cache, ACCOUNT).await }
    });
    third_changes.arrived().await;

    first_get.release();
    let _ = first.await.expect("join");
    third_changes.release();
    let _ = third.await.expect("join");

    assert_eq!(email_state(&cache).await.as_deref(), Some("e3"));
    assert!(
        cached_m1(&cache).await.is_starred,
        "the star the cache's state vouches for is lost"
    );
}

/// The inbox, as `Mailbox/get` lists it at `state`, named `name`.
fn mailboxes(state: &str, name: &str) -> Value {
    json!({ "state": state, "list": [{ "id": "inbox", "name": name, "role": "inbox",
             "parentId": null, "sortOrder": 0, "totalEmails": 0, "unreadEmails": 0,
             "myRights": {} }] })
}

/// The folder sync (tla/Mailboxes.tla): a full listing read before a rename
/// lands after one read after it, and a sync that started from the newer
/// state finds nothing new. The older listing mustn't stand under the newer
/// state, or the folder keeps its old name until it changes again.
#[tokio::test]
async fn a_folder_listing_read_before_a_rename_doesnt_undo_it() {
    let fake = FakeJmap::start().await;
    // Answered in the order the server answers them: the first sync's
    // (held, so answered last) was the server's listing before the rename.
    let listed = Arc::new(AtomicUsize::new(0));
    fake.on("Mailbox/get", move |_| {
        match listed.fetch_add(1, Ordering::SeqCst) {
            0 => mailboxes("m2", "Renamed"),
            _ => mailboxes("m1", "Inbox"),
        }
    });
    fake.on("Mailbox/changes", |_| {
        json!({ "oldState": "m2", "newState": "m2", "created": [], "updated": [],
                "destroyed": [], "hasMoreChanges": false })
    });
    let cache = CacheHandle::open_in_memory().expect("cache");

    let first_get = fake.hold("Mailbox/get");
    let first = tokio::spawn({
        let (client, cache) = (fake.client(), cache.clone());
        async move { sync_mailboxes(&client, &cache, ACCOUNT).await }
    });
    first_get.arrived().await;
    sync_mailboxes(&fake.client(), &cache, ACCOUNT)
        .await
        .expect("second sync");
    let third_changes = fake.hold("Mailbox/changes");
    let third = tokio::spawn({
        let (client, cache) = (fake.client(), cache.clone());
        async move { sync_mailboxes(&client, &cache, ACCOUNT).await }
    });
    third_changes.arrived().await;

    first_get.release();
    let _ = first.await.expect("join");
    third_changes.release();
    let _ = third.await.expect("join");

    let state = cache
        .get_state(ACCOUNT.into(), "Mailbox".into())
        .await
        .expect("state");
    assert_eq!(state.as_deref(), Some("m2"));
    let folders = cache.load_folders(ACCOUNT.into()).await.expect("folders");
    let names: Vec<&str> = folders.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(
        names,
        ["Renamed"],
        "the rename the state vouches for is lost"
    );
}

/// After cannotCalculateChanges the cache can't vouch for any email it
/// kept, and the next page seeds a new state that claims all of them
/// (tla/Sync.tla, KeptRows). An email deleted on the server meanwhile,
/// and not on that page, must not stay in search: nothing will ever
/// report it again.
#[tokio::test]
async fn an_email_deleted_while_changes_couldnt_be_calculated_isnt_kept() {
    use crate::engine::search::SearchOrder;
    use crate::fake_jmap::Fault;

    let fake = FakeJmap::start().await;
    fake.fail("Email/changes", Fault::Method("cannotCalculateChanges"));
    fake.on("Email/changes", |args| {
        let since = args["sinceState"].as_str().unwrap_or_default();
        changes(since, since, &[])
    });
    // m1 is gone from the server; the inbox has m2.
    fake.on("Email/query", |_| {
        json!({ "queryState": "q", "ids": ["m2"], "position": 0, "canCalculateChanges": false })
    });
    fake.on(
        "Thread/get",
        |_| json!({ "state": "t", "list": [{ "id": "T2", "emailIds": ["m2"] }], "notFound": [] }),
    );
    fake.on("Email/get", |_| {
        let mut m2 = m1(json!({}));
        m2["id"] = "m2".into();
        m2["threadId"] = "T2".into();
        m2["subject"] = "m2".into();
        get(m2)
    });
    let cache = cache().await;
    let found = |query: &'static str| {
        let cache = cache.clone();
        async move {
            let hits = cache
                .search(ACCOUNT.into(), query.into(), SearchOrder::Newest)
                .await
                .expect("search");
            hits.into_iter().map(|m| m.email_id).collect::<Vec<_>>()
        }
    };
    assert_eq!(found("m1").await, ["m1"]);

    let reset = sync_email_changes(&fake.client(), &cache, ACCOUNT)
        .await
        .expect("sync");
    assert_eq!(reset, super::EmailChanges::Reset);
    threads::threads_page(&fake.client(), &cache, ACCOUNT, "inbox", None, 50)
        .await
        .expect("page");
    assert!(
        email_state(&cache).await.is_some(),
        "the page seeded a state"
    );
    sync_email_changes(&fake.client(), &cache, ACCOUNT)
        .await
        .expect("sync");

    assert_eq!(found("m2").await, ["m2"]);
    assert!(
        found("m1").await.is_empty(),
        "an email deleted on the server is still found"
    );
}
