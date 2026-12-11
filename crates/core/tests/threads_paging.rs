//! Integration tests: thread-list paging, coverage, conversations (Phase 5).
//!
//! Read-only against the server. Each test uses a fresh in-memory cache.

use std::collections::HashSet;

use neverlight_mail_core::backfill::{self, BackfillStep};
use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::models::{
    Coverage, CoverageEnd, Folder, PageEnd, ThreadCursor, ThreadSummary,
};
use neverlight_mail_core::store::CacheHandle;
use neverlight_mail_core::sync::{self, EmailChanges};
use neverlight_mail_core::threads;
use neverlight_mail_test_support::{connect_client, skip_if_no_env};

async fn setup() -> (JmapClient, CacheHandle, Vec<Folder>, String) {
    let (_session, client) = connect_client().await;
    let cache = CacheHandle::open_in_memory().expect("in-memory cache");
    let folders = sync::sync_mailboxes(&client, &cache, &client.account_id)
        .await
        .expect("sync mailboxes");
    let inbox = folders
        .iter()
        .find(|f| f.role.as_deref() == Some("inbox"))
        .expect("inbox")
        .mailbox_id
        .clone();
    (client, cache, folders, inbox)
}

/// Walk up to `pages` pages of `limit` threads.
async fn walk(
    client: &JmapClient,
    cache: &CacheHandle,
    mailbox_id: &str,
    limit: u32,
    pages: usize,
) -> Vec<ThreadSummary> {
    let mut all = Vec::new();
    let mut after: Option<ThreadCursor> = None;
    for _ in 0..pages {
        let page = threads::threads_page(
            client,
            cache,
            &client.account_id,
            mailbox_id,
            after.clone(),
            limit,
        )
        .await
        .expect("threads_page");
        all.extend(page.threads);
        match page.end {
            PageEnd::More(cursor) => after = Some(cursor),
            PageEnd::End => break,
        }
    }
    all
}

/// The server's own newest-first collapsed thread list, by thread ID.
async fn server_thread_ids(client: &JmapClient, mailbox_id: &str, limit: u32) -> Vec<String> {
    let resp = client
        .call(vec![
            client.method(
                "Email/query",
                serde_json::json!({
                    "filter": { "inMailbox": mailbox_id },
                    "sort": [{ "property": "receivedAt", "isAscending": false }],
                    "collapseThreads": true,
                    "limit": limit,
                }),
                "q0",
            ),
            client.method(
                "Email/get",
                serde_json::json!({
                    "#ids": JmapClient::result_ref("q0", "Email/query", "/ids"),
                    "properties": ["threadId"],
                }),
                "g0",
            ),
        ])
        .await
        .expect("server query");
    let get = &resp
        .method_responses
        .iter()
        .find(|mc| mc.2 == "g0")
        .expect("Email/get")
        .1;
    get["list"]
        .as_array()
        .expect("list")
        .iter()
        .map(|e| e["threadId"].as_str().expect("threadId").to_string())
        .collect()
}

#[tokio::test]
async fn pages_are_ordered_unique_and_match_the_server() {
    skip_if_no_env!();
    let (client, cache, _folders, inbox) = setup().await;

    let walked = walk(&client, &cache, &inbox, 5, 3).await;
    eprintln!("walked {} threads", walked.len());

    let mut seen = HashSet::new();
    for t in &walked {
        assert!(
            seen.insert(&t.thread_id),
            "duplicate thread {}",
            t.thread_id
        );
        assert_eq!(t.latest.context_mailbox_id, inbox);
        assert!(t.message_count >= 1);
    }
    for pair in walked.windows(2) {
        assert!(
            pair[0].latest.timestamp >= pair[1].latest.timestamp,
            "threads out of order"
        );
    }

    // Ties at the boundary may order differently, so allow a margin.
    let server: HashSet<String> = server_thread_ids(&client, &inbox, walked.len() as u32 + 5)
        .await
        .into_iter()
        .collect();
    for t in &walked {
        assert!(
            server.contains(&t.thread_id),
            "thread {} not in the server's head",
            t.thread_id
        );
    }

    let coverage = cache
        .get_coverage(client.account_id.clone(), inbox.clone())
        .await
        .expect("coverage");
    assert!(matches!(coverage, Coverage::Covered { .. }));
}

#[tokio::test]
async fn conversation_matches_thread_get() {
    skip_if_no_env!();
    let (client, cache, folders, inbox) = setup().await;

    let walked = walk(&client, &cache, &inbox, 20, 1).await;
    let Some(thread) = walked
        .iter()
        .find(|t| t.message_count > 1)
        .or(walked.first())
    else {
        eprintln!("SKIP: inbox is empty");
        return;
    };

    let conversation = threads::load_conversation(
        &client,
        &cache,
        &client.account_id,
        &thread.thread_id,
        &inbox,
    )
    .await
    .expect("load_conversation");
    eprintln!(
        "thread {}: {} emails in conversation",
        thread.thread_id,
        conversation.len()
    );

    let resp = client
        .call(vec![client.method(
            "Thread/get",
            serde_json::json!({ "ids": [thread.thread_id] }),
            "t0",
        )])
        .await
        .expect("Thread/get");
    let server_ids: HashSet<String> = resp.method_responses[0].1["list"][0]["emailIds"]
        .as_array()
        .expect("emailIds")
        .iter()
        .map(|v| v.as_str().expect("id").to_string())
        .collect();

    let hidden: HashSet<&str> = folders
        .iter()
        .filter(|f| matches!(f.role.as_deref(), Some("trash" | "junk")))
        .map(|f| f.mailbox_id.as_str())
        .collect();

    assert!(
        conversation
            .iter()
            .any(|m| m.email_id == thread.latest.email_id)
    );
    for m in &conversation {
        assert!(
            server_ids.contains(&m.email_id),
            "{} not in thread",
            m.email_id
        );
        assert!(
            m.mailbox_ids.iter().any(|mb| !hidden.contains(mb.as_str())),
            "{} is only in Trash/Junk",
            m.email_id
        );
    }
    for pair in conversation.windows(2) {
        assert!(pair[0].timestamp <= pair[1].timestamp, "not oldest first");
    }

    let cached =
        threads::cached_conversation(&cache, &client.account_id, &thread.thread_id, &inbox)
            .await
            .expect("cached_conversation");
    assert_eq!(cached.len(), conversation.len());
}

#[tokio::test]
async fn email_changes_start_after_first_page() {
    skip_if_no_env!();
    let (client, cache, _folders, inbox) = setup().await;

    let before = sync::sync_email_changes(&client, &cache, &client.account_id)
        .await
        .expect("changes before");
    assert_eq!(before, EmailChanges::NotStarted);

    walk(&client, &cache, &inbox, 5, 1).await;

    let after = sync::sync_email_changes(&client, &cache, &client.account_id)
        .await
        .expect("changes after");
    assert!(
        matches!(after, EmailChanges::Applied { .. }),
        "expected Applied, got {after:?}"
    );
}

#[tokio::test]
async fn backfill_extends_coverage_until_its_cap() {
    skip_if_no_env!();
    let (client, cache, _folders, inbox) = setup().await;
    let account = client.account_id.clone();
    let cap = 2 * threads::THREAD_PAGE_SIZE;

    let mut steps = 0;
    loop {
        let step = backfill::backfill_batch(&client, &cache, &account, &inbox, Some(cap))
            .await
            .expect("backfill batch");
        if step == BackfillStep::Done {
            break;
        }
        steps += 1;
        assert!(steps <= 10, "backfill didn't stop at its cap");
    }

    let cached = cache
        .count_mailbox_emails(account.clone(), inbox.clone())
        .await
        .expect("count");
    let coverage = cache
        .get_coverage(account, inbox.clone())
        .await
        .expect("coverage");
    let Coverage::Covered { end, .. } = coverage else {
        panic!("backfill left the inbox uncovered");
    };
    assert!(
        cached >= cap || end == CoverageEnd::Reached,
        "stopped at {cached} emails with more on the server"
    );

    // The first page now comes from what backfill fetched. Ties at the
    // boundary may order differently, so allow a margin.
    let limit = threads::THREAD_PAGE_SIZE;
    let listed = walk(&client, &cache, &inbox, limit, 1).await;
    let server: HashSet<String> = server_thread_ids(&client, &inbox, limit + 5)
        .await
        .into_iter()
        .collect();
    for t in &listed {
        assert!(
            server.contains(&t.thread_id),
            "thread {} not in the server's head",
            t.thread_id
        );
    }
}
