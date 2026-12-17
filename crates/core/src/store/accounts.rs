//! Removing an account (#259): its rows go, and none come back.

use rusqlite::Connection;

use super::error::{ACCOUNT_REMOVED, CacheError, sqlite};

/// Every table that holds an account's rows: children before parents (a
/// draft's attachments cascade). A table with an `account_id` column must be
/// here (`every_account_table_is_cleared_and_guarded`).
pub(super) const ACCOUNT_TABLES: [&str; 13] = [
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

/// Delete the account's rows, and refuse any written for it from now on in
/// this process (#259): a sync still running for it would write them back.
/// The refusal is `TEMP` triggers on this connection, the process's one, so
/// every write path is covered and a refused batch rolls back whole.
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
    tx.execute_batch(
        "CREATE TEMP TABLE IF NOT EXISTS removed_accounts (account_id TEXT PRIMARY KEY)",
    )
    .map_err(sqlite("Account cleanup error"))?;
    tx.execute(
        "INSERT OR IGNORE INTO temp.removed_accounts (account_id) VALUES (?1)",
        [account_id],
    )
    .map_err(sqlite("Account cleanup error"))?;
    for table in ACCOUNT_TABLES {
        let trigger = format!("removed_{}", table.replace('.', "_"));
        tx.execute_batch(&format!(
            "CREATE TEMP TRIGGER IF NOT EXISTS {trigger} BEFORE INSERT ON {table}
             WHEN NEW.account_id IN (SELECT account_id FROM temp.removed_accounts)
             BEGIN SELECT RAISE(ABORT, '{ACCOUNT_REMOVED}'); END"
        ))
        .map_err(sqlite("Account cleanup error"))?;
    }

    tx.commit().map_err(sqlite("Cache commit error"))?;
    Ok(())
}

#[cfg(test)]
#[path = "removed_account_tests.rs"]
mod tests;
