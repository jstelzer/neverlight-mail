use rusqlite::Connection;

use super::*;
use crate::engine::models::Folder;
use crate::engine::search::SearchOrder;
use crate::engine::store::folder_queries::do_save_folders;
use crate::engine::store::message_queries::{do_remove_message, do_save_messages};
use crate::engine::store::schema::migrated_in_memory;
use crate::engine::store::state_base::StateBase;
use crate::engine::store::test_support::sample_message;

fn setup_conn() -> Connection {
    migrated_in_memory()
}

fn sample_folder(mailbox_id: &str) -> Folder {
    Folder {
        parent_id: None,
        rights: Default::default(),
        name: "INBOX".into(),
        path: "INBOX".into(),
        unread_count: 0,
        total_count: 0,
        mailbox_id: mailbox_id.to_string(),
        role: Some("inbox".into()),
        sort_order: 0,
    }
}

// -- FTS tests --

#[test]
fn fts_finds_updated_subject() {
    let conn = setup_conn();
    do_save_folders(&conn, "a", &[sample_folder("mb1")]).expect("save folder");

    do_save_messages(
        &conn,
        "a",
        &[sample_message("e1", "mb1", "original subject")],
    )
    .expect("save");

    let hits_before =
        do_search(&conn, "a", "original", SearchOrder::Newest).expect("search before");
    assert_eq!(hits_before.len(), 1);

    // Update subject via upsert
    let mut updated = sample_message("e1", "mb1", "completely different");
    updated.timestamp = 200;
    do_save_messages(&conn, "a", &[updated]).expect("upsert");

    let hits_old = do_search(&conn, "a", "original", SearchOrder::Newest).expect("search old");
    assert!(
        hits_old.is_empty(),
        "old subject should not match after update"
    );

    let hits_new = do_search(&conn, "a", "completely", SearchOrder::Newest).expect("search new");
    assert_eq!(hits_new.len(), 1, "new subject should match after update");
}

#[test]
fn fts_removes_deleted_message() {
    let conn = setup_conn();
    do_save_folders(&conn, "a", &[sample_folder("mb1")]).expect("save folder");

    do_save_messages(
        &conn,
        "a",
        &[sample_message("e1", "mb1", "findable subject")],
    )
    .expect("save");

    let hits_before =
        do_search(&conn, "a", "findable", SearchOrder::Newest).expect("search before");
    assert_eq!(hits_before.len(), 1);

    do_remove_message(&conn, "a", "e1", &StateBase::current(&conn, "a", "Email")).expect("remove");

    let hits_after = do_search(&conn, "a", "findable", SearchOrder::Newest).expect("search after");
    assert!(hits_after.is_empty(), "FTS should not find deleted message");
}

#[test]
fn search_prefix_matching() {
    let conn = setup_conn();
    do_save_folders(&conn, "a", &[sample_folder("mb1")]).expect("save folder");

    do_save_messages(
        &conn,
        "a",
        &[sample_message("e1", "mb1", "Invoice from Acme Corp")],
    )
    .expect("save");

    // Short prefix (< 3 chars) should not get wildcard expansion
    let _hits_short = do_search(&conn, "a", "in", SearchOrder::Newest).expect("search short");
    // FTS5 behavior: "in" won't match "Invoice" without wildcard
    // This is expected — short tokens are kept as-is

    // 3+ char prefix should match via wildcard expansion
    let hits_prefix = do_search(&conn, "a", "inv", SearchOrder::Newest).expect("search prefix");
    assert_eq!(hits_prefix.len(), 1, "prefix 'inv' should match 'Invoice'");

    let hits_full = do_search(&conn, "a", "invoice", SearchOrder::Newest).expect("search full");
    assert_eq!(hits_full.len(), 1);
}

#[test]
fn search_results_are_isolated_per_account() {
    let conn = setup_conn();
    do_save_folders(&conn, "a", &[sample_folder("mb1")]).expect("save folder a");
    do_save_folders(&conn, "b", &[sample_folder("mb1")]).expect("save folder b");

    do_save_messages(
        &conn,
        "a",
        &[sample_message("e1", "mb1", "unique_needle_subject")],
    )
    .expect("save a");
    do_save_messages(
        &conn,
        "b",
        &[sample_message("e2", "mb1", "unique_needle_subject")],
    )
    .expect("save b");

    let hits_a = do_search(&conn, "a", "unique_needle", SearchOrder::Newest).expect("search a");
    assert_eq!(
        hits_a.len(),
        1,
        "search in account a should return only a's message"
    );
    assert_eq!(hits_a[0].email_id, "e1");

    let hits_b = do_search(&conn, "b", "unique_needle", SearchOrder::Newest).expect("search b");
    assert_eq!(
        hits_b.len(),
        1,
        "search in account b should return only b's message"
    );
    assert_eq!(hits_b[0].email_id, "e2");
}

// -- The search language (#222) --

fn folder(mailbox_id: &str, name: &str, role: Option<&str>) -> Folder {
    Folder {
        name: name.into(),
        path: name.into(),
        mailbox_id: mailbox_id.into(),
        role: role.map(str::to_string),
        ..sample_folder(mailbox_id)
    }
}

/// Two invoices: March's, from alice to bob, unread, with an attachment,
/// in the inbox; April's, from carol, cc dave, read and starred, archived.
fn two_invoices() -> Connection {
    let conn = setup_conn();
    let folders = [
        folder("mb-inbox", "Inbox", Some("inbox")),
        folder("mb-archive", "Archive", None),
    ];
    do_save_folders(&conn, "a", &folders).expect("save folders");

    let mut march = sample_message("e-march", "mb-inbox", "Invoice for March");
    march.from = "Alice <alice@example.com>".into();
    march.to = "bob@example.com".into();
    march.has_attachments = true;
    march.timestamp = 1_772_323_200; // 2026-03-01
    let mut april = sample_message("e-april", "mb-archive", "Invoice for April");
    april.from = "Carol <carol@example.com>".into();
    april.cc = "dave@example.com".into();
    april.is_read = true;
    april.is_starred = true;
    april.timestamp = 1_775_001_600; // 2026-04-01
    do_save_messages(&conn, "a", &[march, april]).expect("save");
    conn
}

fn found_in(conn: &Connection, query: &str, order: SearchOrder) -> Vec<String> {
    let hits = do_search(conn, "a", query, order).expect("search");
    hits.into_iter().map(|m| m.email_id).collect()
}

fn found(conn: &Connection, query: &str) -> Vec<String> {
    found_in(conn, query, SearchOrder::Newest)
}

#[test]
fn each_operator_narrows_the_search() {
    let conn = two_invoices();
    let cases = [
        ("invoice", vec!["e-april", "e-march"]),
        ("invoice from:alice", vec!["e-march"]),
        ("from:carol@example", vec!["e-april"]),
        ("subject:april", vec!["e-april"]),
        ("to:bob", vec!["e-march"]),
        ("cc:DAVE", vec!["e-april"]),
        ("has:attachment", vec!["e-march"]),
        ("is:unread", vec!["e-march"]),
        ("is:read is:starred", vec!["e-april"]),
        ("in:archive", vec!["e-april"]),
        ("in:INBOX invoice", vec!["e-march"]),
        ("before:2026-03-15", vec!["e-march"]),
        ("after:2026-03-15", vec!["e-april"]),
    ];
    for (query, expected) in cases {
        assert_eq!(found(&conn, query), expected, "{query:?}");
    }
}

#[test]
fn newest_and_oldest_order_by_date() {
    let conn = two_invoices();
    assert_eq!(found(&conn, "invoice"), vec!["e-april", "e-march"]);
    assert_eq!(
        found_in(&conn, "invoice", SearchOrder::Oldest),
        vec!["e-march", "e-april"]
    );
    assert_eq!(
        found_in(&conn, "after:2026-01-01", SearchOrder::Oldest),
        vec!["e-march", "e-april"]
    );
}

/// April is newer and has "march" in its body; March has it in the subject.
fn march_in_aprils_body() -> Connection {
    let conn = two_invoices();
    conn.execute(
        "UPDATE messages SET body_rendered = 'about the march invoice' \
         WHERE email_id = 'e-april'",
        [],
    )
    .expect("april's body");
    conn
}

#[test]
fn relevance_puts_a_subject_match_above_a_newer_body_match() {
    let conn = march_in_aprils_body();
    assert_eq!(
        found_in(&conn, "march", SearchOrder::Relevance),
        vec!["e-march", "e-april"]
    );
    assert_eq!(found(&conn, "march"), vec!["e-april", "e-march"]);
}

#[test]
fn relevance_without_text_is_newest_first() {
    let conn = two_invoices();
    assert_eq!(
        found_in(&conn, "after:2026-01-01", SearchOrder::Relevance),
        vec!["e-april", "e-march"]
    );
}

#[test]
fn to_and_cc_match_words_of_the_address() {
    let conn = two_invoices();
    assert_eq!(found(&conn, "to:bob@example.com"), vec!["e-march"]);
    assert_eq!(found(&conn, "to:bo"), Vec::<String>::new());
    assert_eq!(found(&conn, "cc:dav"), vec!["e-april"]);
}

#[test]
fn accents_typed_or_not_find_each_other() {
    let conn = two_invoices();
    conn.execute(
        "UPDATE messages SET subject = 'Résumé for March' WHERE email_id = 'e-march'",
        [],
    )
    .expect("accented subject");
    assert_eq!(found(&conn, "resume"), vec!["e-march"]);
    assert_eq!(found(&conn, "subject:résumé"), vec!["e-march"]);
}

#[test]
fn a_minus_excludes() {
    let conn = two_invoices();
    assert_eq!(found(&conn, "invoice -from:alice"), vec!["e-april"]);
    assert_eq!(found(&conn, "invoice -march"), vec!["e-april"]);
    assert_eq!(found(&conn, "-is:unread"), vec!["e-april"]);
    assert_eq!(found(&conn, "-in:inbox"), vec!["e-april"]);
}

#[test]
fn a_phrase_matches_its_words_in_order() {
    let conn = two_invoices();
    assert_eq!(found(&conn, "\"for march\""), vec!["e-march"]);
    assert!(found(&conn, "\"march for\"").is_empty());
}

#[test]
fn an_unknown_folder_fails_the_search() {
    let conn = two_invoices();
    let err =
        do_search(&conn, "a", "in:receipts", SearchOrder::Newest).expect_err("no such folder");
    assert!(matches!(err, CacheError::Search(_)), "{err:?}");
    assert_eq!(err.to_string(), "No folder named \"receipts\"");
}

// -- in:all --

/// Accounts a and b, each with an inbox and a message in it; b's inbox
/// has the id a uses for its archive, as JMAP ids are per account.
fn two_accounts() -> Connection {
    let conn = setup_conn();
    do_save_folders(
        &conn,
        "a",
        &[
            folder("mb-1", "Inbox", Some("inbox")),
            folder("mb-2", "Archive", None),
        ],
    )
    .expect("a's folders");
    do_save_folders(&conn, "b", &[folder("mb-2", "Inbox", Some("inbox"))]).expect("b's folders");
    let mut a_inbox = sample_message("a-1", "mb-1", "budget in a's inbox");
    a_inbox.timestamp = 300;
    let mut a_archive = sample_message("a-2", "mb-2", "budget in a's archive");
    a_archive.timestamp = 200;
    let mut b_inbox = sample_message("b-1", "mb-2", "budget in b's inbox");
    b_inbox.timestamp = 100;
    do_save_messages(&conn, "a", &[a_inbox, a_archive]).expect("a's mail");
    do_save_messages(&conn, "b", &[b_inbox]).expect("b's mail");
    conn
}

#[test]
fn in_all_searches_every_account() {
    let conn = two_accounts();
    assert_eq!(found(&conn, "budget"), vec!["a-1", "a-2"]);
    assert_eq!(found(&conn, "in:all budget"), vec!["a-1", "a-2", "b-1"]);
}

#[test]
fn in_all_with_a_folder_takes_each_accounts_own() {
    let conn = two_accounts();
    // b's inbox is mb-2, which in a is the archive: a's archive stays out.
    assert_eq!(found(&conn, "in:all in:inbox budget"), vec!["a-1", "b-1"]);
    assert_eq!(found(&conn, "in:all in:archive"), vec!["a-2"]);
}

#[test]
fn in_all_fails_only_if_no_account_has_the_folder() {
    let conn = two_accounts();
    let err = do_search(&conn, "a", "in:all in:receipts", SearchOrder::Newest)
        .expect_err("no account has it");
    assert_eq!(err.to_string(), "No folder named \"receipts\"");
}

#[test]
fn excluding_a_folder_no_account_has_excludes_nothing() {
    // #239: none of their mail is in it.
    let conn = two_accounts();
    assert_eq!(found(&conn, "-in:receipts budget"), vec!["a-1", "a-2"]);
    assert_eq!(
        found(&conn, "in:all -in:receipts budget"),
        vec!["a-1", "a-2", "b-1"]
    );
}

#[test]
fn in_all_excluding_a_folder_keeps_accounts_without_it() {
    let conn = two_accounts();
    // Only a has an archive; b's mail stays in, mb-2 there being its inbox.
    assert_eq!(
        found(&conn, "in:all -in:archive budget"),
        vec!["a-1", "b-1"]
    );
}
