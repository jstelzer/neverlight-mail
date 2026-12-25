//! Removing an account (#259): its rows go, and none come back.

use rusqlite::{Connection, Transaction};

use super::error::{ACCOUNT_REMOVED, CacheError, sqlite};

/// Every table that holds an account's rows: children before parents (a
/// draft's attachments cascade). A table with an `account_id` column must be
/// here (`every_account_table_is_cleared_and_guarded`).
pub(super) const ACCOUNT_TABLES: [&str; 14] = [
    "pending_sort",
    "mailbox_coverage",
    "mailbox_threads",
    "message_mailboxes",
    "attachments",
    "messages",
    "folders",
    "sync_state",
    "masked_emails",
    "contact_addresses",
    "contact_books",
    "drafts.draft",
    "drafts.draft_copy",
    "drafts.sent_from",
];

/// Cache step (#306): the removed accounts' marks in the cache file, and
/// the triggers that refuse their rows. The tables are those of this step's
/// version: a table added later refuses in its own step ([`refuse_removed`]).
pub(super) fn mark_in_cache(tx: &Transaction) -> rusqlite::Result<()> {
    refuse_removed(
        tx,
        "main",
        &[
            "mailbox_coverage",
            "mailbox_threads",
            "message_mailboxes",
            "attachments",
            "messages",
            "folders",
            "sync_state",
            "masked_emails",
            "contact_addresses",
            "contact_books",
        ],
    )
}

/// The same in the drafts file.
pub(super) fn mark_in_drafts(tx: &Transaction) -> rusqlite::Result<()> {
    refuse_removed(tx, "drafts", &["draft", "draft_copy", "sent_from"])
}

/// Refuse inserts into `tables` of database `db` for an account marked
/// removed there. The triggers are in the file, so they hold for every
/// process sharing it, now or later. A step that rebuilds one of the tables
/// drops its trigger and must call this again
/// (`every_account_table_is_cleared_and_guarded`).
pub(super) fn refuse_removed(tx: &Transaction, db: &str, tables: &[&str]) -> rusqlite::Result<()> {
    tx.execute_batch(&format!(
        "CREATE TABLE IF NOT EXISTS {db}.removed_accounts (id TEXT PRIMARY KEY)"
    ))?;
    for table in tables {
        tx.execute_batch(&format!(
            "CREATE TRIGGER IF NOT EXISTS {db}.removed_{table} BEFORE INSERT ON {table}
             WHEN NEW.account_id IN (SELECT id FROM removed_accounts)
             BEGIN SELECT RAISE(ABORT, '{ACCOUNT_REMOVED}'); END"
        ))?;
    }
    Ok(())
}

/// Delete the account's rows, and refuse any written for it from now on, by
/// any process sharing the files (#259, #306, `tla/Removal.tla`): a sync or
/// a composer still running for it would write them back, and to the state
/// check a sync after the removal looks like a new account's first.
///
/// Each file has its own mark. SQLite commits the two one after the other,
/// so with one mark another process could write to the file committed first
/// before the mark in the second shows.
pub(super) fn do_remove_account(conn: &Connection, account_id: &str) -> Result<(), CacheError> {
    let tx = conn
        .unchecked_transaction()
        .map_err(sqlite("Cache tx error"))?;
    for table in ACCOUNT_TABLES {
        tx.execute(
            &format!("DELETE FROM {table} WHERE account_id = ?1"),
            [account_id],
        )
        .map_err(sqlite("Account cleanup error"))?;
    }
    for db in ["main", "drafts"] {
        tx.execute(
            &format!("INSERT OR IGNORE INTO {db}.removed_accounts (id) VALUES (?1)"),
            [account_id],
        )
        .map_err(sqlite("Account cleanup error"))?;
    }
    tx.commit().map_err(sqlite("Cache commit error"))?;
    Ok(())
}

#[cfg(test)]
#[path = "removed_account_tests.rs"]
mod tests;
