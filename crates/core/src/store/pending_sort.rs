//! The mail the sorting rules haven't been run on yet: every ID a sync
//! found created stays here, saved with the sync's cursor, until a run
//! covered it (`sorted`). So a sync that stops between batches, a run that
//! fails and an app that quits before its run all leave the work for the
//! next sync (#385, #388).

use rusqlite::{Connection, Transaction, params};

use super::error::{CacheError, sqlite};
use super::state_base::Current;

pub(super) fn create_table(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS pending_sort (
            account_id TEXT NOT NULL, email_id TEXT NOT NULL,
            PRIMARY KEY (account_id, email_id)
        )",
    )?;
    super::accounts::refuse_removed(tx, "main", &["pending_sort"])
}

/// Created IDs on a page of changes. The last page includes a stop at the
/// sync's batch limit, where the caller also runs the rules.
pub(crate) enum BatchCreated {
    More(Vec<String>),
    Last(Vec<String>),
}

pub(crate) enum BatchSaved {
    Stale,
    /// The IDs to sort now: everything not yet sorted, oldest first. Empty
    /// while paging.
    Written(Vec<String>),
}

pub(super) fn clear(tx: &Transaction, account: &str) -> Result<(), CacheError> {
    tx.execute("DELETE FROM pending_sort WHERE account_id = ?1", [account])
        .map_err(sqlite("clear pending sort"))?;
    Ok(())
}

pub(super) fn save(
    current: &Current<'_>,
    account: &str,
    destroyed: &[String],
    created: BatchCreated,
) -> Result<BatchSaved, CacheError> {
    let tx = current.tx();
    for id in destroyed {
        tx.execute(
            "DELETE FROM pending_sort WHERE account_id = ?1 AND email_id = ?2",
            params![account, id],
        )
        .map_err(sqlite("forget destroyed email for sorting"))?;
    }
    let (ids, last) = match created {
        BatchCreated::More(ids) => (ids, false),
        BatchCreated::Last(ids) => (ids, true),
    };
    {
        let mut statement = tx
            .prepare_cached(
                "INSERT OR IGNORE INTO pending_sort (account_id, email_id) VALUES (?1, ?2)",
            )
            .map_err(sqlite("prepare pending sort"))?;
        for id in ids {
            statement
                .execute(params![account, id])
                .map_err(sqlite("save pending sort"))?;
        }
    }
    if !last {
        return Ok(BatchSaved::Written(Vec::new()));
    }
    let pending = tx
        .prepare_cached("SELECT email_id FROM pending_sort WHERE account_id = ?1 ORDER BY rowid")
        .map_err(sqlite("prepare pending sort read"))?
        .query_map([account], |row| row.get::<_, String>("email_id"))
        .map_err(sqlite("read pending sort"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sqlite("read pending sort ID"))?;
    Ok(BatchSaved::Written(pending))
}

/// A run of the rules covered these: they're not sorted again.
pub(super) fn sorted(conn: &Connection, account: &str, ids: &[String]) -> Result<(), CacheError> {
    let tx = conn
        .unchecked_transaction()
        .map_err(sqlite("Cache tx error"))?;
    {
        let mut statement = tx
            .prepare_cached("DELETE FROM pending_sort WHERE account_id = ?1 AND email_id = ?2")
            .map_err(sqlite("prepare sorted"))?;
        for id in ids {
            statement
                .execute(params![account, id])
                .map_err(sqlite("forget sorted email"))?;
        }
    }
    tx.commit().map_err(sqlite("Cache commit error"))
}
