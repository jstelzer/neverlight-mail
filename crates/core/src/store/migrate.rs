//! Applying the schema's steps (`schema.rs`), and the files around it.
//!
//! Each step runs once, in order, in its own transaction, so a step that fails
//! leaves the database as the previous step left it, and the error is returned.
//! A step's transaction holds the write lock from before it reads the
//! version, so connections opening the same file at once migrate it once
//! (#197).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rusqlite::{Connection, Transaction, TransactionBehavior};

use super::error::{CacheError, sqlite};
use super::schema::Step;

/// Switch database `db` to WAL. A new file switches once; another connection
/// opening it at the same moment (#197) gets `SQLITE_BUSY` straight away,
/// since SQLite doesn't wait for this lock, so it retries until the
/// switch is done or the busy timeout's 5 s pass.
pub(super) fn use_wal(conn: &Connection, db: &str) -> Result<(), CacheError> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let mode = conn.pragma_update_and_check(Some(db), "journal_mode", "WAL", |row| {
            row.get::<_, String>("journal_mode")
        });
        match mode {
            Err(rusqlite::Error::SqliteFailure(e, _))
                if e.code == rusqlite::ErrorCode::DatabaseBusy && Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            // An in-memory database stays `memory`; it has no file to share.
            Ok(_) => return Ok(()),
            Err(e) => return Err(sqlite("Failed to set a cache database to WAL")(e)),
        }
    }
}

/// Apply the steps `db` hasn't had. Foreign keys are off while they run, so a
/// step can rebuild a table without `DROP TABLE` cascading to the rows that
/// reference it; each step must leave none broken (`foreign_key_check`)
/// before it commits.
pub(super) fn run(conn: &mut Connection, db: &str, steps: &[Step]) -> Result<(), CacheError> {
    let enforced: bool = conn
        .pragma_query_value(None, "foreign_keys", |row| row.get("foreign_keys"))
        .map_err(sqlite("Failed to read foreign_keys"))?;
    conn.pragma_update(None, "foreign_keys", false)
        .map_err(sqlite("Failed to turn foreign keys off for migrating"))?;
    let result = run_steps(conn, db, steps);
    conn.pragma_update(None, "foreign_keys", enforced)
        .map_err(sqlite("Failed to restore foreign keys after migrating"))?;
    result
}

fn run_steps(conn: &mut Connection, db: &str, steps: &[Step]) -> Result<(), CacheError> {
    // Each step takes the write lock before reading the version, so another
    // connection migrating the same file (another handle, another process)
    // waits, then finds the step done (#197). Read outside the lock, both
    // would apply it, and the second would fail.
    loop {
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sqlite("Failed to start cache migration"))?;
        let done: usize = tx
            .pragma_query_value(Some(db), "user_version", |row| row.get("user_version"))
            .map_err(sqlite("Failed to read cache schema version"))?;
        if done > steps.len() {
            return Err(CacheError::NewerSchema {
                found: done,
                known: steps.len(),
            });
        }
        let Some(&(name, step)) = steps.get(done) else {
            return Ok(());
        };
        let version = done + 1;
        log::info!("Migration {db} {version}: {name}");
        step(&tx)
            .and_then(|()| foreign_keys_hold(&tx, db))
            .and_then(|()| tx.pragma_update(Some(db), "user_version", version))
            .and_then(|()| tx.commit())
            .map_err(|source| CacheError::Migration {
                version,
                name,
                source,
            })?;
    }
}

/// Fails if any row in `db` references one that doesn't exist.
fn foreign_keys_hold(tx: &Transaction, db: &str) -> rusqlite::Result<()> {
    let broken = tx
        .prepare(&format!("PRAGMA \"{db}\".foreign_key_check"))?
        .exists([])?;
    if broken {
        return Err(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY),
            Some("the step left a foreign key broken".into()),
        ));
    }
    Ok(())
}

/// Rename the cache file (and its WAL files) to `<name>.broken-<unix time>`.
pub(super) fn move_aside(db_file: &Path) -> Result<PathBuf, CacheError> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let mut aside = db_file.as_os_str().to_owned();
    aside.push(format!(".broken-{stamp}"));
    let aside = PathBuf::from(aside);
    for suffix in ["", "-wal", "-shm"] {
        let mut from = db_file.as_os_str().to_owned();
        from.push(suffix);
        let mut to = aside.as_os_str().to_owned();
        to.push(suffix);
        match std::fs::rename(&from, &to) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && !suffix.is_empty() => {}
            Err(e) => {
                return Err(CacheError::Open(format!(
                    "Failed to move the cache aside: {e}"
                )));
            }
        }
    }
    Ok(aside)
}

#[cfg(test)]
#[path = "migrate_tests.rs"]
mod tests;
