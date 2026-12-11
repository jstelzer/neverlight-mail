use super::error::{CacheError, sqlite};
use rusqlite::Connection;

use super::flags::{flags_from_u8, flags_to_u8};
use crate::models::MessageSummary;

/// Shared row-to-struct mapping for both `do_load_messages` and `do_search`.
///
/// Expects columns in this order:
///   0: email_id, 1: subject, 2: sender, 3: date, 4: timestamp,
///   5: is_read, 6: is_starred, 7: has_attachments, 8: thread_id,
///   9: flags_server, 10: flags_local, 11: pending_op, 12: context_mailbox_id,
///   13: message_id, 14: in_reply_to, 15: reply_to, 16: recipient,
///   17: account_id, 18: cc, 19: mailbox_ids (GROUP_CONCAT)
pub(super) fn row_to_summary(row: &rusqlite::Row<'_>) -> rusqlite::Result<MessageSummary> {
    let flags_server: i32 = row.get::<_, Option<i32>>(9)?.unwrap_or(0);
    let flags_local: i32 = row.get::<_, Option<i32>>(10)?.unwrap_or(0);
    let pending_op: Option<String> = row.get(11)?;

    // Dual-truth: if pending_op is set, use flags_local; otherwise flags_server
    let effective_flags = if pending_op.is_some() {
        flags_local as u8
    } else {
        flags_server as u8
    };
    let (is_read, is_starred) = flags_from_u8(effective_flags);

    let context_mailbox_id: String = row.get::<_, Option<String>>(12)?.unwrap_or_default();
    let mailbox_ids_csv: Option<String> = row.get(19)?;
    let mailbox_ids: Vec<String> = mailbox_ids_csv
        .map(|csv| csv.split(',').map(|s| s.to_string()).collect())
        .unwrap_or_else(|| {
            // Fallback: if no junction data, use context_mailbox_id
            if context_mailbox_id.is_empty() {
                Vec::new()
            } else {
                vec![context_mailbox_id.clone()]
            }
        });

    Ok(MessageSummary {
        account_id: row.get(17)?,
        email_id: row.get(0)?,
        subject: row.get(1)?,
        from: row.get(2)?,
        to: row.get::<_, Option<String>>(16)?.unwrap_or_default(),
        cc: row.get::<_, Option<String>>(18)?.unwrap_or_default(),
        date: row.get(3)?,
        timestamp: row.get(4)?,
        is_read,
        is_starred,
        has_attachments: row.get::<_, i32>(7)? != 0,
        thread_id: row.get(8)?,
        mailbox_ids,
        context_mailbox_id,
        message_id: row.get::<_, Option<String>>(13)?.unwrap_or_default(),
        in_reply_to: row.get(14)?,
        reply_to: row.get(15)?,
    })
}

/// Inner save-messages logic that operates on an existing transaction.
/// Used by `do_save_messages` and the delta and thread-page saves.
pub(super) fn save_messages_in_tx(
    tx: &rusqlite::Transaction<'_>,
    account_id: &str,
    mailbox_id: &str,
    messages: &[MessageSummary],
) -> Result<(), CacheError> {
    // Upsert: insert new messages or update existing ones.
    // Messages with a pending_op get server-side fields updated but keep their
    // local flags and pending_op intact. All other messages get a full upsert
    // that preserves cached body data (body_rendered, body_markdown).
    let mut upsert_stmt = tx
        .prepare(
            "INSERT INTO messages
             (account_id, email_id, mailbox_id, subject, sender, date, timestamp,
              is_read, is_starred, has_attachments, thread_id, flags_server, flags_local,
              message_id, in_reply_to, reply_to, recipient, cc)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)
             ON CONFLICT(account_id, email_id) DO UPDATE SET
                 mailbox_id = excluded.mailbox_id,
                 subject = excluded.subject,
                 sender = excluded.sender,
                 date = excluded.date,
                 timestamp = excluded.timestamp,
                 has_attachments = excluded.has_attachments,
                 thread_id = excluded.thread_id,
                 message_id = excluded.message_id,
                 in_reply_to = excluded.in_reply_to,
                 reply_to = excluded.reply_to,
                 recipient = excluded.recipient, cc = excluded.cc,
                 -- Only update flags when no pending op is in flight
                 flags_server = CASE WHEN messages.pending_op IS NOT NULL
                     THEN messages.flags_server ELSE excluded.flags_server END,
                 flags_local = CASE WHEN messages.pending_op IS NOT NULL
                     THEN messages.flags_local ELSE excluded.flags_local END,
                 is_read = CASE WHEN messages.pending_op IS NOT NULL
                     THEN messages.is_read ELSE excluded.is_read END,
                 is_starred = CASE WHEN messages.pending_op IS NOT NULL
                     THEN messages.is_starred ELSE excluded.is_starred END",
        )
        .map_err(sqlite("Cache prepare error"))?;

    // Prepared statements for junction table sync
    let mut delete_mbox_stmt = tx
        .prepare("DELETE FROM message_mailboxes WHERE account_id = ?1 AND email_id = ?2")
        .map_err(sqlite("Cache prepare error"))?;
    let mut insert_mbox_stmt = tx
        .prepare(
            "INSERT OR IGNORE INTO message_mailboxes (account_id, email_id, mailbox_id)
             VALUES (?1, ?2, ?3)",
        )
        .map_err(sqlite("Cache prepare error"))?;

    for m in messages {
        let server_flags = flags_to_u8(m.is_read, m.is_starred);

        upsert_stmt
            .execute(rusqlite::params![
                account_id,
                m.email_id,
                mailbox_id,
                m.subject,
                m.from,
                m.date,
                m.timestamp,
                m.is_read as i32,
                m.is_starred as i32,
                m.has_attachments as i32,
                m.thread_id,
                server_flags as i32,
                server_flags as i32,
                m.message_id,
                m.in_reply_to,
                m.reply_to,
                m.to,
                m.cc,
            ])
            .map_err(sqlite("Cache upsert error"))?;

        // Sync junction table: replace all mailbox associations
        delete_mbox_stmt
            .execute(rusqlite::params![account_id, m.email_id])
            .map_err(sqlite("Cache mbox delete error"))?;

        if m.mailbox_ids.is_empty() {
            // Fallback: use the mailbox_id parameter (legacy callers)
            insert_mbox_stmt
                .execute(rusqlite::params![account_id, m.email_id, mailbox_id])
                .map_err(sqlite("Cache mbox insert error"))?;
        } else {
            for mid in &m.mailbox_ids {
                insert_mbox_stmt
                    .execute(rusqlite::params![account_id, m.email_id, mid])
                    .map_err(sqlite("Cache mbox insert error"))?;
            }
        }
    }
    drop(upsert_stmt);
    drop(delete_mbox_stmt);
    drop(insert_mbox_stmt);
    Ok(())
}

/// Save messages grouped by `context_mailbox_id`, so the legacy
/// `messages.mailbox_id` column names a mailbox each email is actually in.
/// Membership comes from each message's `mailbox_ids`.
pub(super) fn save_by_context_in_tx(
    tx: &rusqlite::Transaction<'_>,
    account_id: &str,
    messages: &[MessageSummary],
) -> Result<(), CacheError> {
    let mut groups: std::collections::BTreeMap<&str, Vec<MessageSummary>> =
        std::collections::BTreeMap::new();
    for m in messages {
        groups
            .entry(m.context_mailbox_id.as_str())
            .or_default()
            .push(m.clone());
    }
    for (context_mailbox_id, group) in &groups {
        save_messages_in_tx(tx, account_id, context_mailbox_id, group)?;
    }
    Ok(())
}

/// Set sync state within an existing transaction.
pub(super) fn set_state_in_tx(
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

pub(super) fn do_save_messages(
    conn: &Connection,
    account_id: &str,
    mailbox_id: &str,
    messages: &[MessageSummary],
) -> Result<(), CacheError> {
    let tx = conn
        .unchecked_transaction()
        .map_err(sqlite("Cache tx error"))?;
    save_messages_in_tx(&tx, account_id, mailbox_id, messages)?;
    tx.commit().map_err(sqlite("Cache commit error"))?;
    Ok(())
}

/// Atomic: remove destroyed emails + save created/updated + set state.
/// Which of `email_ids` are cached for `account_id`.
pub(super) fn do_cached_email_ids(
    conn: &Connection,
    account_id: &str,
    email_ids: &[String],
) -> Result<Vec<String>, CacheError> {
    let mut stmt = conn
        .prepare_cached("SELECT 1 FROM messages WHERE account_id = ?1 AND email_id = ?2")
        .map_err(sqlite("cached_email_ids prepare error"))?;
    let mut cached = Vec::new();
    for id in email_ids {
        let found = stmt
            .exists(rusqlite::params![account_id, id])
            .map_err(sqlite("cached_email_ids query error"))?;
        if found {
            cached.push(id.clone());
        }
    }
    Ok(cached)
}

pub(super) fn do_delta_email_batch(
    conn: &Connection,
    account_id: &str,
    remove_ids: &[String],
    save_groups: &[(String, Vec<MessageSummary>)],
    resource: &str,
    state: &str,
) -> Result<(), CacheError> {
    let tx = conn
        .unchecked_transaction()
        .map_err(sqlite("Cache tx error"))?;

    // Remove destroyed emails
    for id in remove_ids {
        tx.execute(
            "DELETE FROM attachments WHERE account_id = ?1 AND email_id = ?2",
            rusqlite::params![account_id, id],
        )
        .map_err(sqlite("Cache attachment cascade error"))?;
        tx.execute(
            "DELETE FROM message_mailboxes WHERE account_id = ?1 AND email_id = ?2",
            rusqlite::params![account_id, id],
        )
        .map_err(sqlite("Cache junction cascade error"))?;
        tx.execute(
            "DELETE FROM messages WHERE account_id = ?1 AND email_id = ?2",
            rusqlite::params![account_id, id],
        )
        .map_err(sqlite("Cache remove_message error"))?;
    }

    // Save each group of messages
    for (mailbox_id, messages) in save_groups {
        save_messages_in_tx(&tx, account_id, mailbox_id, messages)?;
    }

    // Set state
    set_state_in_tx(&tx, account_id, resource, state)?;

    tx.commit().map_err(sqlite("Cache commit error"))?;
    Ok(())
}

#[cfg(test)]
pub(super) fn do_load_messages(
    conn: &Connection,
    account_id: &str,
    mailbox_id: &str,
    limit: u32,
    offset: u32,
) -> Result<Vec<MessageSummary>, CacheError> {
    let mut stmt = conn
        .prepare(
            "SELECT m.email_id, m.subject, m.sender, m.date, m.timestamp,
                    m.is_read, m.is_starred, m.has_attachments, m.thread_id,
                    m.flags_server, m.flags_local, m.pending_op, ?1 AS context_mailbox_id,
                    m.message_id, m.in_reply_to, m.reply_to, m.recipient,
                    m.account_id, m.cc,
                    (SELECT GROUP_CONCAT(mm2.mailbox_id) FROM message_mailboxes mm2
                     WHERE mm2.account_id = m.account_id AND mm2.email_id = m.email_id) AS mailbox_ids
             FROM messages m
             JOIN message_mailboxes mm ON mm.account_id = m.account_id AND mm.email_id = m.email_id
             WHERE mm.mailbox_id = ?1 AND m.account_id = ?4
             GROUP BY m.account_id, m.email_id
             ORDER BY
                 MAX(m.timestamp) OVER (
                     PARTITION BY COALESCE(m.thread_id, m.email_id)
                 ) DESC,
                 COALESCE(m.thread_id, m.email_id),
                 m.timestamp ASC
             LIMIT ?2 OFFSET ?3",
        )
        .map_err(sqlite("Cache prepare error"))?;

    let rows = stmt
        .query_map(
            rusqlite::params![mailbox_id, limit, offset, account_id],
            row_to_summary,
        )
        .map_err(sqlite("Cache query error"))?;

    let mut messages = Vec::new();
    for row in rows {
        messages.push(row.map_err(sqlite("Cache row error"))?);
    }
    Ok(messages)
}

pub(super) fn do_remove_message(
    conn: &Connection,
    account_id: &str,
    email_id: &str,
) -> Result<(), CacheError> {
    conn.execute(
        "DELETE FROM attachments WHERE account_id = ?1 AND email_id = ?2",
        rusqlite::params![account_id, email_id],
    )
    .map_err(sqlite("Cache attachment cascade error"))?;

    conn.execute(
        "DELETE FROM messages WHERE account_id = ?1 AND email_id = ?2",
        rusqlite::params![account_id, email_id],
    )
    .map_err(sqlite("Cache remove_message error"))?;
    Ok(())
}

#[cfg(test)]
#[path = "message_queries_tests.rs"]
mod tests;
