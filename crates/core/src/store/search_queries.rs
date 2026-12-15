use super::error::{CacheError, sqlite};
use super::folder_queries::do_load_folders;
use super::search_filter::local_filter;
use rusqlite::Connection;

use super::message_queries::row_to_summary;
use crate::engine::models::MessageSummary;
use crate::engine::search::SearchQuery;

/// The account's cached messages `query` finds (#222's language), newest
/// first, at most 200.
pub(super) fn do_search(
    conn: &Connection,
    account_id: &str,
    query: &str,
) -> Result<Vec<MessageSummary>, CacheError> {
    let query = SearchQuery::parse(query);
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let folders = do_load_folders(conn, account_id)?;
    let filter = local_filter(&query, &folders)?;

    let mut stmt = conn
        .prepare(&format!(
            "SELECT m.email_id, m.subject, m.sender, m.date, m.timestamp,
                    m.is_read, m.is_starred, m.has_attachments, m.thread_id,
                    m.flags_server, m.flags_local, m.pending_op,
                    m.message_id, m.in_reply_to, m.reply_to, m.recipient,
                    m.account_id, m.cc,
                    (SELECT GROUP_CONCAT(mm.mailbox_id) FROM message_mailboxes mm
                     WHERE mm.account_id = m.account_id AND mm.email_id = m.email_id) AS mailbox_ids
             FROM messages m
             WHERE m.account_id = ? AND {}
             ORDER BY m.timestamp DESC
             LIMIT 200",
            filter.sql
        ))
        .map_err(sqlite("Search prepare error"))?;

    let params =
        std::iter::once(rusqlite::types::Value::Text(account_id.to_string())).chain(filter.params);
    let rows = stmt
        .query_map(rusqlite::params_from_iter(params), row_to_summary)
        .map_err(sqlite("Search query error"))?;

    let mut results = Vec::new();
    for row in rows {
        results.push(row.map_err(sqlite("Search row error"))?);
    }
    Ok(results)
}

#[cfg(test)]
#[path = "search_queries_tests.rs"]
mod tests;
