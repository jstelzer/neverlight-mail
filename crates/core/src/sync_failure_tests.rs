//! Sync against a server that fails (#16): each test injects one failure
//! into `FakeJmap` and checks what the caller is told to do (`Recovery`) and
//! what the cache holds afterwards: a batch is applied whole or not at all,
//! and its state token moves only with it.

use serde_json::{Value, json};

use super::{EmailChanges, sync_email_changes, sync_mailboxes};
use crate::engine::error::Recovery;
use crate::engine::models::{Coverage, Folder};
use crate::engine::rights::MailboxRights;
use crate::engine::store::{CacheHandle, StateBase};
use crate::fake_jmap::{FakeJmap, Fault};

const ACCOUNT: &str = "a";

/// `Email/changes`: for each `sinceState`, the new state, what it created,
/// and whether there's more.
fn changes(fake: &FakeJmap, script: &'static [(&str, &str, &[&str], bool)]) {
    fake.on("Email/changes", move |args| {
        let since = args["sinceState"].as_str().unwrap_or_default();
        let Some((_, new, created, more)) = script.iter().find(|(s, ..)| *s == since) else {
            panic!("no Email/changes scripted since {since}");
        };
        json!({ "oldState": since, "newState": new, "created": created, "updated": [],
                "destroyed": [], "hasMoreChanges": more })
    });
}

/// `Email/get` answers every id asked for, each its own thread in the inbox;
/// `Thread/get` answers each thread with its one email.
fn emails(fake: &FakeJmap) {
    fake.on("Email/get", |args| {
        let list: Vec<Value> = ids(args)
            .map(|id| {
                json!({
                    "id": id, "threadId": format!("T{id}"), "mailboxIds": { "inbox": true },
                    "keywords": {}, "from": [{ "email": "carol@example.com" }],
                    "subject": id, "receivedAt": "2026-01-10T10:00:00Z",
                    "size": 100, "hasAttachment": false, "preview": "",
                })
            })
            .collect();
        json!({ "state": "e", "list": list, "notFound": [] })
    });
    fake.on("Thread/get", |args| {
        let list: Vec<Value> = ids(args)
            .map(|t| json!({ "id": t, "emailIds": [t.trim_start_matches('T')] }))
            .collect();
        json!({ "state": "t", "list": list, "notFound": [] })
    });
}

fn ids(args: &Value) -> impl Iterator<Item = &str> {
    args["ids"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

fn folder(id: &str) -> Folder {
    Folder {
        name: id.into(),
        path: id.into(),
        unread_count: 0,
        total_count: 0,
        mailbox_id: id.into(),
        role: None,
        sort_order: 0,
        parent_id: None,
        rights: MailboxRights::ALL,
    }
}

/// A cache with an inbox, caught up to Email state `e1`.
async fn cache() -> CacheHandle {
    let cache = CacheHandle::open_in_memory().expect("cache");
    cache
        .save_folders(ACCOUNT.into(), vec![folder("inbox")])
        .await
        .expect("folders");
    cache
        .set_state(ACCOUNT.into(), "Email".into(), "e1".into())
        .await
        .expect("state");
    cache
}

async fn email_state(cache: &CacheHandle) -> Option<String> {
    cache
        .get_state(ACCOUNT.into(), "Email".into())
        .await
        .expect("state")
}

async fn in_inbox(cache: &CacheHandle) -> usize {
    cache
        .count_mailbox_emails(ACCOUNT.into(), "inbox".into())
        .await
        .expect("count") as usize
}

#[tokio::test]
async fn a_failed_fetch_after_the_changes_leaves_the_state_where_it_was() {
    let fake = FakeJmap::start().await;
    changes(&fake, &[("e1", "e2", &["M1"], false)]);
    emails(&fake);
    fake.fail("Email/get", Fault::status(500));
    let (client, cache) = (fake.client(), cache().await);

    let err = sync_email_changes(&client, &cache, ACCOUNT)
        .await
        .expect_err("the fetch fails");
    assert_eq!(err.recovery(), Recovery::RetryLater, "{err}");
    assert_eq!(email_state(&cache).await.as_deref(), Some("e1"));
    assert_eq!(in_inbox(&cache).await, 0);

    // The next sync asks for the same changes again, and applies them.
    let done = sync_email_changes(&client, &cache, ACCOUNT)
        .await
        .expect("sync");
    assert_eq!(
        done,
        EmailChanges::Applied {
            changed: 1,
            destroyed: 0,
            created: vec!["M1".to_string()],
        }
    );
    assert_eq!(email_state(&cache).await.as_deref(), Some("e2"));
    assert_eq!(in_inbox(&cache).await, 1);
    assert_eq!(
        fake.methods(),
        [
            "Email/changes",
            "Email/get",
            "Email/changes",
            "Email/get",
            "Thread/get"
        ]
    );
}

#[tokio::test]
async fn a_rejected_credential_mid_sync_changes_nothing() {
    let fake = FakeJmap::start().await;
    changes(&fake, &[("e1", "e2", &["M1"], false)]);
    emails(&fake);
    fake.fail("Email/get", Fault::status(401));
    let (client, cache) = (fake.client(), cache().await);

    let err = sync_email_changes(&client, &cache, ACCOUNT)
        .await
        .expect_err("401");
    assert_eq!(err.recovery(), Recovery::Reconnect, "{err}");
    assert_eq!(email_state(&cache).await.as_deref(), Some("e1"));
    assert_eq!(in_inbox(&cache).await, 0);
}

#[tokio::test]
async fn a_failure_in_a_later_batch_keeps_the_batches_before_it() {
    let fake = FakeJmap::start().await;
    changes(
        &fake,
        &[("e1", "e2", &["M1"], true), ("e2", "e3", &["M2"], false)],
    );
    emails(&fake);
    fake.pass("Email/changes")
        .fail("Email/changes", Fault::Method("serverFail"));
    let (client, cache) = (fake.client(), cache().await);

    let err = sync_email_changes(&client, &cache, ACCOUNT)
        .await
        .expect_err("the second batch fails");
    assert_eq!(err.recovery(), Recovery::RetryLater, "{err}");
    assert_eq!(
        email_state(&cache).await.as_deref(),
        Some("e2"),
        "batch 1 kept"
    );
    assert_eq!(in_inbox(&cache).await, 1);

    let EmailChanges::Applied { created, .. } = sync_email_changes(&client, &cache, ACCOUNT)
        .await
        .expect("resumes from e2")
    else {
        panic!("not applied")
    };
    assert_eq!(created, ["M1", "M2"], "both pages reach the sorting rules");
    assert_eq!(email_state(&cache).await.as_deref(), Some("e3"));
    assert_eq!(in_inbox(&cache).await, 2);
    let since: Vec<_> = fake
        .args("Email/changes")
        .iter()
        .map(|a| a["sinceState"].clone())
        .collect();
    assert_eq!(since, ["e1", "e2", "e2"]);
}

#[tokio::test]
async fn a_server_that_cant_calculate_changes_resets_coverage() {
    let fake = FakeJmap::start().await;
    changes(&fake, &[("e1", "e2", &["M1"], false)]);
    emails(&fake);
    let (client, cache) = (fake.client(), cache().await);
    sync_email_changes(&client, &cache, ACCOUNT)
        .await
        .expect("first sync");
    assert_eq!(in_inbox(&cache).await, 1);

    fake.fail("Email/changes", Fault::Method("cannotCalculateChanges"));
    let done = sync_email_changes(&client, &cache, ACCOUNT)
        .await
        .expect("a reset, not an error");
    assert_eq!(done, EmailChanges::Reset);
    // Every mailbox fetches its head again on its next page.
    assert_eq!(email_state(&cache).await, None);
    assert_eq!(in_inbox(&cache).await, 0);
    let coverage = cache
        .get_coverage(ACCOUNT.into(), "inbox".into())
        .await
        .expect("coverage");
    assert!(matches!(coverage, Coverage::Uncovered), "{coverage:?}");
}

#[tokio::test]
async fn a_busy_server_is_asked_again_after_its_retry_after() {
    let fake = FakeJmap::start().await;
    changes(&fake, &[("e1", "e2", &[], false)]);
    let busy = Fault::Status {
        status: 503,
        retry_after: Some(0),
    };
    fake.fail("Email/changes", busy.clone()).fail(
        "Email/changes",
        Fault::Status {
            status: 429,
            retry_after: Some(0),
        },
    );
    let (client, cache) = (fake.client(), cache().await);

    sync_email_changes(&client, &cache, ACCOUNT)
        .await
        .expect("the third try answers");
    assert_eq!(fake.methods().len(), 3);
    assert_eq!(email_state(&cache).await.as_deref(), Some("e2"));
}

#[tokio::test]
async fn a_server_that_stays_busy_is_given_up_on_after_three_retries() {
    let fake = FakeJmap::start().await;
    changes(&fake, &[("e1", "e2", &[], false)]);
    for _ in 0..4 {
        fake.fail(
            "Email/changes",
            Fault::Status {
                status: 503,
                retry_after: Some(0),
            },
        );
    }
    let (client, cache) = (fake.client(), cache().await);

    let err = sync_email_changes(&client, &cache, ACCOUNT)
        .await
        .expect_err("still busy");
    assert_eq!(err.recovery(), Recovery::RetryLater, "{err}");
    assert_eq!(fake.methods().len(), 4, "the first try and three more");
    assert_eq!(email_state(&cache).await.as_deref(), Some("e1"));
}

#[tokio::test]
async fn a_dropped_connection_is_tried_again() {
    let fake = FakeJmap::start().await;
    changes(&fake, &[("e1", "e2", &["M1"], false)]);
    emails(&fake);
    fake.fail("Email/get", Fault::Drop);
    let (client, cache) = (fake.client(), cache().await);

    sync_email_changes(&client, &cache, ACCOUNT)
        .await
        .expect("the retry answers");
    assert_eq!(in_inbox(&cache).await, 1);
    assert_eq!(fake.args("Email/get").len(), 2);
}

/// A body that isn't JSON (a proxy's page, a cut-off response) is worth
/// trying again; JSON the client can't read isn't.
#[tokio::test]
async fn a_response_that_isnt_json_is_tried_again_later() {
    for (fault, recovery) in [
        (Fault::Garbled, Recovery::RetryLater),
        (Fault::WrongShape, Recovery::Permanent),
    ] {
        let fake = FakeJmap::start().await;
        changes(&fake, &[("e1", "e2", &["M1"], false)]);
        emails(&fake);
        fake.fail("Email/changes", fault.clone());
        let (client, cache) = (fake.client(), cache().await);

        let err = sync_email_changes(&client, &cache, ACCOUNT)
            .await
            .expect_err("unreadable");
        assert_eq!(err.recovery(), recovery, "{fault:?}: {err}");
        assert_eq!(email_state(&cache).await.as_deref(), Some("e1"));
    }
}

#[tokio::test]
async fn mailbox_changes_it_cant_calculate_fetch_every_mailbox() {
    let fake = FakeJmap::start().await;
    fake.fail("Mailbox/changes", Fault::Method("cannotCalculateChanges"))
        .on("Mailbox/get", |_| {
            json!({ "state": "m2", "notFound": [], "list": [
                { "id": "inbox", "name": "Inbox", "role": "inbox" },
                { "id": "new", "name": "New" },
            ]})
        });
    let (client, cache) = (fake.client(), cache().await);
    cache
        .save_folders_and_set_state(
            ACCOUNT.into(),
            vec![folder("inbox"), folder("gone")],
            StateBase(None),
            "m1".into(),
        )
        .await
        .expect("folders");

    let folders = sync_mailboxes(&client, &cache, ACCOUNT)
        .await
        .expect("a full sync, not an error");
    let mut ids: Vec<_> = folders.iter().map(|f| f.mailbox_id.clone()).collect();
    ids.sort();
    assert_eq!(ids, ["inbox", "new"]);
    let mut cached: Vec<_> = cache
        .load_folders(ACCOUNT.into())
        .await
        .expect("load")
        .into_iter()
        .map(|f| f.mailbox_id)
        .collect();
    cached.sort();
    assert_eq!(cached, ["inbox", "new"], "the deleted mailbox is gone");
    let state = cache
        .get_state(ACCOUNT.into(), "Mailbox".into())
        .await
        .expect("state");
    assert_eq!(state.as_deref(), Some("m2"));
}

#[tokio::test]
async fn a_full_mailbox_fetch_that_fails_keeps_the_folders() {
    let fake = FakeJmap::start().await;
    fake.fail("Mailbox/changes", Fault::Method("cannotCalculateChanges"))
        .fail("Mailbox/get", Fault::status(500));
    let (client, cache) = (fake.client(), cache().await);
    cache
        .save_folders_and_set_state(
            ACCOUNT.into(),
            vec![folder("inbox"), folder("archive")],
            StateBase(None),
            "m1".into(),
        )
        .await
        .expect("folders");

    let err = sync_mailboxes(&client, &cache, ACCOUNT)
        .await
        .expect_err("the full fetch fails");
    assert_eq!(err.recovery(), Recovery::RetryLater, "{err}");
    let cached = cache.load_folders(ACCOUNT.into()).await.expect("load");
    assert_eq!(cached.len(), 2);
    let state = cache
        .get_state(ACCOUNT.into(), "Mailbox".into())
        .await
        .expect("state");
    assert_eq!(
        state.as_deref(),
        Some("m1"),
        "asks for changes again next time"
    );
}

/// #259: a sync running when its account is removed mustn't write the
/// account back into the cache.
#[tokio::test]
async fn a_sync_that_lands_after_its_account_is_removed_writes_nothing() {
    let fake = FakeJmap::start().await;
    fake.on("Mailbox/get", |_| {
        json!({ "state": "m1", "list": [{ "id": "inbox", "name": "Inbox", "role": "inbox",
                 "parentId": null, "sortOrder": 0, "totalEmails": 0, "unreadEmails": 0,
                 "myRights": {} }] })
    });
    let cache = CacheHandle::open_in_memory().expect("cache");
    let held = fake.hold("Mailbox/get");
    let syncing = tokio::spawn({
        let (client, cache) = (fake.client(), cache.clone());
        async move { sync_mailboxes(&client, &cache, ACCOUNT).await }
    });
    held.arrived().await;

    cache.remove_account(ACCOUNT.into()).await.expect("remove");
    held.release();
    let _ = syncing.await.expect("join");

    let folders = cache.load_folders(ACCOUNT.into()).await.expect("folders");
    assert!(folders.is_empty(), "written back: {folders:?}");
    let state = cache
        .get_state(ACCOUNT.into(), "Mailbox".into())
        .await
        .expect("state");
    assert_eq!(state, None);
}

#[tokio::test]
async fn first_page_cannot_skip_a_concurrent_delivery() {
    use crate::engine::threads::threads_page;
    let fake = FakeJmap::start().await;
    let cache = CacheHandle::open_in_memory().expect("open");
    cache
        .save_folders(ACCOUNT.into(), vec![folder("inbox")])
        .await
        .expect("folders");
    // Empty mailbox at query time. M1 arrives before either dependent
    // get, so their lists are empty but their states include M1.
    fake.on(
        "Email/query",
        |_| json!({ "queryState": "q", "ids": [], "position": 0 }),
    )
    .on("Email/get", |args| {
        let state = if args["ids"] == json!([]) { "e1" } else { "e2" };
        json!({ "state": state, "list": [], "notFound": [] })
    })
    .on("Thread/get", |_| json!({ "state": "t", "list": [] }));
    let client = fake.client();
    let first = threads_page(&client, &cache, ACCOUNT, "inbox", None, 50)
        .await
        .expect("first page");
    assert!(first.threads.is_empty());
    assert_eq!(email_state(&cache).await.as_deref(), Some("e1"));
    changes(&fake, &[("e1", "e2", &["M1"], false)]);
    emails(&fake);
    sync_email_changes(&client, &cache, ACCOUNT)
        .await
        .expect("refresh");
    let page = threads_page(&client, &cache, ACCOUNT, "inbox", None, 50)
        .await
        .expect("refreshed page");
    assert_eq!(page.threads.len(), 1);
    assert_eq!(page.threads[0].latest.email_id, "M1");
}
