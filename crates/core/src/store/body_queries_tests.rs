use rusqlite::Connection;

use crate::engine::store::migrate::run;
use crate::engine::store::schema::STEPS;

fn step() -> usize {
    STEPS
        .iter()
        .position(|(name, _)| *name == "re-render stub bodies")
        .expect("the stub step")
}

/// A cache at the step before: one newsletter saved with its stub plain
/// part, one real body, one message never opened.
fn cache_before_the_step() -> Connection {
    let mut conn = Connection::open_in_memory().expect("open");
    run(&mut conn, "main", &STEPS[..step()]).expect("up to the step");
    conn.execute_batch(
        "INSERT INTO messages (account_id, email_id, subject, body_rendered, body_markdown)
         VALUES ('a', 'stub', 'Spring issue', 'View this email in your browser',
                 'The spring renewal is due.'),
                ('a', 'real', 'Lunch',
                 'Hey,\n\nLunch on Thursday works for me.\n\nSee you then', 'Hey, lunch'),
                ('a', 'unopened', 'Later', NULL, NULL);",
    )
    .expect("mail at the step before");
    conn
}

fn bodies(conn: &Connection) -> Vec<(String, Option<String>, Option<String>)> {
    conn.prepare("SELECT email_id, body_rendered, body_markdown FROM messages ORDER BY email_id")
        .expect("prepare")
        .query_map([], |row| {
            Ok((
                row.get("email_id")?,
                row.get("body_rendered")?,
                row.get("body_markdown")?,
            ))
        })
        .expect("query")
        .collect::<rusqlite::Result<_>>()
        .expect("rows")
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

#[test]
fn the_step_drops_only_stub_bodies() {
    let mut conn = cache_before_the_step();
    run(&mut conn, "main", &STEPS[..=step()]).expect("through the step");

    let real = "Hey,\n\nLunch on Thursday works for me.\n\nSee you then";
    assert_eq!(
        bodies(&conn),
        vec![
            ("real".into(), Some(real.into()), Some("Hey, lunch".into())),
            ("stub".into(), None, None),
            ("unopened".into(), None, None),
        ]
    );
}

#[test]
fn the_index_forgets_the_stub() {
    let mut conn = cache_before_the_step();
    assert_eq!(matches(&conn, "browser"), vec!["stub"]);
    run(&mut conn, "main", &STEPS[..=step()]).expect("through the step");

    assert!(matches(&conn, "browser").is_empty());
    assert_eq!(matches(&conn, "spring"), vec!["stub"], "the subject stays");
    assert_eq!(matches(&conn, "thursday"), vec!["real"]);
}

/// A cached body rendered from a plain part that was its HTML's stylesheet
/// (#285) is dropped, so it re-renders from the HTML; a real one stays.
#[test]
fn the_stylesheet_step_drops_only_stylesheet_bodies() {
    let step = STEPS
        .iter()
        .position(|(name, _)| *name == "re-render stylesheet bodies")
        .expect("the stylesheet step");
    let mut conn = Connection::open_in_memory().expect("open");
    run(&mut conn, "main", &STEPS[..step]).expect("up to the step");
    let stylesheet = "@font-face {\n  font-family: 'Display';\n}\nbody {\n  margin: 0;\n  padding: 0;\n}\n\
                      .tile img {\n  height: 192px;\n  width: 324px;\n}\nShop Online";
    conn.execute(
        "INSERT INTO messages (account_id, email_id, subject, body_rendered, body_markdown)
         VALUES ('a', 'css', 'Setup', ?1, ?1),
                ('a', 'real', 'Lunch',
                 'Hey,\n\nLunch on Thursday works for me.\n\nSee you then', 'Hey, lunch')",
        [stylesheet],
    )
    .expect("mail at the step before");
    run(&mut conn, "main", &STEPS[..=step]).expect("through the step");

    let real = "Hey,\n\nLunch on Thursday works for me.\n\nSee you then";
    assert_eq!(
        bodies(&conn),
        vec![
            ("css".into(), None, None),
            ("real".into(), Some(real.into()), Some("Hey, lunch".into())),
        ]
    );
}
