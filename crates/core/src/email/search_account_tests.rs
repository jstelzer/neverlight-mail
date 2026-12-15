use jiff::tz::TimeZone;
use serde_json::json;

use super::*;
use crate::engine::search::SearchOrder;
use crate::fake_jmap::FakeJmap;

fn query(input: &str) -> SearchQuery {
    SearchQuery::parse_in(input, &TimeZone::UTC)
}

fn inbox() -> Folder {
    Folder {
        name: "Inbox".into(),
        path: "Inbox".into(),
        unread_count: 0,
        total_count: 0,
        mailbox_id: "mb-in".into(),
        role: Some("inbox".into()),
        sort_order: 0,
        parent_id: None,
        rights: Default::default(),
    }
}

const NEWEST: SearchFrom = SearchFrom::Start(SearchOrder::Newest);

/// A server whose search finds nothing, recording the filters it's asked.
async fn server() -> FakeJmap {
    let fake = FakeJmap::start().await;
    fake.on(
        "Email/query",
        |_| json!({ "ids": [], "queryState": "q1", "total": 0, "position": 0 }),
    );
    fake.on(
        "Email/get",
        |_| json!({ "list": [], "state": "s1", "notFound": [] }),
    );
    fake.on(
        "SearchSnippet/get",
        |_| json!({ "list": [], "notFound": [] }),
    );
    fake
}

#[tokio::test]
async fn not_connected_is_a_reconnect() {
    let cache = CacheHandle::open_in_memory().expect("cache");
    let err = search_account(None, &cache, "a", &[], &query("x"), &NEWEST, 10)
        .await
        .expect_err("no client");
    assert_eq!(err.recovery, Recovery::Reconnect);
}

#[tokio::test]
async fn in_all_without_the_folder_is_no_hits_and_asks_nothing() {
    let fake = server().await;
    let cache = CacheHandle::open_in_memory().expect("cache");
    let page = search_account(
        Some(&fake.client()),
        &cache,
        "a",
        &[inbox()],
        &query("in:all in:receipts x"),
        &NEWEST,
        10,
    )
    .await
    .expect("a page");
    assert!(page.hits.is_empty() && page.next.is_none());
    assert!(fake.methods().is_empty(), "nothing sent");
}

#[tokio::test]
async fn one_account_without_the_folder_fails() {
    let fake = server().await;
    let cache = CacheHandle::open_in_memory().expect("cache");
    let err = search_account(
        Some(&fake.client()),
        &cache,
        "a",
        &[inbox()],
        &query("in:receipts x"),
        &NEWEST,
        10,
    )
    .await
    .expect_err("unknown folder");
    assert_eq!(err.recovery, Recovery::Permanent);
}

#[tokio::test]
async fn with_no_folders_loaded_the_caches_are_read() {
    let fake = server().await;
    let cache = CacheHandle::open_in_memory().expect("cache");
    cache
        .save_folders("a".into(), vec![inbox()])
        .await
        .expect("folders");
    search_account(
        Some(&fake.client()),
        &cache,
        "a",
        &[],
        &query("in:inbox x"),
        &NEWEST,
        10,
    )
    .await
    .expect("searched");
    assert!(fake.methods().iter().any(|m| m == "Email/query"));
}
