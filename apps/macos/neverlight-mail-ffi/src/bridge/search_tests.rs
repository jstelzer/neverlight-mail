use super::*;
use crate::bridge::ffi_fixture_search;

#[test]
fn the_rows_are_cores_merge() {
    let search = ffi_fixture_search();
    let rows = search.rows();
    assert_eq!(rows.row_count(), 3);
    let emails = rows.emails();
    let ids: Vec<String> = (0..emails.message_count())
        .filter_map(|i| emails.message_at(i))
        .map(|m| m.email_id)
        .collect();
    assert_eq!(
        ids,
        vec!["e3", "e2", "e1"],
        "newest first, the server's interleaved"
    );
    let first = rows.row_at(0).expect("a row");
    assert!(matches!(first.found, FfiFound::Server));
    assert_eq!((first.subject_parts, first.preview_parts), (2, 1));
    let cached = rows.row_at(1).expect("a row");
    assert!(matches!(cached.found, FfiFound::Cache));
    assert_eq!(cached.subject_parts, 0);
    assert!(rows.row_at(3).is_none());
}

#[test]
fn snippet_parts_say_what_matched() {
    let rows = ffi_fixture_search().rows();
    let text = rows.subject_part_at(0, 0).expect("a part");
    assert_eq!(text.text, "the ");
    assert!(matches!(text.kind, FfiSnippetKind::Text));
    let matched = rows.preview_part_at(0, 0).expect("a part");
    assert!(matches!(matched.kind, FfiSnippetKind::Match));
    assert!(rows.subject_part_at(0, 2).is_none());
    assert!(
        rows.subject_part_at(1, 0).is_none(),
        "a cached row has none"
    );
}

#[test]
fn the_servers_state_failures_and_more() {
    let search = ffi_fixture_search();
    assert!(matches!(search.server_state(), FfiServerState::Answered));
    assert_eq!(search.failure_count(), 1);
    assert_eq!(search.failure_account_at(0), "other");
    assert!(matches!(
        search.failure_response_at(0),
        FfiResponse::PromptCredentials
    ));
    assert!(matches!(search.failure_response_at(1), FfiResponse::Report));
    assert_eq!(search.failure_account_at(1), "");
    assert_eq!(search.more_accounts(), vec!["acct"]);
    assert_eq!(search.suggestion(), "keys");
}

#[test]
fn in_all_asks_every_account_and_a_handle_shares_the_rows() {
    let search = ffi_fixture_search();
    let accounts = vec!["acct".to_string(), "other".to_string()];
    assert_eq!(search.accounts_to_ask(accounts.clone()), accounts);
    let handle = search.handle();
    handle.lock().results = Results::new(SearchOrder::Newest, Vec::new());
    assert_eq!(search.rows().row_count(), 0, "one search, two handles");
}
