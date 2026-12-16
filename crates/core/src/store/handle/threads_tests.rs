use crate::engine::models::Coverage;
use crate::engine::models::{
    CoverageEnd, CoverageMark, FetchedThreadPage, MessageSummary, ThreadPageRequest,
};
use crate::engine::store::test_support::{ACCOUNT, email, folder};
use crate::engine::store::{CacheHandle, StateBase};

/// A cache with the standard folders and `messages` saved as inbox's head
/// page, whole mailbox covered.
async fn cache_with(messages: Vec<MessageSummary>) -> CacheHandle {
    let cache = CacheHandle::open_in_memory().expect("open cache");
    cache
        .save_folders(
            ACCOUNT.into(),
            vec![folder("inbox", Some("inbox")), folder("sent", Some("sent"))],
        )
        .await
        .expect("save folders");
    let oldest = messages
        .iter()
        .min_by_key(|m| m.timestamp)
        .map(|m| CoverageMark {
            email_id: m.email_id.clone(),
            received_at: m.timestamp,
        });
    let page = FetchedThreadPage {
        messages,
        oldest,
        end: CoverageEnd::Reached,
        email_state: None,
    };
    cache
        .save_thread_page(
            ACCOUNT.into(),
            "inbox".into(),
            ThreadPageRequest::Head,
            page,
            StateBase(None),
        )
        .await
        .expect("save page");
    cache
}

fn ids(messages: &[MessageSummary]) -> Vec<&str> {
    messages.iter().map(|m| m.email_id.as_str()).collect()
}

#[tokio::test]
async fn a_saved_page_is_covered_listed_and_counted() {
    let cache = cache_with(vec![
        email("e1", "t1", &["inbox"], 100),
        email("e2", "t1", &["sent"], 200),
        email("e3", "t2", &["inbox"], 300),
    ])
    .await;

    let coverage = cache
        .get_coverage(ACCOUNT.into(), "inbox".into())
        .await
        .expect("coverage");
    assert!(matches!(
        coverage,
        Coverage::Covered {
            end: CoverageEnd::Reached,
            ..
        }
    ));

    let page = cache
        .load_threads(ACCOUNT.into(), "inbox".into(), None, 50)
        .await
        .expect("load threads");
    let threads: Vec<&str> = page.threads.iter().map(|t| t.thread_id.as_str()).collect();
    assert_eq!(threads, ["t2", "t1"]);

    let count = cache
        .count_mailbox_emails(ACCOUNT.into(), "inbox".into())
        .await
        .expect("count");
    assert_eq!(count, 2);

    let row = cache
        .load_thread_row(ACCOUNT.into(), "inbox".into(), "t1".into())
        .await
        .expect("row")
        .expect("t1 is listed in inbox");
    assert_eq!(row.message_count, 2);
}

#[tokio::test]
async fn a_conversation_spans_mailboxes_and_follows_the_server() {
    let cache = cache_with(vec![
        email("e1", "t1", &["inbox"], 100),
        email("e2", "t1", &["sent"], 200),
    ])
    .await;
    let conversation = || cache.load_conversation(ACCOUNT.into(), "t1".into(), "inbox".into());
    assert_eq!(ids(&conversation().await.expect("load")), ["e1", "e2"]);

    cache
        .save_conversation(
            ACCOUNT.into(),
            "t1".into(),
            vec![
                email("e2", "t1", &["sent"], 200),
                email("e3", "t1", &["inbox"], 300),
            ],
            StateBase(None),
        )
        .await
        .expect("save conversation");
    assert_eq!(ids(&conversation().await.expect("load")), ["e2", "e3"]);
}

#[tokio::test]
async fn resetting_coverage_uncovers_the_mailbox() {
    let cache = cache_with(vec![email("e1", "t1", &["inbox"], 100)]).await;
    cache.reset_coverage(ACCOUNT.into()).await.expect("reset");
    let coverage = cache
        .get_coverage(ACCOUNT.into(), "inbox".into())
        .await
        .expect("coverage");
    assert_eq!(coverage, Coverage::Uncovered);
}
