//! A thread's cached emails, in any mailbox, and which of them count toward
//! the conversation seen from a mailbox.

use std::collections::HashSet;

use rusqlite::Connection;

use crate::engine::models::MessageSummary;
use crate::engine::store::error::{CacheError, sqlite};
use crate::engine::store::message_queries::row_to_summary;

/// One cached email of a thread, with its relation to the viewed mailbox.
pub(super) struct ThreadMember {
    pub(super) summary: MessageSummary,
    pub(super) thread_key: String,
    pub(super) in_view: bool,
}

/// Every cached email of the given threads, in any mailbox, newest first.
pub(super) fn load_members(
    conn: &Connection,
    account_id: &str,
    mailbox_id: &str,
    thread_keys: &[String],
) -> Result<Vec<ThreadMember>, CacheError> {
    if thread_keys.is_empty() {
        return Ok(Vec::new());
    }

    let placeholders: Vec<String> = (0..thread_keys.len())
        .map(|i| format!("?{}", i + 3))
        .collect();
    let in_clause = placeholders.join(", ");

    // Two indexed lookups (thread keys; thread-less emails by id), not one
    // OR, which SQLite answers by scanning the account's emails (#142).
    // `row_to_summary`'s columns, then thread_key and in_view (#159: read
    // by name).
    let sql = format!(
        "SELECT m.email_id, m.subject, m.sender, m.date, m.timestamp,
                m.is_read, m.is_starred, m.has_attachments, m.thread_id,
                m.flags_server, m.flags_local, m.pending_op,
                m.message_id, m.in_reply_to, m.reply_to, m.recipient,
                m.account_id, m.cc,
                (SELECT GROUP_CONCAT(mm.mailbox_id) FROM message_mailboxes mm
                 WHERE mm.account_id = m.account_id AND mm.email_id = m.email_id) AS mailbox_ids,
                COALESCE(m.thread_id, m.email_id) AS thread_key,
                v.email_id IS NOT NULL AS in_view
         FROM messages m
         LEFT JOIN message_mailboxes v
             ON v.account_id = m.account_id AND v.email_id = m.email_id AND v.mailbox_id = ?2
         WHERE m.rowid IN (
             SELECT rowid FROM messages WHERE account_id = ?1 AND thread_id IN ({in_clause})
             UNION ALL
             SELECT rowid FROM messages
             WHERE account_id = ?1 AND thread_id IS NULL AND email_id IN ({in_clause}))
         ORDER BY m.timestamp DESC, m.email_id ASC"
    );

    let mut stmt = conn
        .prepare(&sql)
        .map_err(sqlite("load_threads members prepare error"))?;

    let mut params: Vec<&dyn rusqlite::types::ToSql> = vec![&account_id, &mailbox_id];
    for key in thread_keys {
        params.push(key);
    }

    let rows = stmt
        .query_map(&*params, |row| {
            Ok(ThreadMember {
                summary: row_to_summary(row)?,
                thread_key: row.get("thread_key")?,
                in_view: row.get("in_view")?,
            })
        })
        .map_err(sqlite("load_threads members query error"))?;

    rows.collect::<Result<Vec<_>, _>>()
        .map_err(sqlite("load_threads members row error"))
}

/// Trash and Junk mailboxes, whose emails don't count toward a conversation,
/// unless the viewed mailbox is one of them.
pub(super) fn excluded_mailboxes(
    conn: &Connection,
    account_id: &str,
    viewed_mailbox_id: &str,
) -> Result<HashSet<String>, CacheError> {
    let mut stmt = conn
        .prepare(
            "SELECT mailbox_id FROM folders
             WHERE account_id = ?1 AND role IN ('trash', 'junk')",
        )
        .map_err(sqlite("excluded_mailboxes prepare error"))?;
    let ids = stmt
        .query_map([account_id], |row| row.get::<_, String>("mailbox_id"))
        .map_err(sqlite("excluded_mailboxes query error"))?
        .collect::<Result<HashSet<_>, _>>()
        .map_err(sqlite("excluded_mailboxes row error"))?;

    if ids.contains(viewed_mailbox_id) {
        return Ok(HashSet::new());
    }
    Ok(ids)
}

/// Whether an email belongs in the conversation as shown from the viewed
/// mailbox: it is in the view, or in some mailbox other than Trash/Junk.
/// Emails with no known membership (cleared by a coverage reset) are left out.
pub(super) fn counts_toward_conversation(
    member: &ThreadMember,
    excluded: &HashSet<String>,
) -> bool {
    !member.summary.mailbox_ids.is_empty()
        && (member.in_view
            || member
                .summary
                .mailbox_ids
                .iter()
                .any(|mb| !excluded.contains(mb)))
}
