use rusqlite::{Connection, Transaction};

use super::{BASELINE, STEPS, Step, migrate, migrated_in_memory, run};
use crate::store::error::CacheError;

/// The index of the htmd re-render step (#27).
fn htmd_step() -> usize {
    STEPS
        .iter()
        .position(|(name, _)| *name == "re-render bodies: htmd")
        .expect("the htmd step")
}

fn user_version(conn: &Connection) -> usize {
    conn.pragma_query_value(None, "user_version", |row| row.get(0))
        .expect("user_version")
}

fn has_column(conn: &Connection, table: &str, column: &str) -> bool {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2)",
        [table, column],
        |row| row.get(0),
    )
    .expect("table_info")
}

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |row| row.get(0)).expect(sql)
}

/// A cache as the unversioned code left it: every one-shot migration done,
/// with its marker table, and `body_cache_marker` for the render version.
fn unversioned_cache(body_cache_marker: &str) -> Connection {
    let conn = Connection::open_in_memory().expect("open in-memory db");
    conn.execute_batch(BASELINE).expect("baseline");
    conn.execute_batch(&format!(
        "CREATE TABLE message_mailboxes (
             account_id TEXT NOT NULL, email_id TEXT NOT NULL, mailbox_id TEXT NOT NULL,
             PRIMARY KEY (account_id, email_id, mailbox_id));
         ALTER TABLE messages ADD COLUMN pending_op_at INTEGER;
         ALTER TABLE folders ADD COLUMN parent_id TEXT;
         CREATE TABLE _fts_rebuild_v1 (migrated INTEGER);
         CREATE TABLE _email_state_v2 (migrated INTEGER);
         CREATE TABLE _pending_op_at_v1 (migrated INTEGER);
         CREATE TABLE _folder_parent_id_v1 (migrated INTEGER);
         CREATE TABLE {body_cache_marker} (migrated INTEGER);
         INSERT INTO folders (account_id, path, name, mailbox_id) VALUES ('a', 'INBOX', 'INBOX', 'mb1');
         INSERT INTO messages (account_id, email_id, mailbox_id, subject, body_rendered, body_markdown, thread_depth)
             VALUES ('a', 'e1', 'mb1', 'kept', 'body', 'body', 2);
         INSERT INTO message_mailboxes VALUES ('a', 'e1', 'mb2');
         INSERT INTO sync_state VALUES ('a', 'Email:mb1', 's1'), ('a', 'Mailbox', 's3');"
    ))
    .expect("unversioned fixture");
    conn
}

#[test]
fn a_fresh_cache_gets_every_step() {
    let mut conn = migrated_in_memory();
    assert_eq!(user_version(&conn), STEPS.len());
    assert!(!has_column(&conn, "messages", "thread_depth"));
    assert!(has_column(&conn, "messages", "pending_op_at"));
    assert!(has_column(&conn, "folders", "parent_id"));
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM sqlite_master WHERE name = 'message_mailboxes'"
        ),
        1
    );

    migrate(&mut conn).expect("a second run does nothing");
    assert_eq!(user_version(&conn), STEPS.len());
}

#[test]
fn an_unversioned_cache_keeps_its_data_and_loses_its_markers() {
    let mut conn = unversioned_cache("_body_cache_v5");
    // Up to the htmd re-render, which drops every body (tested on its own).
    let before_htmd = htmd_step();
    run(&mut conn, "main", &STEPS[..before_htmd]).expect("migrate");

    assert_eq!(user_version(&conn), before_htmd);
    assert!(!has_column(&conn, "messages", "thread_depth"));
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM messages WHERE body_markdown = 'body'"
        ),
        1,
        "bodies rendered at the current version are kept"
    );
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM message_mailboxes WHERE mailbox_id = 'mb1'"
        ),
        0,
        "memberships aren't backfilled again from messages.mailbox_id"
    );
    assert_eq!(
        count(&conn, "SELECT COUNT(*) FROM sync_state"),
        1,
        "per-mailbox Email state is dropped; Mailbox state stays"
    );
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM sqlite_master WHERE name LIKE '\\_%' ESCAPE '\\'"
        ),
        0,
        "marker tables are gone"
    );
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM message_fts WHERE message_fts MATCH 'kept'"
        ),
        1
    );
}

#[test]
fn bodies_from_an_older_render_are_dropped() {
    let mut conn = unversioned_cache("_body_cache_v4");
    migrate(&mut conn).expect("migrate");
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM messages WHERE body_markdown IS NOT NULL"
        ),
        0
    );
}

#[test]
fn bodies_cached_before_htmd_are_rendered_again() {
    // A cache from before the htmd step: bodies rendered by html2md.
    let mut conn = Connection::open_in_memory().expect("open in-memory db");
    let before = htmd_step();
    run(&mut conn, "main", &STEPS[..before]).expect("migrate to the step before");
    conn.execute_batch(
        "INSERT INTO folders (account_id, path, name, mailbox_id) VALUES ('a', 'INBOX', 'INBOX', 'mb1');
         INSERT INTO messages (account_id, email_id, mailbox_id, subject, body_rendered, body_markdown)
             VALUES ('a', 'e1', 'mb1', 'kept', 'plain', 'old markdown');",
    )
    .expect("cached body");

    migrate(&mut conn).expect("migrate");
    assert_eq!(user_version(&conn), STEPS.len());
    let rendered = "SELECT COUNT(*) FROM messages WHERE body_rendered IS NOT NULL OR body_markdown IS NOT NULL";
    assert_eq!(count(&conn, rendered), 0);
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM messages WHERE subject = 'kept'"
        ),
        1
    );
}

#[test]
fn a_failing_step_leaves_the_cache_at_the_step_before() {
    fn fails(tx: &Transaction) -> rusqlite::Result<()> {
        tx.execute_batch("CREATE TABLE half_done (x); SELECT * FROM no_such_table")
    }
    let steps: &[Step] = &[STEPS[0], ("fails", fails)];
    let mut conn = Connection::open_in_memory().expect("open in-memory db");

    let Err(CacheError::Migration { version, name, .. }) = run(&mut conn, "main", steps) else {
        panic!("the step's error is returned");
    };
    assert_eq!((version, name), (2, "fails"));
    assert_eq!(user_version(&conn), 1);
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM sqlite_master WHERE name = 'half_done'"
        ),
        0,
        "the failed step's changes are rolled back"
    );
}

#[test]
fn a_cache_from_a_newer_app_is_refused() {
    let mut conn = Connection::open_in_memory().expect("open in-memory db");
    conn.pragma_update(None, "user_version", STEPS.len() + 1)
        .expect("set version");
    assert!(matches!(
        migrate(&mut conn),
        Err(CacheError::NewerSchema { .. })
    ));
}

#[test]
fn fts_triggers_work() {
    let conn = migrated_in_memory();
    conn.execute(
        "INSERT INTO folders (account_id, path, name, mailbox_id, unread_count, total_count) VALUES ('a', 'INBOX', 'INBOX', 'mb1', 0, 1)",
        [],
    ).expect("insert folder");
    conn.execute(
        "INSERT INTO messages (account_id, email_id, mailbox_id, subject, sender, date, timestamp, body_rendered)
         VALUES ('a', 'e1', 'mb1', 'searchneedle', 'sender@example.com', '2026-01-01', 1000, 'body text')",
        [],
    ).expect("insert message");
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM message_fts WHERE message_fts MATCH 'searchneedle'"
        ),
        1
    );
}
