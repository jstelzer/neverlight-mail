use super::error::{CacheError, sqlite};
use rusqlite::Connection;

use super::flags::{flags_from_u8, flags_to_u8};
use super::state_base::{Current, Saved, StateBase, check, set_state};
use crate::engine::models::MessageSummary;

/// Shared row-to-struct mapping for `do_load_messages`, `do_search` and
/// the thread members query.
///
/// Reads columns by name (#159), in any order: email_id, subject, sender,
/// date, timestamp, has_attachments, thread_id, flags_server, flags_local,
/// pending_op, message_id, in_reply_to, reply_to, recipient, account_id,
/// cc, and mailbox_ids (a GROUP_CONCAT, aliased).
///
/// `mailbox_ids` is sorted, and empty when the email's membership is
/// unknown (cleared by a coverage reset or a removed folder).
pub(super) fn row_to_summary(row: &rusqlite::Row<'_>) -> rusqlite::Result<MessageSummary> {
    let flags_server: i32 = row.get::<_, Option<i32>>("flags_server")?.unwrap_or(0);
    let flags_local: i32 = row.get::<_, Option<i32>>("flags_local")?.unwrap_or(0);
    let pending_op: Option<String> = row.get("pending_op")?;

    // Dual-truth: if pending_op is set, use flags_local; otherwise flags_server
    let effective_flags = if pending_op.is_some() {
        flags_local as u8
    } else {
        flags_server as u8
    };
    let (is_read, is_starred) = flags_from_u8(effective_flags);

    let mailbox_ids_csv: Option<String> = row.get("mailbox_ids")?;
    let mut mailbox_ids: Vec<String> = mailbox_ids_csv
        .map(|csv| csv.split(',').map(|s| s.to_string()).collect())
        .unwrap_or_default();
    mailbox_ids.sort();

    Ok(MessageSummary {
        account_id: row.get("account_id")?,
        email_id: row.get("email_id")?,
        subject: row.get("subject")?,
        from: row.get("sender")?,
        to: row
            .get::<_, Option<String>>("recipient")?
            .unwrap_or_default(),
        cc: row.get::<_, Option<String>>("cc")?.unwrap_or_default(),
        date: row.get("date")?,
        timestamp: row.get("timestamp")?,
        is_read,
        is_starred,
        has_attachments: row.get::<_, i32>("has_attachments")? != 0,
        thread_id: row.get("thread_id")?,
        mailbox_ids,
        message_id: row
            .get::<_, Option<String>>("message_id")?
            .unwrap_or_default(),
        in_reply_to: row.get("in_reply_to")?,
        reply_to: row.get("reply_to")?,
    })
}

/// Save the server's emails in a checked transaction (#279): the delta,
/// thread-page and conversation saves, and the test-only `do_save_messages`.
pub(super) fn save_messages_in_tx(
    current: &Current<'_>,
    account_id: &str,
    messages: &[MessageSummary],
) -> Result<(), CacheError> {
    let tx = current.tx();
    // Upsert: insert new messages or update existing ones, keeping cached
    // body data (body_rendered, body_markdown). A message with a pending_op
    // keeps its local flags and pending_op, but flags_server is always the
    // server's: this save moves the Email state past these flags, so no
    // later sync brings them again, and the pending change settles to them
    // (#294, tla/Flags.tla).
    let mut upsert_stmt = tx
        .prepare(
            "INSERT INTO messages
             (account_id, email_id, subject, sender, date, timestamp,
              is_read, is_starred, has_attachments, thread_id, flags_server, flags_local,
              message_id, in_reply_to, reply_to, recipient, cc)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)
             ON CONFLICT(account_id, email_id) DO UPDATE SET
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
                 -- Under a pending op the row shows its local flags
                 flags_server = excluded.flags_server,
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

        // An email with no mailbox_ids is cached with unknown membership.
        for mid in &m.mailbox_ids {
            insert_mbox_stmt
                .execute(rusqlite::params![account_id, m.email_id, mid])
                .map_err(sqlite("Cache mbox insert error"))?;
        }
    }
    drop(upsert_stmt);
    drop(delete_mbox_stmt);
    drop(insert_mbox_stmt);
    Ok(())
}

#[cfg(any(test, feature = "server-tests"))]
pub(super) fn do_save_messages(
    conn: &Connection,
    account_id: &str,
    messages: &[MessageSummary],
) -> Result<(), CacheError> {
    let tx = conn
        .unchecked_transaction()
        .map_err(sqlite("Cache tx error"))?;
    save_messages_in_tx(&Current::unchecked(&tx, "Email"), account_id, messages)?;
    tx.commit().map_err(sqlite("Cache commit error"))?;
    Ok(())
}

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

/// Advance the cursor, messages and sorting work in one transaction.
pub(super) fn do_delta_email_batch(
    conn: &Connection,
    account_id: &str,
    remove_ids: &[String],
    messages: &[MessageSummary],
    since: &StateBase,
    state: &str,
    created: super::BatchCreated,
) -> Result<super::BatchSaved, CacheError> {
    let tx = conn
        .unchecked_transaction()
        .map_err(sqlite("Cache tx error"))?;
    // Another sync moved the state since this batch's sinceState (#269).
    let Some(current) = check(&tx, account_id, "Email", since)? else {
        return Ok(super::BatchSaved::Stale);
    };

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

    save_messages_in_tx(&current, account_id, messages)?;

    set_state(&current, account_id, state)?;

    let saved = super::pending_sort::save(&current, account_id, remove_ids, created)?;
    tx.commit().map_err(sqlite("Cache commit error"))?;
    Ok(saved)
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
                    m.flags_server, m.flags_local, m.pending_op,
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

/// Remove an email this client moved, once the server confirmed it (#305,
/// `tla/Moves.tla`): the next sync brings it back in its new folder. Only
/// if the Email state is still `base`, the one read before the move: a sync
/// since may have saved the email where it is now and moved the state past
/// the move, and nothing would bring back a row removed after that.
pub(super) fn do_remove_message(
    conn: &Connection,
    account_id: &str,
    email_id: &str,
    base: &StateBase,
) -> Result<Saved, CacheError> {
    let tx = conn
        .unchecked_transaction()
        .map_err(sqlite("Cache tx error"))?;
    let Some(current) = check(&tx, account_id, "Email", base)? else {
        return Ok(Saved::Stale);
    };
    current
        .tx()
        .execute(
            "DELETE FROM attachments WHERE account_id = ?1 AND email_id = ?2",
            rusqlite::params![account_id, email_id],
        )
        .map_err(sqlite("Cache attachment cascade error"))?;
    current
        .tx()
        .execute(
            "DELETE FROM messages WHERE account_id = ?1 AND email_id = ?2",
            rusqlite::params![account_id, email_id],
        )
        .map_err(sqlite("Cache remove_message error"))?;
    tx.commit().map_err(sqlite("Cache commit error"))?;
    Ok(Saved::Written)
}

#[cfg(test)]
#[path = "message_queries_tests.rs"]
mod tests;
