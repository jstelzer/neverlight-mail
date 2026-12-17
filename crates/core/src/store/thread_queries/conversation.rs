//! One thread's conversation: its cached emails for the conversation view,
//! and saving the thread as the server reports it.

use std::collections::HashSet;

use rusqlite::Connection;

use super::members::{counts_toward_conversation, excluded_mailboxes, load_members};
use crate::engine::models::MessageSummary;
use crate::engine::store::error::{CacheError, sqlite};
use crate::engine::store::message_queries::save_messages_in_tx;
use crate::engine::store::state_base::{Saved, StateBase, check};

/// A thread's cached emails for the conversation view, oldest first. Trash
/// and Junk are left out unless the viewed mailbox is one of them.
pub(in crate::engine::store) fn do_load_conversation(
    conn: &Connection,
    account_id: &str,
    thread_id: &str,
    viewed_mailbox_id: &str,
) -> Result<Vec<MessageSummary>, CacheError> {
    let members = load_members(
        conn,
        account_id,
        viewed_mailbox_id,
        &[thread_id.to_string()],
    )?;
    let excluded = excluded_mailboxes(conn, account_id, viewed_mailbox_id)?;
    let mut messages: Vec<MessageSummary> = members
        .into_iter()
        .filter(|m| counts_toward_conversation(m, &excluded))
        .map(|m| m.summary)
        .collect();
    messages.reverse();
    Ok(messages)
}

/// Atomic: save a thread's emails as the server reported them, and remove
/// cached emails of the thread the server no longer has.
pub(in crate::engine::store) fn do_save_conversation(
    conn: &Connection,
    account_id: &str,
    thread_id: &str,
    messages: &[MessageSummary],
    base: &StateBase,
) -> Result<Saved, CacheError> {
    let tx = conn
        .unchecked_transaction()
        .map_err(sqlite("Cache tx error"))?;
    let Some(current) = check(&tx, account_id, "Email", base)? else {
        return Ok(Saved::Stale);
    };

    save_messages_in_tx(&current, account_id, messages)?;

    let live: HashSet<&str> = messages.iter().map(|m| m.email_id.as_str()).collect();
    let cached: Vec<String> = {
        let mut stmt = tx
            .prepare("SELECT email_id FROM messages WHERE account_id = ?1 AND thread_id = ?2")
            .map_err(sqlite("save_conversation prepare error"))?;
        let rows = stmt
            .query_map(rusqlite::params![account_id, thread_id], |row| {
                row.get::<_, String>("email_id")
            })
            .map_err(sqlite("save_conversation query error"))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(sqlite("save_conversation row error"))?
    };

    for ghost in cached.iter().filter(|id| !live.contains(id.as_str())) {
        for sql in [
            "DELETE FROM attachments WHERE account_id = ?1 AND email_id = ?2",
            "DELETE FROM message_mailboxes WHERE account_id = ?1 AND email_id = ?2",
            "DELETE FROM messages WHERE account_id = ?1 AND email_id = ?2",
        ] {
            tx.execute(sql, rusqlite::params![account_id, ghost])
                .map_err(sqlite("save_conversation remove error"))?;
        }
    }

    tx.commit().map_err(sqlite("Cache commit error"))?;
    Ok(Saved::Written)
}

#[cfg(test)]
#[path = "conversation_tests.rs"]
mod tests;
