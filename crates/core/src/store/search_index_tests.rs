use rusqlite::Connection;

use crate::engine::store::migrate::run;
use crate::engine::store::schema::STEPS;

fn step() -> usize {
    STEPS
        .iter()
        .position(|(name, _)| name.starts_with("message_fts:"))
        .expect("the index step")
}

fn matches(conn: &Connection, query: &str) -> Vec<String> {
    conn.prepare(
        "SELECT m.email_id FROM message_fts f JOIN messages m ON m.rowid = f.rowid
         WHERE message_fts MATCH ?1 ORDER BY m.email_id",
    )
    .expect("prepare")
    .query_map([query], |row| row.get("email_id"))
    .expect("query")
    .collect::<rusqlite::Result<_>>()
    .expect("rows")
}

/// A cache at the step before, with mail in it.
fn cache_before_the_step() -> Connection {
    let mut conn = Connection::open_in_memory().expect("open");
    run(&mut conn, "main", &STEPS[..step()]).expect("up to the step");
    conn.execute_batch(
        "INSERT INTO messages (account_id, email_id, subject, sender, recipient, cc, body_rendered)
         VALUES ('a', 'e1', 'Résumé attached', 'alice@example.com', 'Bob <bob@example.com>',
                 'dave@example.com', 'Hi Bob,\n\nsee the café menu before Friday.\n\nAlice'),
                ('a', 'e2', 'Lunch', 'carol@example.com', 'erin@example.com', '', NULL);",
    )
    .expect("mail at the step before");
    conn
}

#[test]
fn the_step_indexes_what_was_cached() {
    let mut conn = cache_before_the_step();
    run(&mut conn, "main", &STEPS[..=step()]).expect("through the step");

    assert_eq!(matches(&conn, "recipient : bob"), vec!["e1"]);
    assert_eq!(matches(&conn, "cc : dave"), vec!["e1"]);
    assert_eq!(matches(&conn, "recipient : erin"), vec!["e2"]);
    assert_eq!(matches(&conn, "lunch"), vec!["e2"]);
}

#[test]
fn accents_are_folded_both_ways() {
    let mut conn = cache_before_the_step();
    run(&mut conn, "main", &STEPS[..=step()]).expect("through the step");

    assert_eq!(matches(&conn, "resume"), vec!["e1"]);
    assert_eq!(matches(&conn, "résumé"), vec!["e1"]);
    assert_eq!(matches(&conn, "cafe"), vec!["e1"]);
    assert_eq!(matches(&conn, "caf*"), vec!["e1"]);
}

#[test]
fn the_triggers_keep_every_column_current() {
    let mut conn = cache_before_the_step();
    run(&mut conn, "main", &STEPS[..=step()]).expect("through the step");

    conn.execute(
        "UPDATE messages SET recipient = 'frank@example.com', cc = 'grace@example.com'
         WHERE email_id = 'e2'",
        [],
    )
    .expect("update");
    assert!(matches(&conn, "recipient : erin").is_empty());
    assert_eq!(matches(&conn, "recipient : frank"), vec!["e2"]);
    assert_eq!(matches(&conn, "cc : grace"), vec!["e2"]);

    conn.execute_batch(
        "INSERT INTO messages (account_id, email_id, subject, recipient)
             VALUES ('a', 'e3', 'new', 'heidi@example.com');
         DELETE FROM messages WHERE email_id = 'e1';",
    )
    .expect("insert and delete");
    assert_eq!(matches(&conn, "recipient : heidi"), vec!["e3"]);
    assert!(matches(&conn, "resume").is_empty());
}

#[test]
fn the_index_folds_as_suggestions_do() {
    use super::{CREATE, TOKENIZE};
    assert!(CREATE.contains(&format!("tokenize = '{TOKENIZE}'")));
}
