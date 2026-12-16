use jiff::tz::TimeZone;
use serde_json::json;

use super::*;

fn filter(input: &str, folders: &[Folder]) -> Result<Value, SearchError> {
    let query = SearchQuery::parse_in(input, &TimeZone::UTC);
    query.jmap_filter(folders).map(|f| f.json().clone())
}

fn folder(mailbox_id: &str, name: &str, role: Option<&str>) -> Folder {
    Folder {
        name: name.into(),
        path: name.into(),
        unread_count: 0,
        total_count: 0,
        mailbox_id: mailbox_id.into(),
        role: role.map(str::to_string),
        sort_order: 0,
        parent_id: None,
        rights: Default::default(),
    }
}

#[test]
fn one_word_is_a_bare_text_condition() {
    assert_eq!(filter("invoice", &[]), Ok(json!({ "text": "invoice" })));
}

#[test]
fn a_phrase_is_sent_in_quotes() {
    assert_eq!(
        filter("\"q3 plan\"", &[]),
        Ok(json!({ "text": "\"q3 plan\"" }))
    );
}

#[test]
fn terms_are_anded() {
    assert_eq!(
        filter("from:alice subject:\"q3 plan\" budget", &[]),
        Ok(json!({
            "operator": "AND",
            "conditions": [
                { "from": "alice" },
                { "subject": "q3 plan" },
                { "text": "budget" },
            ],
        }))
    );
}

#[test]
fn keywords_and_attachments_say_not_themselves() {
    assert_eq!(
        filter("is:unread is:starred -has:attachment", &[]),
        Ok(json!({
            "operator": "AND",
            "conditions": [
                { "notKeyword": "$seen" },
                { "hasKeyword": "$flagged" },
                { "hasAttachment": false },
            ],
        }))
    );
}

#[test]
fn an_excluded_term_is_a_not() {
    assert_eq!(
        filter("-to:bob", &[]),
        Ok(json!({ "operator": "NOT", "conditions": [{ "to": "bob" }] }))
    );
}

#[test]
fn dates_are_utc_instants() {
    assert_eq!(
        filter("after:2026-03-01 before:2026-04-01", &[]),
        Ok(json!({
            "operator": "AND",
            "conditions": [
                { "after": "2026-03-01T00:00:00Z" },
                { "before": "2026-04-01T00:00:00Z" },
            ],
        }))
    );
}

#[test]
fn a_folder_resolves_to_its_mailbox() {
    let folders = [folder("mb-inbox", "Inbox", Some("inbox"))];
    assert_eq!(
        filter("in:inbox", &folders),
        Ok(json!({ "inMailbox": "mb-inbox" }))
    );
}

#[test]
fn a_name_shared_by_folders_is_any_of_them() {
    let folders = [folder("mb-a", "2025", None), folder("mb-b", "2025", None)];
    assert_eq!(
        filter("in:2025", &folders),
        Ok(json!({
            "operator": "OR",
            "conditions": [{ "inMailbox": "mb-a" }, { "inMailbox": "mb-b" }],
        }))
    );
}

#[test]
fn an_unknown_folder_is_an_error() {
    assert_eq!(
        filter("in:receipts invoice", &[]),
        Err(SearchError::UnknownFolder("receipts".into()))
    );
}

#[test]
fn an_empty_query_filters_nothing() {
    assert_eq!(filter("", &[]), Ok(json!({})));
}

#[test]
fn every_account_skips_one_without_the_folder() {
    let query = SearchQuery::parse_in("in:all in:receipts", &TimeZone::UTC);
    let has = [folder("mb-r", "Receipts", None)];
    assert_eq!(
        query.account_search(&has),
        Ok(AccountSearch::Ask(SearchFilter(
            json!({ "inMailbox": "mb-r" })
        )))
    );
    assert_eq!(query.account_search(&[]), Ok(AccountSearch::Skip));
}

#[test]
fn one_account_without_the_folder_is_an_error() {
    let query = SearchQuery::parse_in("in:receipts", &TimeZone::UTC);
    assert_eq!(
        query.account_search(&[]),
        Err(SearchError::UnknownFolder("receipts".into()))
    );
}

#[test]
fn excluding_a_folder_the_account_lacks_is_dropped() {
    // None of the account's mail is in a folder it doesn't have (#239).
    let query = SearchQuery::parse_in("in:all -in:receipts invoice", &TimeZone::UTC);
    assert_eq!(
        query.account_search(&[]),
        Ok(AccountSearch::Ask(SearchFilter(
            json!({ "text": "invoice" })
        )))
    );
    let query = SearchQuery::parse_in("-in:receipts invoice", &TimeZone::UTC);
    assert_eq!(
        query.account_search(&[]),
        Ok(AccountSearch::Ask(SearchFilter(
            json!({ "text": "invoice" })
        )))
    );
    assert_eq!(filter("-in:receipts", &[]), Ok(json!({})));
}

#[test]
fn excluding_a_folder_the_account_has_is_a_not() {
    let has = [folder("mb-r", "Receipts", None)];
    assert_eq!(
        filter("-in:receipts invoice", &has),
        Ok(json!({
            "operator": "AND",
            "conditions": [
                { "operator": "NOT", "conditions": [{ "inMailbox": "mb-r" }] },
                { "text": "invoice" },
            ],
        }))
    );
}
