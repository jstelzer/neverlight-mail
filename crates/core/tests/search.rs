//! Integration tests: the server's search (#222), and its results merged
//! with the cache's. They search the seed (see `search_by_text`).

use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::email::{SearchFrom, SearchPage, SnippetPart};
use neverlight_mail_core::search::{Found, Results, SearchOrder, SearchQuery, ServerStatus};
use neverlight_mail_core::{email, mailbox, sync, threads};
use neverlight_mail_test_support::{connect_client, test_cache};

/// The search, first page, newest first, in the account's folders.
async fn search(client: &JmapClient, query: &str, order: SearchOrder, limit: u32) -> SearchPage {
    let folders = mailbox::fetch_all(client).await.expect("fetch_all");
    let filter = SearchQuery::parse(query)
        .jmap_filter(&folders)
        .expect("filter");
    email::search(client, &filter, &SearchFrom::Start(order), limit)
        .await
        .unwrap_or_else(|e| panic!("search {query:?}: {e}"))
}

fn subjects(page: &SearchPage) -> Vec<&str> {
    page.hits.iter().map(|h| h.email.subject.as_str()).collect()
}

/// Full-text search finds the seed's release-notes message by a word in it.
/// The seed, not a message made here: Fastmail's index has taken minutes to
/// find a new message, and every server's seed is indexed before the suites
/// run (the local ones are seeded per run, Fastmail's once: `just
/// fastmail-seed`).
#[tokio::test]
async fn search_by_text() {
    let (_session, client) = connect_client().await;
    let page = search(&client, "neverlight-mail-core", SearchOrder::Newest, 10).await;

    assert!(
        subjects(&page).contains(&"neverlight-mail-core release notes"),
        "the seed's release notes weren't found (is the inbox seeded?): {:?}",
        subjects(&page)
    );
    if let Some(total) = page.total {
        assert!(
            total as usize >= page.hits.len(),
            "total {total} should cover the {} hits returned",
            page.hits.len()
        );
    }
}

#[tokio::test]
async fn search_with_mailbox_filter() {
    let (_session, client) = connect_client().await;
    let page = search(&client, "in:inbox cabin", SearchOrder::Newest, 5).await;
    assert_eq!(subjects(&page), vec!["Keys for the cabin"]);
}

/// The seed's lunch thread has three emails; the search gives it once, as
/// its newest (#222 step 3: `collapseThreads`).
#[tokio::test]
async fn a_thread_is_one_hit() {
    let (_session, client) = connect_client().await;
    let page = search(&client, "subject:lunch", SearchOrder::Newest, 10).await;
    assert_eq!(
        page.hits.len(),
        1,
        "one hit for the lunch thread: {:?}",
        subjects(&page)
    );
    assert_eq!(page.hits[0].email.subject, "Re: Lunch on Friday?");
}

/// Operators narrow the server's search as they do the cache's.
#[tokio::test]
async fn operators_narrow_the_search() {
    let (_session, client) = connect_client().await;
    let cases = [
        ("from:bob cabin", vec!["Keys for the cabin"]),
        ("from:alice cabin", vec![]),
        ("subject:cabin is:starred", vec!["Keys for the cabin"]),
        ("pot -from:bob", vec![]),
    ];
    for (query, expected) in cases {
        let page = search(&client, query, SearchOrder::Newest, 10).await;
        assert_eq!(subjects(&page), expected, "{query:?}");
    }
}

/// `-is:starred` is a `notKeyword` condition: the starred cabin message
/// drops out.
#[tokio::test]
async fn an_excluded_keyword_narrows_the_search() {
    let (_session, client) = connect_client().await;
    let page = search(
        &client,
        "subject:cabin -is:starred",
        SearchOrder::Newest,
        10,
    )
    .await;
    assert_eq!(subjects(&page), Vec::<&str>::new());
}

/// The snippet marks what matched (RFC 8621 §5), as text, never markup.
#[tokio::test]
async fn a_hit_says_what_matched() {
    let (_session, client) = connect_client().await;
    let page = search(&client, "cabin", SearchOrder::Newest, 10).await;
    let hit = page
        .hits
        .iter()
        .find(|h| h.email.subject == "Keys for the cabin")
        .expect("the cabin message");
    let snippet = hit.snippet.as_ref().expect("a snippet for the hit");
    let subject = snippet.subject.as_ref().expect("the subject matched");
    let matches: Vec<String> = subject
        .iter()
        .filter_map(|part| match part {
            SnippetPart::Match(text) => Some(text.to_lowercase()),
            SnippetPart::Text(_) => None,
        })
        .collect();
    assert_eq!(matches, vec!["cabin"], "{subject:?}");
}

/// Pages follow on without gaps or repeats, either way round: the seed's
/// three threads from Bob, one page each.
#[tokio::test]
async fn pages_follow_on_in_either_order() {
    let (_session, client) = connect_client().await;
    let folders = mailbox::fetch_all(&client).await.expect("fetch_all");
    let filter = SearchQuery::parse("from:bob after:2026-11-30 before:2026-12-05")
        .jmap_filter(&folders)
        .expect("filter");
    // A thread stands in by its first email in the order: Bob's reply
    // newest first, his first message oldest first.
    let cases = [
        (
            SearchOrder::Newest,
            [
                "Keys for the cabin",
                "neverlight-mail-core release notes",
                "Re: Lunch on Friday?",
            ],
        ),
        (
            SearchOrder::Oldest,
            [
                "Lunch on Friday?",
                "neverlight-mail-core release notes",
                "Keys for the cabin",
            ],
        ),
    ];
    for (order, expected) in cases {
        let mut from = SearchFrom::Start(order);
        let mut seen = Vec::new();
        for _ in 0..5 {
            let page = email::search(&client, &filter, &from, 1)
                .await
                .expect("a page");
            seen.extend(page.hits.iter().map(|h| h.email.subject.clone()));
            let Some(next) = page.next else { break };
            from = next;
        }
        assert_eq!(seen, expected, "{order:?}");
    }
}

/// The cache's hits and the server's merge into one row per thread
/// (#222 step 4): the cabin message, cached from the inbox and found by
/// both, is one row, with the server's snippet.
#[tokio::test]
async fn cache_and_server_hits_merge() {
    let (_session, client) = connect_client().await;
    let cache = test_cache();
    let account = client.account_id.clone();
    let folders = sync::sync_mailboxes(&client, &cache, &account)
        .await
        .expect("mailboxes");
    let inbox = mailbox::find_by_role(&folders, "inbox").expect("no inbox");
    threads::threads_page(&client, &cache, &account, &inbox, None, 100)
        .await
        .expect("the inbox, cached");

    let cached = cache
        .search(account.clone(), "cabin".into(), SearchOrder::Newest)
        .await
        .expect("cache search");
    let mut results = Results::new(SearchOrder::Newest, cached);
    assert_eq!(results.server_status(), ServerStatus::NotAsked);

    results.asking(&account);
    let page = search(&client, "cabin", SearchOrder::Newest, 10).await;
    results.server_page(&account, page);

    let cabin: Vec<_> = results
        .rows()
        .filter(|r| r.email.subject == "Keys for the cabin")
        .collect();
    assert_eq!(cabin.len(), 1, "one row for the cabin thread");
    assert_eq!(cabin[0].found, Found::Both);
    assert_eq!(cabin[0].email.account_id, account);
    assert!(cabin[0].snippet.is_some(), "the server's snippet");
    assert!(matches!(
        results.server_status(),
        ServerStatus::Answered { failed, .. } if failed.is_empty()
    ));
}

/// "Did you mean" (#222 step 5): a misspelled word in a search of the
/// cached inbox gets the indexed word it was meant to be.
#[tokio::test]
async fn a_misspelled_word_gets_a_suggestion() {
    let (_session, client) = connect_client().await;
    let cache = test_cache();
    let account = client.account_id.clone();
    let folders = sync::sync_mailboxes(&client, &cache, &account)
        .await
        .expect("mailboxes");
    let inbox = mailbox::find_by_role(&folders, "inbox").expect("no inbox");
    threads::threads_page(&client, &cache, &account, &inbox, None, 100)
        .await
        .expect("the inbox, cached");

    let found = cache
        .search(account.clone(), "keys cabni".into(), SearchOrder::Newest)
        .await
        .expect("cache search");
    assert!(found.is_empty(), "the misspelling finds nothing");
    let suggestion = cache
        .suggest(account.clone(), "keys cabni".into())
        .await
        .expect("suggest")
        .expect("a suggestion");
    assert_eq!(suggestion.query, "keys cabin");
    let found = cache
        .search(account, suggestion.query, SearchOrder::Newest)
        .await
        .expect("cache search");
    assert!(found.iter().any(|m| m.subject == "Keys for the cabin"));
}
