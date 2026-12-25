//! If a sync stops between batches, its next run starts after the mail
//! already cached. Keep those created IDs with the cursor until a batch
//! finishes the run and hands them to the sorting rules (#385).

use rusqlite::{Transaction, params};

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
    /// The IDs ready for sorting. Empty while paging.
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
    match created {
        BatchCreated::More(ids) => {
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
            Ok(BatchSaved::Written(Vec::new()))
        }
        BatchCreated::Last(ids) => {
            let mut pending = tx
                .prepare_cached(
                    "SELECT email_id FROM pending_sort WHERE account_id = ?1 ORDER BY rowid",
                )
                .map_err(sqlite("prepare pending sort read"))?
                .query_map([account], |row| row.get::<_, String>("email_id"))
                .map_err(sqlite("read pending sort"))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(sqlite("read pending sort ID"))?;
            if !pending.is_empty() {
                clear(tx, account)?;
            }
            pending.extend(ids);
            Ok(BatchSaved::Written(pending))
        }
    }
}
