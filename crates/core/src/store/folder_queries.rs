//! Folder, account, and sync state SQL operations.

use super::error::{CacheError, sqlite};
use rusqlite::Connection;

use crate::engine::models::Folder;
use crate::engine::rights::MailboxRights;

/// Inner save-folders logic that operates on an existing transaction.
fn save_folders_in_tx(
    tx: &rusqlite::Transaction<'_>,
    account_id: &str,
    folders: &[Folder],
) -> Result<(), CacheError> {
    // Prune first: a mailbox recreated under its old name has a new id, and
    // the stale row would collide with it on (account_id, path).
    let server_ids: Vec<&str> = folders.iter().map(|f| f.mailbox_id.as_str()).collect();
    if server_ids.is_empty() {
        tx.execute(
            "DELETE FROM mailbox_coverage WHERE account_id = ?1",
            [account_id],
        )
        .map_err(sqlite("Cache coverage cascade error"))?;
        tx.execute(
            "DELETE FROM message_mailboxes WHERE account_id = ?1",
            [account_id],
        )
        .map_err(sqlite("Cache junction cascade error"))?;
        tx.execute(
            "DELETE FROM attachments WHERE account_id = ?1 AND email_id IN (
                SELECT email_id FROM messages WHERE account_id = ?1
            )",
            [account_id],
        )
        .map_err(sqlite("Cache cascade error"))?;
        tx.execute("DELETE FROM messages WHERE account_id = ?1", [account_id])
            .map_err(sqlite("Cache cascade error"))?;
        tx.execute("DELETE FROM folders WHERE account_id = ?1", [account_id])
            .map_err(sqlite("Cache delete error"))?;
    } else {
        let placeholders: String = (0..server_ids.len())
            .map(|i| format!("?{}", i + 2))
            .collect::<Vec<_>>()
            .join(",");

        let mut params: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();
        params.push(Box::new(account_id.to_string()));
        for id in &server_ids {
            params.push(Box::new(id.to_string()));
        }
        let param_refs: Vec<&dyn rusqlite::types::ToSql> =
            params.iter().map(|p| p.as_ref()).collect();

        // Remove coverage and junction rows for stale mailboxes
        let sql = format!(
            "DELETE FROM mailbox_coverage WHERE account_id = ?1 AND mailbox_id NOT IN ({placeholders})"
        );
        tx.execute(&sql, param_refs.as_slice())
            .map_err(sqlite("Cache coverage cascade error"))?;
        let sql = format!(
            "DELETE FROM message_mailboxes WHERE account_id = ?1 AND mailbox_id NOT IN ({placeholders})"
        );
        tx.execute(&sql, param_refs.as_slice())
            .map_err(sqlite("Cache junction cascade error"))?;

        // Remove orphaned messages (no remaining mailbox associations)
        tx.execute(
            "DELETE FROM attachments WHERE account_id = ?1 AND email_id NOT IN (
                SELECT email_id FROM message_mailboxes WHERE account_id = ?1
            )",
            [account_id],
        )
        .map_err(sqlite("Cache cascade error"))?;
        tx.execute(
            "DELETE FROM messages WHERE account_id = ?1 AND email_id NOT IN (
                SELECT email_id FROM message_mailboxes WHERE account_id = ?1
            )",
            [account_id],
        )
        .map_err(sqlite("Cache cascade error"))?;

        let sql = format!(
            "DELETE FROM folders WHERE account_id = ?1 AND mailbox_id NOT IN ({placeholders})"
        );
        tx.execute(&sql, param_refs.as_slice())
            .map_err(sqlite("Cache delete error"))?;
    }

    upsert_folders_in_tx(tx, account_id, folders)
}

pub(super) fn do_save_folders(
    conn: &Connection,
    account_id: &str,
    folders: &[Folder],
) -> Result<(), CacheError> {
    let tx = conn
        .unchecked_transaction()
        .map_err(sqlite("Cache tx error"))?;
    save_folders_in_tx(&tx, account_id, folders)?;
    tx.commit().map_err(sqlite("Cache commit error"))?;
    Ok(())
}

/// Atomic: save folders + set sync state in one transaction.
pub(super) fn do_save_folders_and_set_state(
    conn: &Connection,
    account_id: &str,
    folders: &[Folder],
    resource: &str,
    state: &str,
) -> Result<(), CacheError> {
    let tx = conn
        .unchecked_transaction()
        .map_err(sqlite("Cache tx error"))?;
    save_folders_in_tx(&tx, account_id, folders)?;
    set_state_in_tx(&tx, account_id, resource, state)?;
    tx.commit().map_err(sqlite("Cache commit error"))?;
    Ok(())
}

/// Atomic: upsert + remove folders + set sync state in one transaction.
pub(super) fn do_delta_folders_and_set_state(
    conn: &Connection,
    account_id: &str,
    upsert: &[Folder],
    remove_ids: &[String],
    resource: &str,
    state: &str,
) -> Result<(), CacheError> {
    let tx = conn
        .unchecked_transaction()
        .map_err(sqlite("Cache tx error"))?;

    // Remove destroyed folders (cascade to messages + attachments) before
    // upserting: a folder deleted and recreated under its old name arrives
    // as one destroyed id and one created id with the same path.
    if !remove_ids.is_empty() {
        remove_folders_in_tx(&tx, account_id, remove_ids)?;
    }

    upsert_folders_in_tx(&tx, account_id, upsert)?;

    // Set state
    set_state_in_tx(&tx, account_id, resource, state)?;

    tx.commit().map_err(sqlite("Cache commit error"))?;
    Ok(())
}

/// Set sync state within an existing transaction.
fn set_state_in_tx(
    tx: &rusqlite::Transaction<'_>,
    account_id: &str,
    resource: &str,
    state: &str,
) -> Result<(), CacheError> {
    tx.execute(
        "INSERT INTO sync_state (account_id, resource, state) VALUES (?1, ?2, ?3)
         ON CONFLICT(account_id, resource) DO UPDATE SET state = excluded.state",
        rusqlite::params![account_id, resource, state],
    )
    .map_err(sqlite("set_state error"))?;
    Ok(())
}

/// Upsert folders within an existing transaction (no prune).
fn upsert_folders_in_tx(
    tx: &rusqlite::Transaction<'_>,
    account_id: &str,
    folders: &[Folder],
) -> Result<(), CacheError> {
    let mut stmt = tx
        .prepare(
            "INSERT INTO folders (account_id, path, name, mailbox_id, role, sort_order, unread_count, total_count, parent_id, rights)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(account_id, mailbox_id) DO UPDATE SET
                 path = excluded.path,
                 name = excluded.name,
                 role = excluded.role,
                 sort_order = excluded.sort_order,
                 unread_count = excluded.unread_count,
                 total_count = excluded.total_count,
                 parent_id = excluded.parent_id,
                 rights = excluded.rights",
        )
        .map_err(sqlite("Cache prepare error"))?;

    for f in folders {
        stmt.execute(rusqlite::params![
            account_id,
            f.path,
            f.name,
            f.mailbox_id,
            f.role,
            f.sort_order,
            f.unread_count,
            f.total_count,
            f.parent_id,
            f.rights.bits(),
        ])
        .map_err(sqlite("Cache upsert error"))?;
    }
    drop(stmt);
    Ok(())
}

/// Remove folders by ID within an existing transaction (cascade).
fn remove_folders_in_tx(
    tx: &rusqlite::Transaction<'_>,
    account_id: &str,
    mailbox_ids: &[String],
) -> Result<(), CacheError> {
    if mailbox_ids.is_empty() {
        return Ok(());
    }

    let placeholders: String = (0..mailbox_ids.len())
        .map(|i| format!("?{}", i + 2))
        .collect::<Vec<_>>()
        .join(",");

    let mut params: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();
    params.push(Box::new(account_id.to_string()));
    for id in mailbox_ids {
        params.push(Box::new(id.clone()));
    }
    let param_refs: Vec<&dyn rusqlite::types::ToSql> = params.iter().map(|p| p.as_ref()).collect();

    // Cascade: junction rows → orphaned messages/attachments → folders
    let sql = format!(
        "DELETE FROM mailbox_coverage WHERE account_id = ?1 AND mailbox_id IN ({placeholders})"
    );
    tx.execute(&sql, param_refs.as_slice())
        .map_err(sqlite("Cache coverage cascade error"))?;
    let sql = format!(
        "DELETE FROM message_mailboxes WHERE account_id = ?1 AND mailbox_id IN ({placeholders})"
    );
    tx.execute(&sql, param_refs.as_slice())
        .map_err(sqlite("Cache junction cascade error"))?;

    tx.execute(
        "DELETE FROM attachments WHERE account_id = ?1 AND email_id NOT IN (
            SELECT email_id FROM message_mailboxes WHERE account_id = ?1
        )",
        [account_id],
    )
    .map_err(sqlite("Cache cascade error"))?;
    tx.execute(
        "DELETE FROM messages WHERE account_id = ?1 AND email_id NOT IN (
            SELECT email_id FROM message_mailboxes WHERE account_id = ?1
        )",
        [account_id],
    )
    .map_err(sqlite("Cache cascade error"))?;

    let sql =
        format!("DELETE FROM folders WHERE account_id = ?1 AND mailbox_id IN ({placeholders})");
    tx.execute(&sql, param_refs.as_slice())
        .map_err(sqlite("Cache delete error"))?;

    Ok(())
}

/// Upsert folders without pruning absent ones.
///
/// Unlike `do_save_folders`, this inserts/updates the given folders but does
/// NOT delete folders missing from the list. Used by delta sync to apply
/// created/updated mailboxes without affecting the rest.
pub(super) fn do_upsert_folders(
    conn: &Connection,
    account_id: &str,
    folders: &[Folder],
) -> Result<(), CacheError> {
    let tx = conn
        .unchecked_transaction()
        .map_err(sqlite("Cache tx error"))?;

    let mut stmt = tx
        .prepare(
            "INSERT INTO folders (account_id, path, name, mailbox_id, role, sort_order, unread_count, total_count, parent_id, rights)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(account_id, path) DO UPDATE SET
                 name = excluded.name,
                 mailbox_id = excluded.mailbox_id,
                 role = excluded.role,
                 sort_order = excluded.sort_order,
                 unread_count = excluded.unread_count,
                 total_count = excluded.total_count,
                 parent_id = excluded.parent_id,
                 rights = excluded.rights",
        )
        .map_err(sqlite("Cache prepare error"))?;

    for f in folders {
        stmt.execute(rusqlite::params![
            account_id,
            f.path,
            f.name,
            f.mailbox_id,
            f.role,
            f.sort_order,
            f.unread_count,
            f.total_count,
            f.parent_id,
            f.rights.bits(),
        ])
        .map_err(sqlite("Cache upsert error"))?;
    }
    drop(stmt);

    tx.commit().map_err(sqlite("Cache commit error"))?;
    Ok(())
}

/// Remove specific folders by mailbox ID, cascading to their messages and attachments.
pub(super) fn do_remove_folders_by_id(
    conn: &Connection,
    account_id: &str,
    mailbox_ids: &[String],
) -> Result<(), CacheError> {
    if mailbox_ids.is_empty() {
        return Ok(());
    }

    let tx = conn
        .unchecked_transaction()
        .map_err(sqlite("Cache tx error"))?;

    let placeholders: String = (0..mailbox_ids.len())
        .map(|i| format!("?{}", i + 2))
        .collect::<Vec<_>>()
        .join(",");

    let mut params: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();
    params.push(Box::new(account_id.to_string()));
    for id in mailbox_ids {
        params.push(Box::new(id.clone()));
    }
    let param_refs: Vec<&dyn rusqlite::types::ToSql> = params.iter().map(|p| p.as_ref()).collect();

    // Cascade: junction rows → orphaned messages/attachments → folders

    // Remove junction rows for these mailboxes
    let sql = format!(
        "DELETE FROM mailbox_coverage WHERE account_id = ?1 AND mailbox_id IN ({placeholders})"
    );
    tx.execute(&sql, param_refs.as_slice())
        .map_err(sqlite("Cache coverage cascade error"))?;
    let sql = format!(
        "DELETE FROM message_mailboxes WHERE account_id = ?1 AND mailbox_id IN ({placeholders})"
    );
    tx.execute(&sql, param_refs.as_slice())
        .map_err(sqlite("Cache junction cascade error"))?;

    // Remove orphaned messages (no remaining mailbox associations)
    tx.execute(
        "DELETE FROM attachments WHERE account_id = ?1 AND email_id NOT IN (
            SELECT email_id FROM message_mailboxes WHERE account_id = ?1
        )",
        [account_id],
    )
    .map_err(sqlite("Cache cascade error"))?;
    tx.execute(
        "DELETE FROM messages WHERE account_id = ?1 AND email_id NOT IN (
            SELECT email_id FROM message_mailboxes WHERE account_id = ?1
        )",
        [account_id],
    )
    .map_err(sqlite("Cache cascade error"))?;

    let sql =
        format!("DELETE FROM folders WHERE account_id = ?1 AND mailbox_id IN ({placeholders})");
    tx.execute(&sql, param_refs.as_slice())
        .map_err(sqlite("Cache delete error"))?;

    tx.commit().map_err(sqlite("Cache commit error"))?;
    Ok(())
}

pub(super) fn do_load_folders(
    conn: &Connection,
    account_id: &str,
) -> Result<Vec<Folder>, CacheError> {
    let mut stmt = conn
        .prepare(
            "SELECT path, name, mailbox_id, role, sort_order, unread_count, total_count, parent_id, rights FROM folders
             WHERE account_id = ?1",
        )
        .map_err(sqlite("Cache prepare error"))?;

    let rows = stmt
        .query_map([account_id], |row| {
            Ok(Folder {
                path: row.get("path")?,
                name: row.get("name")?,
                mailbox_id: row.get("mailbox_id")?,
                role: row.get("role")?,
                sort_order: row.get("sort_order")?,
                unread_count: row.get("unread_count")?,
                total_count: row.get("total_count")?,
                parent_id: row.get("parent_id")?,
                rights: MailboxRights::from_bits(row.get("rights")?),
            })
        })
        .map_err(sqlite("Cache query error"))?;

    let mut folders = Vec::new();
    for row in rows {
        folders.push(row.map_err(sqlite("Cache row error"))?);
    }

    // The same tree order as a live fetch.
    Ok(crate::engine::mailbox::sort_folders(folders))
}

pub(super) fn do_remove_account(conn: &Connection, account_id: &str) -> Result<(), CacheError> {
    let tx = conn
        .unchecked_transaction()
        .map_err(sqlite("Cache tx error"))?;
    // Children before parents; a draft's attachments cascade.
    for table in [
        "mailbox_coverage",
        "message_mailboxes",
        "attachments",
        "messages",
        "folders",
        "sync_state",
        "masked_emails",
        "contact_addresses",
        "contact_books",
        "drafts.draft",
        "drafts.sent_from",
    ] {
        tx.execute(
            &format!("DELETE FROM {table} WHERE account_id = ?1"),
            [account_id],
        )
        .map_err(sqlite("Account cleanup error"))?;
    }

    tx.commit().map_err(sqlite("Cache commit error"))?;
    Ok(())
}

pub(super) fn do_get_state(
    conn: &Connection,
    account_id: &str,
    resource: &str,
) -> Result<Option<String>, CacheError> {
    match conn.query_row(
        "SELECT state FROM sync_state WHERE account_id = ?1 AND resource = ?2",
        rusqlite::params![account_id, resource],
        |row| row.get("state"),
    ) {
        Ok(state) => Ok(Some(state)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(sqlite("get_state error")(e)),
    }
}

pub(super) fn do_set_state(
    conn: &Connection,
    account_id: &str,
    resource: &str,
    state: &str,
) -> Result<(), CacheError> {
    conn.execute(
        "INSERT INTO sync_state (account_id, resource, state) VALUES (?1, ?2, ?3)
         ON CONFLICT(account_id, resource) DO UPDATE SET state = excluded.state",
        rusqlite::params![account_id, resource, state],
    )
    .map_err(sqlite("set_state error"))?;
    Ok(())
}

#[cfg(test)]
#[path = "folder_queries_tests.rs"]
mod tests;
