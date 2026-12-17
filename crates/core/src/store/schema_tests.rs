use rusqlite::Connection;

use super::{BASELINE, DRAFT_STEPS, STEPS, Step, migrate, migrated_in_memory};
use crate::engine::store::migrate::run;

/// The index of the htmd re-render step (#27).
fn htmd_step() -> usize {
    STEPS
        .iter()
        .position(|(name, _)| *name == "re-render bodies: htmd")
        .expect("the htmd step")
}

fn user_version(conn: &Connection) -> usize {
    conn.pragma_query_value(None, "user_version", |row| row.get("user_version"))
        .expect("user_version")
}

fn has_column(conn: &Connection, table: &str, column: &str) -> bool {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2) AS found",
        [table, column],
        |row| row.get("found"),
    )
    .expect("table_info")
}

/// The value a query selects as `n`: a count, or a pragma's value.
fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |row| row.get("n")).expect(sql)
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
            "SELECT COUNT(*) AS n FROM sqlite_master WHERE name = 'message_mailboxes'"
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
            "SELECT COUNT(*) AS n FROM messages WHERE body_markdown = 'body'"
        ),
        1,
        "bodies rendered at the current version are kept"
    );
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) AS n FROM message_mailboxes WHERE mailbox_id = 'mb1'"
        ),
        0,
        "memberships aren't backfilled again from messages.mailbox_id"
    );
    assert_eq!(
        count(&conn, "SELECT COUNT(*) AS n FROM sync_state"),
        1,
        "per-mailbox Email state is dropped; Mailbox state stays"
    );
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) AS n FROM sqlite_master WHERE name LIKE '\\_%' ESCAPE '\\'"
        ),
        0,
        "marker tables are gone"
    );
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) AS n FROM message_fts WHERE message_fts MATCH 'kept'"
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
            "SELECT COUNT(*) AS n FROM messages WHERE body_markdown IS NOT NULL"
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
    let rendered = "SELECT COUNT(*) AS n FROM messages WHERE body_rendered IS NOT NULL OR body_markdown IS NOT NULL";
    assert_eq!(count(&conn, rendered), 0);
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) AS n FROM messages WHERE subject = 'kept'"
        ),
        1
    );
}

/// Bodies rendered before html-safe-md dropped hidden elements (#288) and
/// bounded its output (#290) are rendered again; the messages stay.
#[test]
fn bodies_cached_before_hidden_elements_are_rendered_again() {
    let mut conn = Connection::open_in_memory().expect("open in-memory db");
    let before = STEPS
        .iter()
        .position(|(name, _)| *name == "re-render bodies: hidden elements")
        .expect("the hidden elements step");
    run(&mut conn, "main", &STEPS[..before]).expect("migrate to the step before");
    conn.execute_batch(
        "INSERT INTO messages (account_id, email_id, subject, body_rendered, body_markdown)
             VALUES ('a', 'opened', 'Order', 'Order W123 Order W123', 'Order W123 Order W123'),
                    ('a', 'unopened', 'Later', NULL, NULL);",
    )
    .expect("cached bodies");

    migrate(&mut conn).expect("migrate");
    let rendered = "SELECT COUNT(*) AS n FROM messages WHERE body_rendered IS NOT NULL OR body_markdown IS NOT NULL";
    assert_eq!(count(&conn, rendered), 0);
    assert_eq!(count(&conn, "SELECT COUNT(*) AS n FROM messages"), 2);
    let indexed = "SELECT COUNT(*) AS n FROM message_fts WHERE message_fts MATCH 'W123'";
    assert_eq!(count(&conn, indexed), 0, "search forgets the old text");
}

#[test]
fn fts_triggers_work() {
    let conn = migrated_in_memory();
    conn.execute(
        "INSERT INTO folders (account_id, path, name, mailbox_id, unread_count, total_count) VALUES ('a', 'INBOX', 'INBOX', 'mb1', 0, 1)",
        [],
    ).expect("insert folder");
    conn.execute(
        "INSERT INTO messages (account_id, email_id, subject, sender, date, timestamp, body_rendered)
         VALUES ('a', 'e1', 'searchneedle', 'sender@example.com', '2026-01-01', 1000, 'body text')",
        [],
    ).expect("insert message");
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) AS n FROM message_fts WHERE message_fts MATCH 'searchneedle'"
        ),
        1
    );
}

/// The rebuild that drops `messages.mailbox_id` (#21) keeps every row, its
/// attachments, membership and search, and leaves foreign keys enforced.
#[test]
fn dropping_messages_mailbox_id_keeps_the_mail() {
    let step = STEPS
        .iter()
        .position(|(name, _)| *name == "drop messages.mailbox_id")
        .expect("the step");
    let mut conn = Connection::open_in_memory().expect("open in-memory db");
    conn.execute_batch("PRAGMA foreign_keys = ON;")
        .expect("fk on");
    run(&mut conn, "main", &STEPS[..step]).expect("up to the step");
    conn.execute_batch(
        "INSERT INTO folders (account_id, path, name, mailbox_id) VALUES ('a', 'INBOX', 'INBOX', 'mb1');
         INSERT INTO messages (account_id, email_id, mailbox_id, subject, sender, body_rendered, cc)
             VALUES ('a', 'e1', 'mb1', 'rebuiltneedle', 's@example.com', 'body', 'c@example.com'),
                    ('a', 'e2', 'mb1', 'other', 's@example.com', 'body', '');
         INSERT INTO message_mailboxes VALUES ('a', 'e1', 'mb1'), ('a', 'e1', 'mb2'), ('a', 'e2', 'mb1');
         INSERT INTO attachments (account_id, email_id, idx, data) VALUES ('a', 'e1', 0, x'00');",
    )
    .expect("mail at the step before");

    migrate(&mut conn).expect("migrate");

    assert_eq!(user_version(&conn), STEPS.len());
    assert!(!has_column(&conn, "messages", "mailbox_id"));
    assert_eq!(count(&conn, "SELECT COUNT(*) AS n FROM messages"), 2);
    assert_eq!(
        count(&conn, "SELECT COUNT(*) AS n FROM message_mailboxes"),
        3
    );
    assert_eq!(count(&conn, "SELECT COUNT(*) AS n FROM attachments"), 1);
    assert_eq!(
        conn.query_row("SELECT cc FROM messages WHERE email_id = 'e1'", [], |r| {
            r.get::<_, String>("cc")
        })
        .expect("cc"),
        "c@example.com"
    );
    // Search still matches the kept rowids, and the triggers are back.
    let found = "SELECT COUNT(*) AS n FROM message_fts WHERE message_fts MATCH 'rebuiltneedle'";
    assert_eq!(count(&conn, found), 1);
    conn.execute(
        "UPDATE messages SET subject = 'renamed' WHERE email_id = 'e1'",
        [],
    )
    .expect("update");
    assert_eq!(count(&conn, found), 0);
    // Foreign keys are enforced again: deleting an email takes its
    // attachments and membership with it.
    assert_eq!(
        count(&conn, "SELECT foreign_keys AS n FROM pragma_foreign_keys"),
        1
    );
    conn.execute("DELETE FROM messages WHERE email_id = 'e1'", [])
        .expect("delete");
    assert_eq!(count(&conn, "SELECT COUNT(*) AS n FROM attachments"), 0);
    assert_eq!(
        count(&conn, "SELECT COUNT(*) AS n FROM message_mailboxes"),
        1
    );
}

/// Every object in `db`'s schema, with its SQL.
fn objects(conn: &Connection, db: &str) -> Vec<(String, String, Option<String>)> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT type, name, sql FROM \"{db}\".sqlite_master ORDER BY type, name"
        ))
        .expect("prepare");
    stmt.query_map([], |row| {
        Ok((row.get("type")?, row.get("name")?, row.get("sql")?))
    })
    .expect("query")
    .collect::<Result<_, _>>()
    .expect("rows")
}

/// The steps of `steps` that fail, or change the schema, when applied a
/// second time to a database that `fresh` returns.
fn not_idempotent(db: &str, steps: &[Step], fresh: impl Fn() -> Connection) -> Vec<String> {
    let mut found = Vec::new();
    for (index, &(name, step)) in steps.iter().enumerate() {
        let mut conn = fresh();
        run(&mut conn, db, &steps[..=index]).expect("migrate");
        let before = objects(&conn, db);
        let tx = conn.transaction().expect("tx");
        match step(&tx).and_then(|()| tx.commit()) {
            Err(e) => found.push(format!("{name}: {e}")),
            Ok(()) if objects(&conn, db) != before => {
                found.push(format!("{name}: changed the schema"));
            }
            Ok(()) => {}
        }
    }
    found
}

/// A step that runs again finds its work done (#197): openers are kept
/// apart by the lock, and this is the backstop if that ever fails.
#[test]
fn every_step_can_run_twice() {
    let cache = not_idempotent("main", STEPS, || {
        Connection::open_in_memory().expect("open in-memory db")
    });
    let drafts = not_idempotent("drafts", DRAFT_STEPS, || {
        let conn = Connection::open_in_memory().expect("open in-memory db");
        conn.execute("ATTACH DATABASE ':memory:' AS drafts", [])
            .expect("attach");
        conn
    });
    assert!(
        cache.is_empty() && drafts.is_empty(),
        "{cache:#?}\n{drafts:#?}"
    );
}
