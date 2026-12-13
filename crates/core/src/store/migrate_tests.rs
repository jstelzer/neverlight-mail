use rusqlite::{Connection, Transaction};

use super::run;
use crate::engine::store::error::CacheError;
use crate::engine::store::schema::{STEPS, Step};

fn user_version(conn: &Connection) -> usize {
    conn.pragma_query_value(None, "user_version", |row| row.get("user_version"))
        .expect("user_version")
}

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |row| row.get("n")).expect("count")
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
            "SELECT COUNT(*) AS n FROM sqlite_master WHERE name = 'half_done'"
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
        run(&mut conn, "main", STEPS),
        Err(CacheError::NewerSchema { .. })
    ));
}
