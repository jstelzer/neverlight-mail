use jiff::tz::TimeZone;
use serde_json::json;

use super::*;
use crate::engine::error::Recovery;
use crate::engine::search::SearchQuery;
use crate::fake_jmap::{FakeJmap, Fault};

// -- Snippets --

fn text(s: &str) -> SnippetPart {
    SnippetPart::Text(s.into())
}

fn matched(s: &str) -> SnippetPart {
    SnippetPart::Match(s.into())
}

#[test]
fn marks_become_matches() {
    assert_eq!(
        snippet_parts("The <mark>spare</mark> key is under the <mark>blue</mark> pot."),
        vec![
            text("The "),
            matched("spare"),
            text(" key is under the "),
            matched("blue"),
            text(" pot.")
        ]
    );
}

#[test]
fn entities_are_decoded_and_never_markup() {
    assert_eq!(
        snippet_parts("&lt;script&gt; &amp; <mark>caf&#233;</mark> &#x2014; &quot;x&quot; &nbsp;"),
        vec![
            text("<script> & "),
            matched("café"),
            text(" — \"x\" &nbsp;")
        ]
    );
}

#[test]
fn other_tags_are_dropped_and_a_stray_bracket_is_text() {
    assert_eq!(
        snippet_parts("<b>bold</b> <MARK>hit</MARK> 3 < 4"),
        vec![text("bold "), matched("hit"), text(" 3 < 4")]
    );
}

#[test]
fn a_snippet_without_marks_is_one_text_part() {
    assert_eq!(snippet_parts("plain"), vec![text("plain")]);
    assert_eq!(snippet_parts(""), Vec::<SnippetPart>::new());
}

// -- Against the fake server --

fn filter(query: &str) -> SearchFilter {
    SearchQuery::parse_in(query, &TimeZone::UTC)
        .jmap_filter(&[])
        .expect("filter")
}

fn email(id: &str, received_at: &str) -> Value {
    json!({
        "id": id, "threadId": format!("t-{id}"), "mailboxIds": { "inbox": true },
        "keywords": {}, "subject": format!("subject {id}"),
        "from": [{ "email": "bob@example.com" }], "receivedAt": received_at,
    })
}

/// A server whose search finds `emails` (id, receivedAt), newest first as
/// given, honouring `limit`, the sort, and a page's `before` / `after`;
/// snippets mark "key" in each subject.
async fn server(emails: &'static [(&'static str, &'static str)]) -> FakeJmap {
    let fake = FakeJmap::start().await;
    fake.on("Email/query", move |args| {
        let limit = args["limit"].as_u64().expect("limit") as usize;
        let bound = &args["filter"]["conditions"][1];
        // RFC 3339 in UTC compares as text.
        let in_page = |at: &str| match (bound["before"].as_str(), bound["after"].as_str()) {
            (Some(before), _) => at < before,
            (_, Some(after)) => at >= after,
            _ => true,
        };
        let mut found: Vec<&str> = emails
            .iter()
            .filter(|(_, at)| in_page(at))
            .map(|(id, _)| *id)
            .collect();
        if args["sort"][0]["isAscending"] == true {
            found.reverse();
        }
        let ids: Vec<&str> = found.into_iter().take(limit).collect();
        json!({ "ids": ids, "queryState": "q1", "total": emails.len(), "position": 0 })
    });
    fake.on("Email/get", move |_| {
        let list: Vec<Value> = emails.iter().map(|(id, at)| email(id, at)).collect();
        json!({ "list": list, "state": "s1", "notFound": [] })
    });
    fake.on("SearchSnippet/get", move |_| {
        let list: Vec<Value> = emails
            .iter()
            .map(|(id, _)| json!({ "emailId": id, "subject": "the <mark>key</mark>", "preview": null }))
            .collect();
        json!({ "list": list, "notFound": [] })
    });
    fake
}

const THREE: &[(&str, &str)] = &[
    ("e3", "2026-12-03T18:30:00Z"),
    ("e2", "2026-12-02T09:00:00Z"),
    ("e1", "2026-12-01T14:00:00Z"),
];

fn ids(page: &SearchPage) -> Vec<&str> {
    page.hits
        .iter()
        .map(|h| h.email.email_id.as_str())
        .collect()
}

#[tokio::test]
async fn one_request_asks_for_threads_and_snippets() {
    let fake = server(THREE).await;
    let page = search(
        &fake.client(),
        &filter("from:bob key"),
        &SearchFrom::Start(SearchOrder::Newest),
        10,
    )
    .await
    .expect("search");

    assert_eq!(ids(&page), vec!["e3", "e2", "e1"]);
    assert_eq!(page.total, Some(3));
    assert!(page.next.is_none(), "fewer than asked: the last page");
    assert_eq!(
        page.hits[0].snippet,
        Some(Snippet {
            subject: Some(vec![text("the "), matched("key")]),
            preview: None,
        })
    );
    assert_eq!(
        fake.methods(),
        vec!["Email/query", "Email/get", "SearchSnippet/get"]
    );
    let query = &fake.args("Email/query")[0];
    assert_eq!(query["collapseThreads"], true);
    assert_eq!(query["sort"][0]["property"], "receivedAt");
    assert_eq!(query["sort"][0]["isAscending"], false);
    assert_eq!(query["filter"], *filter("from:bob key").json());
    assert_eq!(fake.args("SearchSnippet/get")[0]["filter"], query["filter"]);
}

#[tokio::test]
async fn oldest_first_sorts_ascending_and_relevance_is_newest_first() {
    let fake = server(THREE).await;
    let client = fake.client();
    for order in [SearchOrder::Oldest, SearchOrder::Relevance] {
        search(&client, &filter("key"), &SearchFrom::Start(order), 10)
            .await
            .expect("search");
    }
    let sorts: Vec<Value> = fake
        .args("Email/query")
        .iter()
        .map(|a| a["sort"][0]["isAscending"].clone())
        .collect();
    assert_eq!(sorts, vec![json!(true), json!(false)]);
}

#[tokio::test]
async fn a_server_refusing_snippets_still_searches() {
    let fake = server(THREE).await;
    fake.fail("SearchSnippet/get", Fault::Method("unknownMethod"));
    let page = search(
        &fake.client(),
        &filter("key"),
        &SearchFrom::Start(SearchOrder::Newest),
        10,
    )
    .await
    .expect("search without snippets");

    assert_eq!(ids(&page), vec!["e3", "e2", "e1"]);
    assert!(page.hits.iter().all(|h| h.snippet.is_none()));
    assert_eq!(
        fake.methods(),
        vec![
            "Email/query",
            "Email/get",
            "SearchSnippet/get",
            "Email/query",
            "Email/get"
        ]
    );
}

#[tokio::test]
async fn a_filter_the_server_cant_do_is_reported_not_retried() {
    let fake = server(THREE).await;
    fake.fail("Email/query", Fault::Method("unsupportedFilter"));
    let err = search(
        &fake.client(),
        &filter("key"),
        &SearchFrom::Start(SearchOrder::Newest),
        10,
    )
    .await
    .expect_err("unsupported filter");
    assert_eq!(err.recovery(), Recovery::Permanent, "{err}");
    assert_eq!(fake.methods().len(), 3, "asked once: {:?}", fake.methods());
}

#[tokio::test]
async fn a_busy_server_is_retried_later() {
    let fake = server(THREE).await;
    fake.fail("Email/query", Fault::Method("serverUnavailable"));
    let err = search(
        &fake.client(),
        &filter("key"),
        &SearchFrom::Start(SearchOrder::Newest),
        10,
    )
    .await
    .expect_err("busy");
    assert_eq!(err.recovery(), Recovery::RetryLater, "{err}");
}

/// Two threads at the page's last second: the next page asks from that
/// second again, a second later as `before`, and drops the one it gave.
const SAME_SECOND: &[(&str, &str)] = &[
    ("e4", "2026-12-04T10:00:00Z"),
    ("e3", "2026-12-03T18:30:00Z"),
    ("e2", "2026-12-03T18:30:00Z"),
    ("e1", "2026-12-01T14:00:00Z"),
];

#[tokio::test]
async fn the_next_page_starts_at_the_last_second_without_repeating() {
    let fake = server(SAME_SECOND).await;
    let client = fake.client();
    let first = search(
        &client,
        &filter("key"),
        &SearchFrom::Start(SearchOrder::Newest),
        2,
    )
    .await
    .expect("first page");
    assert_eq!(ids(&first), vec!["e4", "e3"]);
    let next = first.next.expect("a full page has a next");

    let second = search(&client, &filter("key"), &next, 2)
        .await
        .expect("second page");
    assert_eq!(ids(&second), vec!["e2", "e1"]);

    let query = &fake.args("Email/query")[1];
    assert_eq!(query["limit"], 3, "the page plus the one already seen");
    assert_eq!(
        query["filter"],
        json!({
            "operator": "AND",
            "conditions": [filter("key").json(), { "before": "2026-12-03T18:30:01Z" }],
        })
    );
}

#[tokio::test]
async fn oldest_first_pages_with_after() {
    let fake = server(THREE).await;
    let client = fake.client();
    let first = search(
        &client,
        &filter("key"),
        &SearchFrom::Start(SearchOrder::Oldest),
        1,
    )
    .await
    .expect("first page");
    assert_eq!(ids(&first), vec!["e1"]);
    let next = first.next.expect("next");
    let second = search(&client, &filter("key"), &next, 1)
        .await
        .expect("second page");
    assert_eq!(ids(&second), vec!["e2"]);
    let query = &fake.args("Email/query")[1];
    assert_eq!(query["sort"][0]["isAscending"], true);
    assert_eq!(
        query["filter"]["conditions"][1],
        json!({ "after": "2026-12-01T14:00:00Z" })
    );
}
