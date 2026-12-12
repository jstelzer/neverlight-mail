//! Thread list for a mailbox: one row per thread, keyset-paged.
//!
//! Threads sort by their newest in-mailbox email (`latest_ts` DESC), ties by
//! `thread_id` ASC. A page continues strictly after its cursor, so new mail
//! at the head never shifts later pages and no thread is split across pages.
//! A thread that gets new mail jumps above the cursor; frontends dedupe by
//! `thread_id` when applying a page.

use std::collections::{HashMap, HashSet};

use rusqlite::Connection;

use super::members::{ThreadMember, counts_toward_conversation, excluded_mailboxes, load_members};
use crate::engine::models::{
    CachedPageEnd, CachedThreadPage, Coverage, CoverageEnd, MessageSummary, ThreadCursor,
    ThreadEmail, ThreadSummary,
};
use crate::engine::store::coverage_queries::do_get_coverage;
use crate::engine::store::error::{CacheError, sqlite};

pub(in crate::engine::store) fn do_load_threads(
    conn: &Connection,
    account_id: &str,
    mailbox_id: &str,
    after: Option<&ThreadCursor>,
    limit: u32,
) -> Result<CachedThreadPage, CacheError> {
    let coverage = do_get_coverage(conn, account_id, mailbox_id)?;

    // Below the coverage mark the cache may have holes; don't list past it
    // until the server has filled that range.
    let floor = match &coverage {
        Coverage::Covered {
            oldest: Some(mark),
            end: CoverageEnd::MoreOnServer,
        } => mark.received_at,
        _ => i64::MIN,
    };

    let page_keys = load_page_keys(conn, account_id, mailbox_id, floor, after, limit)?;
    let full_page = page_keys.len() == limit as usize;

    let members = load_members(conn, account_id, mailbox_id, &page_keys)?;
    let excluded = excluded_mailboxes(conn, account_id, mailbox_id)?;
    let threads = summarize(account_id, mailbox_id, &page_keys, members, &excluded);

    let end = match (&coverage, full_page, threads.last()) {
        (Coverage::Uncovered, _, _) => CachedPageEnd::NeedsFetch,
        (_, true, Some(last)) => CachedPageEnd::More(last.cursor()),
        (
            Coverage::Covered {
                end: CoverageEnd::MoreOnServer,
                ..
            },
            _,
            _,
        ) => CachedPageEnd::NeedsFetch,
        _ => CachedPageEnd::End,
    };

    Ok(CachedThreadPage { threads, end })
}

/// One thread's row in `mailbox_id`, keyed like a list row (thread_id, or
/// email_id for a thread-less email). `None` if no cached email of the
/// thread is in the mailbox.
pub(in crate::engine::store) fn do_load_thread_row(
    conn: &Connection,
    account_id: &str,
    mailbox_id: &str,
    thread_key: &str,
) -> Result<Option<ThreadSummary>, CacheError> {
    let keys = [thread_key.to_string()];
    let members = load_members(conn, account_id, mailbox_id, &keys)?;
    if !members.iter().any(|m| m.in_view) {
        return Ok(None);
    }
    let excluded = excluded_mailboxes(conn, account_id, mailbox_id)?;
    Ok(summarize(account_id, mailbox_id, &keys, members, &excluded).pop())
}

/// Thread keys (thread_id, or email_id for a thread-less email) on the page,
/// in list order.
fn load_page_keys(
    conn: &Connection,
    account_id: &str,
    mailbox_id: &str,
    floor: i64,
    after: Option<&ThreadCursor>,
    limit: u32,
) -> Result<Vec<String>, CacheError> {
    let mut stmt = conn
        .prepare(
            "SELECT tid FROM (
                 SELECT COALESCE(m.thread_id, m.email_id) AS tid, MAX(m.timestamp) AS latest_ts
                 FROM message_mailboxes mm
                 JOIN messages m ON m.account_id = mm.account_id AND m.email_id = mm.email_id
                 WHERE mm.account_id = ?1 AND mm.mailbox_id = ?2
                 GROUP BY tid
             )
             WHERE latest_ts >= ?3
               AND (?4 IS NULL OR latest_ts < ?4 OR (latest_ts = ?4 AND tid > ?5))
             ORDER BY latest_ts DESC, tid ASC
             LIMIT ?6",
        )
        .map_err(sqlite("load_threads prepare error"))?;

    let rows = stmt
        .query_map(
            rusqlite::params![
                account_id,
                mailbox_id,
                floor,
                after.map(|c| c.latest_ts),
                after.map(|c| c.thread_id.as_str()),
                limit,
            ],
            |row| row.get::<_, String>(0),
        )
        .map_err(sqlite("load_threads query error"))?;

    rows.collect::<Result<Vec<_>, _>>()
        .map_err(sqlite("load_threads row error"))
}

fn summarize(
    account_id: &str,
    mailbox_id: &str,
    page_keys: &[String],
    members: Vec<ThreadMember>,
    excluded: &HashSet<String>,
) -> Vec<ThreadSummary> {
    let mut by_thread: HashMap<String, Vec<ThreadMember>> = HashMap::new();
    for member in members {
        by_thread
            .entry(member.thread_key.clone())
            .or_default()
            .push(member);
    }

    let mut threads = Vec::with_capacity(page_keys.len());
    for key in page_keys {
        let Some(members) = by_thread.remove(key) else {
            log::warn!("load_threads: no members for listed thread {key}");
            continue;
        };
        let Some(summary) = summarize_thread(account_id, mailbox_id, key, &members, excluded)
        else {
            log::warn!("load_threads: thread {key} has no email in the viewed mailbox");
            continue;
        };
        threads.push(summary);
    }
    threads
}

/// `members` are newest first.
fn summarize_thread(
    account_id: &str,
    mailbox_id: &str,
    thread_key: &str,
    members: &[ThreadMember],
    excluded: &HashSet<String>,
) -> Option<ThreadSummary> {
    let latest = members.iter().find(|m| m.in_view)?.summary.clone();

    let counted: Vec<&MessageSummary> = members
        .iter()
        .filter(|m| counts_toward_conversation(m, excluded))
        .map(|m| &m.summary)
        .collect();

    let mut participants: Vec<String> = Vec::new();
    for m in &counted {
        if participants.len() == ThreadSummary::MAX_PARTICIPANTS {
            break;
        }
        if !m.from.is_empty() && !participants.contains(&m.from) {
            participants.push(m.from.clone());
        }
    }

    let mailbox_emails: Vec<ThreadEmail> = members
        .iter()
        .filter(|m| m.in_view)
        .map(|m| ThreadEmail {
            email_id: m.summary.email_id.clone(),
            is_read: m.summary.is_read,
            is_starred: m.summary.is_starred,
        })
        .collect();

    Some(ThreadSummary {
        account_id: account_id.to_string(),
        thread_id: thread_key.to_string(),
        mailbox_id: mailbox_id.to_string(),
        latest,
        message_count: counted.len() as u32,
        unread_count: mailbox_emails.iter().filter(|e| !e.is_read).count() as u32,
        is_starred: mailbox_emails.iter().any(|e| e.is_starred),
        has_attachments: counted.iter().any(|m| m.has_attachments),
        participants,
        mailbox_emails,
    })
}

#[cfg(test)]
#[path = "list_tests.rs"]
mod tests;
