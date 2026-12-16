use super::*;
use crate::engine::email::{SearchHit, SnippetPart};

/// An email `id` in `thread` of account `account`, received at `at`.
fn email(account: &str, id: &str, thread: &str, at: i64) -> MessageSummary {
    MessageSummary {
        account_id: account.into(),
        email_id: id.into(),
        subject: format!("subject {id}"),
        from: "bob@example.com".into(),
        to: String::new(),
        cc: String::new(),
        date: String::new(),
        is_read: false,
        is_starred: false,
        has_attachments: false,
        thread_id: Some(thread.into()),
        mailbox_ids: vec!["inbox".into()],
        timestamp: at,
        message_id: String::new(),
        in_reply_to: None,
        reply_to: None,
    }
}

/// A server page: emails as the server sends them, with no account set.
fn page(hits: Vec<MessageSummary>, more: bool) -> SearchPage {
    SearchPage {
        hits: hits
            .into_iter()
            .map(|email| SearchHit {
                snippet: Some(Snippet {
                    subject: Some(vec![SnippetPart::Match(email.email_id.clone())]),
                    preview: None,
                }),
                email: MessageSummary {
                    account_id: String::new(),
                    ..email
                },
            })
            .collect(),
        total: None,
        next: more.then_some(SearchFrom::Start(SearchOrder::Newest)),
    }
}

fn rows(results: &Results) -> Vec<(&str, Found)> {
    results
        .rows()
        .map(|r| (r.email.email_id.as_str(), r.found))
        .collect()
}

#[test]
fn the_cache_gives_one_row_per_thread() {
    let results = Results::new(
        SearchOrder::Newest,
        vec![
            email("a", "e3", "t1", 300),
            email("a", "e2", "t1", 200),
            email("a", "e1", "t2", 100),
        ],
    );
    assert_eq!(
        rows(&results),
        vec![("e3", Found::Cache), ("e1", Found::Cache)]
    );
    assert_eq!(results.server_status(), ServerStatus::NotAsked);
}

#[test]
fn server_hits_interleave_by_date_and_both_is_one_row() {
    let mut results = Results::new(
        SearchOrder::Newest,
        vec![email("a", "e5", "t5", 500), email("a", "e1", "t1", 100)],
    );
    results.asking("a");
    assert_eq!(results.server_status(), ServerStatus::Asking);
    results.server_page(
        "a",
        page(
            vec![email("a", "e5", "t5", 500), email("a", "e3", "t3", 300)],
            true,
        ),
    );
    assert_eq!(
        rows(&results),
        vec![
            ("e5", Found::Both),
            ("e3", Found::Server),
            ("e1", Found::Cache)
        ]
    );
    let row = results.rows().next().expect("a row");
    assert_eq!(row.email.account_id, "a");
    assert!(row.snippet.is_some(), "the server's snippet for its email");
    assert_eq!(
        results.server_status(),
        ServerStatus::Answered {
            more: true,
            failed: vec![]
        }
    );
    assert_eq!(results.more().len(), 1);
}

#[test]
fn oldest_first_interleaves_the_other_way() {
    let mut results = Results::new(
        SearchOrder::Oldest,
        vec![email("a", "e1", "t1", 100), email("a", "e5", "t5", 500)],
    );
    results.server_page("a", page(vec![email("a", "e3", "t3", 300)], false));
    assert_eq!(
        rows(&results),
        vec![
            ("e1", Found::Cache),
            ("e3", Found::Server),
            ("e5", Found::Cache)
        ]
    );
}

#[test]
fn by_date_a_thread_stands_as_its_newer_email() {
    // The cache has an older email of the thread; the server its newest.
    let mut results = Results::new(SearchOrder::Newest, vec![email("a", "e1", "t1", 100)]);
    results.server_page("a", page(vec![email("a", "e9", "t1", 900)], false));
    let row = results.rows().next().expect("a row");
    assert_eq!(
        (row.email.email_id.as_str(), row.found),
        ("e9", Found::Both)
    );
    assert!(row.snippet.is_some());
}

#[test]
fn by_relevance_the_ranked_rows_stay_first() {
    let mut results = Results::new(
        SearchOrder::Relevance,
        vec![email("a", "e1", "t1", 100), email("a", "e2", "t2", 200)],
    );
    results.server_page(
        "a",
        page(
            vec![
                email("a", "e8", "t8", 800),
                email("a", "e7", "t1", 700),
                email("a", "e9", "t9", 900),
            ],
            false,
        ),
    );
    assert_eq!(
        rows(&results),
        vec![
            ("e1", Found::Both),
            ("e2", Found::Cache),
            ("e9", Found::Server),
            ("e8", Found::Server)
        ]
    );
    let first = results.rows().next().expect("a row");
    assert!(
        first.snippet.is_none(),
        "the server's snippet was for e7, not the cache's e1"
    );
}

#[test]
fn threads_are_per_account() {
    let mut results = Results::new(SearchOrder::Newest, vec![email("a", "e1", "t1", 100)]);
    results.server_page("b", page(vec![email("b", "e2", "t1", 200)], false));
    let accounts: Vec<(&str, &str)> = results
        .rows()
        .map(|r| (r.email.account_id.as_str(), r.email.email_id.as_str()))
        .collect();
    assert_eq!(accounts, vec![("b", "e2"), ("a", "e1")]);
}

#[test]
fn a_failed_server_keeps_the_cache_and_says_what_to_do() {
    let mut results = Results::new(SearchOrder::Newest, vec![email("a", "e1", "t1", 100)]);
    results.asking("a");
    results.asking("b");
    results.server_failed("a", Recovery::Reconnect);
    assert_eq!(results.server_status(), ServerStatus::Asking, "b still out");
    results.server_failed("b", Recovery::NeedsCredentials);
    assert_eq!(
        results.server_status(),
        ServerStatus::Answered {
            more: false,
            failed: vec![
                ("a".into(), Response::Reconnect),
                ("b".into(), Response::PromptCredentials)
            ],
        }
    );
    assert_eq!(rows(&results), vec![("e1", Found::Cache)]);
}

#[test]
fn a_row_is_found_by_its_thread_not_its_place() {
    let mut results = Results::new(SearchOrder::Newest, vec![]);
    results.asking("a");
    results.server_page(
        "a",
        page(
            vec![email("a", "e3", "t3", 300), email("a", "e2", "t2", 200)],
            false,
        ),
    );
    let row = results.row("a", "t2").expect("t2 is listed");
    assert_eq!(row.email.email_id, "e2");
    let snippet = row.snippet.as_ref().and_then(|s| s.subject.clone());
    assert_eq!(snippet, Some(vec![SnippetPart::Match("e2".into())]));
    assert!(results.row("b", "t2").is_none(), "another account's t2");
}

#[test]
fn a_moved_thread_leaves_the_rows_until_the_move_fails() {
    // #236: the rows after it keep their own snippets.
    let mut results = Results::new(SearchOrder::Newest, vec![]);
    results.asking("a");
    results.server_page(
        "a",
        page(
            vec![
                email("a", "e3", "t3", 300),
                email("a", "e2", "t2", 200),
                email("a", "e1", "t1", 100),
            ],
            true,
        ),
    );
    results.hide_thread("a", "t3");
    assert_eq!(
        rows(&results),
        vec![("e2", Found::Server), ("e1", Found::Server)]
    );
    assert!(results.row("a", "t3").is_none());
    let t2 = results.row("a", "t2").and_then(|r| r.snippet.as_ref());
    assert_eq!(
        t2.and_then(|s| s.subject.clone()),
        Some(vec![SnippetPart::Match("e2".into())])
    );

    // A later page with the thread in it doesn't bring it back.
    results.server_page("a", page(vec![email("a", "e4", "t3", 400)], false));
    assert!(results.row("a", "t3").is_none());

    results.unhide_thread("a", "t3");
    assert_eq!(
        rows(&results),
        vec![
            ("e4", Found::Server),
            ("e2", Found::Server),
            ("e1", Found::Server)
        ]
    );
}
