use rusqlite::Connection;

use super::super::accounts::do_remove_account;
use super::super::coverage_queries::do_reset_coverage;
use super::super::folder_queries::do_remove_folders_by_id;
use super::super::message_queries::{do_delta_email_batch, do_remove_message, do_save_messages};
use super::super::migrate::run;
use super::super::schema::STEPS;
use super::super::state_base::StateBase;
use super::super::test_support::{ACCOUNT, email, setup_conn};
use super::super::thread_queries::{FIRST_PAGE, PAGE_AFTER, do_save_conversation};

/// `mailbox_threads` as rows, sorted.
fn index(conn: &Connection) -> Vec<(String, String, String, i64)> {
    rows(
        conn,
        "SELECT account_id, mailbox_id, thread_key, latest_ts FROM mailbox_threads",
    )
}

/// What the index should hold, grouped from scratch (the query it replaced).
fn expected(conn: &Connection) -> Vec<(String, String, String, i64)> {
    rows(
        conn,
        "SELECT mm.account_id, mm.mailbox_id, COALESCE(m.thread_id, m.email_id) AS thread_key,
                MAX(m.timestamp) AS latest_ts
         FROM message_mailboxes mm
         JOIN messages m ON m.account_id = mm.account_id AND m.email_id = mm.email_id
         GROUP BY mm.account_id, mm.mailbox_id, COALESCE(m.thread_id, m.email_id)",
    )
}

fn rows(conn: &Connection, sql: &str) -> Vec<(String, String, String, i64)> {
    let mut rows: Vec<_> = conn
        .prepare(sql)
        .expect("prepare")
        .query_map([], |r| {
            Ok((
                r.get("account_id")?,
                r.get("mailbox_id")?,
                r.get("thread_key")?,
                r.get("latest_ts")?,
            ))
        })
        .expect("query")
        .collect::<Result<_, _>>()
        .expect("rows");
    rows.sort();
    rows
}

#[track_caller]
fn holds(conn: &Connection, after: &str) {
    assert_eq!(index(conn), expected(conn), "after {after}");
}

#[test]
fn the_index_follows_every_write() {
    let conn = setup_conn();
    do_save_messages(
        &conn,
        ACCOUNT,
        &[
            email("a1", "ta", &["inbox"], 100),
            email("a2", "ta", &["inbox", "archive"], 200),
            email("b1", "tb", &["inbox"], 150),
            email("c1", "tc", &["sent"], 300),
        ],
    )
    .expect("save");
    holds(&conn, "a first save");
    assert_eq!(index(&conn).len(), 4, "ta in inbox and archive, tb, tc");

    // Newer, then moved out of the inbox and into another thread.
    do_save_messages(&conn, ACCOUNT, &[email("b1", "tb", &["inbox"], 400)]).expect("redate");
    holds(&conn, "a new timestamp");
    do_save_messages(&conn, ACCOUNT, &[email("a2", "tb", &["archive"], 200)]).expect("move");
    holds(&conn, "a new thread and mailbox");

    // A thread-less email is its own thread, keyed by its id.
    let mut lone = email("d1", "x", &["inbox"], 50);
    lone.thread_id = None;
    do_save_messages(&conn, ACCOUNT, &[lone]).expect("lone");
    holds(&conn, "a thread-less email");

    do_delta_email_batch(
        &conn,
        ACCOUNT,
        &["c1".to_string()],
        &[email("e1", "ta", &["inbox"], 500)],
        &StateBase::current(&conn, ACCOUNT, "Email"),
        "s1",
        crate::engine::store::BatchCreated::Last(vec![]),
    )
    .expect("delta");
    holds(&conn, "a delta batch");

    do_remove_message(
        &conn,
        ACCOUNT,
        "b1",
        &StateBase::current(&conn, ACCOUNT, "Email"),
    )
    .expect("remove");
    holds(&conn, "removing an email");

    do_save_conversation(
        &conn,
        ACCOUNT,
        "ta",
        &[email("a1", "ta", &["inbox"], 100)],
        &StateBase::current(&conn, ACCOUNT, "Email"),
    )
    .expect("conversation");
    holds(&conn, "saving a conversation that lost an email");

    do_remove_folders_by_id(&conn, ACCOUNT, &["archive".to_string()]).expect("remove folder");
    holds(&conn, "removing a folder");

    do_reset_coverage(&conn, ACCOUNT).expect("reset");
    holds(&conn, "a coverage reset");
    do_save_messages(&conn, ACCOUNT, &[email("a1", "ta", &["inbox"], 100)]).expect("again");
    holds(&conn, "saving after a reset");

    do_remove_account(&conn, ACCOUNT).expect("remove account");
    holds(&conn, "removing the account");
    assert!(index(&conn).is_empty());
}

#[test]
fn the_migration_fills_the_index_from_the_cache() {
    let mut conn = Connection::open_in_memory().expect("open");
    let step = STEPS
        .iter()
        .position(|(name, _)| *name == "mailbox_threads")
        .expect("the step");
    run(&mut conn, "main", &STEPS[..step]).expect("up to the step");
    conn.execute_batch(
        "INSERT INTO folders (account_id, path, name, mailbox_id) VALUES ('acct', 'inbox', 'inbox', 'inbox');
         INSERT INTO messages (account_id, email_id, thread_id, timestamp) VALUES
             ('acct', 'a1', 'ta', 100), ('acct', 'a2', 'ta', 200), ('acct', 'b1', NULL, 150);
         INSERT INTO message_mailboxes (account_id, email_id, mailbox_id) VALUES
             ('acct', 'a1', 'inbox'), ('acct', 'a2', 'inbox'), ('acct', 'b1', 'inbox');",
    )
    .expect("cache from before the step");

    run(&mut conn, "main", STEPS).expect("the step");
    assert_eq!(
        index(&conn),
        vec![
            ("acct".into(), "inbox".into(), "b1".into(), 150),
            ("acct".into(), "inbox".into(), "ta".into(), 200),
        ]
    );
    holds(&conn, "the migration");
}

#[test]
fn a_page_is_an_index_range_scan() {
    let conn = setup_conn();
    for (sql, params) in [
        (FIRST_PAGE, &["a", "b", "0", "50"][..]),
        (PAGE_AFTER, &["a", "b", "0", "100", "c", "50"][..]),
    ] {
        let plan: Vec<String> = conn
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .expect("prepare")
            .query_map(rusqlite::params_from_iter(params), |r| r.get("detail"))
            .expect("query")
            .collect::<Result<_, _>>()
            .expect("rows");
        // Bounded by the index on both sides, already in order: no sort.
        let [step] = plan.as_slice() else {
            panic!("{plan:?}");
        };
        assert!(step.contains("idx_mailbox_threads_page"), "{plan:?}");
        let bounds = if sql == PAGE_AFTER {
            "latest_ts>? AND latest_ts<?"
        } else {
            "latest_ts>?"
        };
        assert!(step.contains(bounds), "{plan:?}");
    }
}
