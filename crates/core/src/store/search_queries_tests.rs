use rusqlite::Connection;

use super::*;
use crate::engine::models::Folder;
use crate::engine::store::folder_queries::do_save_folders;
use crate::engine::store::message_queries::{do_remove_message, do_save_messages};
use crate::engine::store::schema::migrated_in_memory;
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

    let hits_before = do_search(&conn, "a", "original").expect("search before");
    assert_eq!(hits_before.len(), 1);

    // Update subject via upsert
    let mut updated = sample_message("e1", "mb1", "completely different");
    updated.timestamp = 200;
    do_save_messages(&conn, "a", &[updated]).expect("upsert");

    let hits_old = do_search(&conn, "a", "original").expect("search old");
    assert!(
        hits_old.is_empty(),
        "old subject should not match after update"
    );

    let hits_new = do_search(&conn, "a", "completely").expect("search new");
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

    let hits_before = do_search(&conn, "a", "findable").expect("search before");
    assert_eq!(hits_before.len(), 1);

    do_remove_message(&conn, "a", "e1").expect("remove");

    let hits_after = do_search(&conn, "a", "findable").expect("search after");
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
    let _hits_short = do_search(&conn, "a", "in").expect("search short");
    // FTS5 behavior: "in" won't match "Invoice" without wildcard
    // This is expected — short tokens are kept as-is

    // 3+ char prefix should match via wildcard expansion
    let hits_prefix = do_search(&conn, "a", "inv").expect("search prefix");
    assert_eq!(hits_prefix.len(), 1, "prefix 'inv' should match 'Invoice'");

    let hits_full = do_search(&conn, "a", "invoice").expect("search full");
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

    let hits_a = do_search(&conn, "a", "unique_needle").expect("search a");
    assert_eq!(
        hits_a.len(),
        1,
        "search in account a should return only a's message"
    );
    assert_eq!(hits_a[0].email_id, "e1");

    let hits_b = do_search(&conn, "b", "unique_needle").expect("search b");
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

fn found(conn: &Connection, query: &str) -> Vec<String> {
    let hits = do_search(conn, "a", query).expect("search");
    hits.into_iter().map(|m| m.email_id).collect()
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
        let mut hits = found(&conn, query);
        hits.sort();
        assert_eq!(hits, expected, "{query:?}");
    }
}

#[test]
fn without_text_the_newest_comes_first() {
    let conn = two_invoices();
    assert_eq!(found(&conn, "after:2026-01-01"), vec!["e-april", "e-march"]);
}

#[test]
fn a_subject_match_outranks_a_newer_body_match() {
    let conn = two_invoices();
    conn.execute(
        "UPDATE messages SET body_rendered = 'about the march invoice' \
         WHERE email_id = 'e-april'",
        [],
    )
    .expect("april's body");
    // April is newer and has "march" in its body; March has it in the subject.
    assert_eq!(found(&conn, "march"), vec!["e-march", "e-april"]);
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
    let err = do_search(&conn, "a", "in:receipts").expect_err("no such folder");
    assert!(matches!(err, CacheError::Search(_)), "{err:?}");
    assert_eq!(err.to_string(), "No folder named \"receipts\"");
}
