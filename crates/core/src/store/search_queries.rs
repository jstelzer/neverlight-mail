use super::error::{CacheError, sqlite};
use super::folder_queries::do_load_folders;
use super::search_filter::local_filter;
use super::search_index::RANK;
use rusqlite::Connection;
use rusqlite::types::Value as SqlValue;

use super::message_queries::row_to_summary;
use crate::engine::models::MessageSummary;
use crate::engine::search::{SearchOrder, SearchQuery};

/// The account's cached messages `query` finds (#222's language), at most
/// 200, in `order`.
pub(super) fn do_search(
    conn: &Connection,
    account_id: &str,
    query: &str,
    order: SearchOrder,
) -> Result<Vec<MessageSummary>, CacheError> {
    let query = SearchQuery::parse(query);
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let folders = do_load_folders(conn, account_id)?;
    let filter = local_filter(&query, &folders)?;

    // The rows the text matches; scored only when they're ranked, as bm25
    // costs more than the match.
    let (hits, order) = match (&filter.matched, order) {
        (Some(_), SearchOrder::Relevance) => (
            format!(
                "JOIN (SELECT rowid, {RANK} AS score FROM message_fts
                       WHERE message_fts MATCH ?) hit ON hit.rowid = m.rowid"
            ),
            "hit.score, m.timestamp DESC",
        ),
        (Some(_), SearchOrder::Newest | SearchOrder::Oldest) => (
            "JOIN (SELECT rowid FROM message_fts WHERE message_fts MATCH ?) hit
                 ON hit.rowid = m.rowid"
                .to_string(),
            by_date(order),
        ),
        (None, _) => (String::new(), by_date(order)),
    };
    let rest = match filter.sql.as_str() {
        "" => String::new(),
        sql => format!("AND {sql}"),
    };
    let mut stmt = conn
        .prepare(&format!(
            "SELECT m.email_id, m.subject, m.sender, m.date, m.timestamp,
                    m.is_read, m.is_starred, m.has_attachments, m.thread_id,
                    m.flags_server, m.flags_local, m.pending_op,
                    m.message_id, m.in_reply_to, m.reply_to, m.recipient,
                    m.account_id, m.cc,
                    (SELECT GROUP_CONCAT(mm.mailbox_id) FROM message_mailboxes mm
                     WHERE mm.account_id = m.account_id AND mm.email_id = m.email_id) AS mailbox_ids
             FROM messages m {hits}
             WHERE m.account_id = ? {rest}
             ORDER BY {order}
             LIMIT 200"
        ))
        .map_err(sqlite("Search prepare error"))?;

    // In the order the statement reads them: the match, the account, the rest.
    let params = filter
        .matched
        .map(SqlValue::Text)
        .into_iter()
        .chain(std::iter::once(SqlValue::Text(account_id.to_string())))
        .chain(filter.params);
    let rows = stmt
        .query_map(rusqlite::params_from_iter(params), row_to_summary)
        .map_err(sqlite("Search query error"))?;

    let mut results = Vec::new();
    for row in rows {
        results.push(row.map_err(sqlite("Search row error"))?);
    }
    Ok(results)
}

/// `ORDER BY` for a date order; with nothing to rank, `Relevance` is newest
/// first.
fn by_date(order: SearchOrder) -> &'static str {
    match order {
        SearchOrder::Oldest => "m.timestamp ASC",
        SearchOrder::Newest | SearchOrder::Relevance => "m.timestamp DESC",
    }
}

#[cfg(test)]
#[path = "search_queries_tests.rs"]
mod tests;
