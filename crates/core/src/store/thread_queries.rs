//! Thread list for a mailbox: one row per thread, keyset-paged.
//!
//! Threads sort by their newest in-mailbox email (`latest_ts` DESC), ties by
//! `thread_id` ASC. A page continues strictly after its cursor, so new mail
//! at the head never shifts later pages and no thread is split across pages.
//! A thread that gets new mail jumps above the cursor; frontends dedupe by
//! `thread_id` when applying a page.

use std::collections::{HashMap, HashSet};

use rusqlite::Connection;

use super::coverage_queries::do_get_coverage;
use super::message_queries::{row_to_summary, save_by_context_in_tx};
use crate::models::{
    CachedPageEnd, CachedThreadPage, Coverage, CoverageEnd, MessageSummary, ThreadCursor,
    ThreadEmail, ThreadSummary,
};

/// One cached email of a thread on the page, with its relation to the view.
struct ThreadMember {
    summary: MessageSummary,
    thread_key: String,
    in_view: bool,
    has_membership: bool,
}

pub(super) fn do_load_threads(
    conn: &Connection,
    account_id: &str,
    mailbox_id: &str,
    after: Option<&ThreadCursor>,
    limit: u32,
) -> Result<CachedThreadPage, String> {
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
    let threads = summarize(account_id, &page_keys, members, &excluded);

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
pub(super) fn do_load_thread_row(
    conn: &Connection,
    account_id: &str,
    mailbox_id: &str,
    thread_key: &str,
) -> Result<Option<ThreadSummary>, String> {
    let keys = [thread_key.to_string()];
    let members = load_members(conn, account_id, mailbox_id, &keys)?;
    if !members.iter().any(|m| m.in_view) {
        return Ok(None);
    }
    let excluded = excluded_mailboxes(conn, account_id, mailbox_id)?;
    Ok(summarize(account_id, &keys, members, &excluded).pop())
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
) -> Result<Vec<String>, String> {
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
        .map_err(|e| format!("load_threads prepare error: {e}"))?;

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
        .map_err(|e| format!("load_threads query error: {e}"))?;

    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("load_threads row error: {e}"))
}

/// Every cached email of the given threads, in any mailbox, newest first.
fn load_members(
    conn: &Connection,
    account_id: &str,
    mailbox_id: &str,
    thread_keys: &[String],
) -> Result<Vec<ThreadMember>, String> {
    if thread_keys.is_empty() {
        return Ok(Vec::new());
    }

    let placeholders: Vec<String> = (0..thread_keys.len())
        .map(|i| format!("?{}", i + 3))
        .collect();
    let in_clause = placeholders.join(", ");

    // Columns 0..=18 follow `row_to_summary`; 19..=20 are thread-specific.
    let sql = format!(
        "SELECT m.email_id, m.subject, m.sender, m.date, m.timestamp,
                m.is_read, m.is_starred, m.has_attachments, m.thread_id,
                m.flags_server, m.flags_local, m.pending_op,
                CASE WHEN v.email_id IS NOT NULL THEN ?2 ELSE m.mailbox_id END,
                m.message_id, m.in_reply_to, m.reply_to, m.recipient,
                m.account_id,
                (SELECT GROUP_CONCAT(mm.mailbox_id) FROM message_mailboxes mm
                 WHERE mm.account_id = m.account_id AND mm.email_id = m.email_id),
                COALESCE(m.thread_id, m.email_id),
                v.email_id IS NOT NULL
         FROM messages m
         LEFT JOIN message_mailboxes v
             ON v.account_id = m.account_id AND v.email_id = m.email_id AND v.mailbox_id = ?2
         WHERE m.account_id = ?1
           AND (m.thread_id IN ({in_clause})
                OR (m.thread_id IS NULL AND m.email_id IN ({in_clause})))
         ORDER BY m.timestamp DESC, m.email_id ASC"
    );

    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| format!("load_threads members prepare error: {e}"))?;

    let mut params: Vec<&dyn rusqlite::types::ToSql> = vec![&account_id, &mailbox_id];
    for key in thread_keys {
        params.push(key);
    }

    let rows = stmt
        .query_map(&*params, |row| {
            Ok(ThreadMember {
                summary: row_to_summary(row)?,
                has_membership: row.get::<_, Option<String>>(18)?.is_some(),
                thread_key: row.get(19)?,
                in_view: row.get(20)?,
            })
        })
        .map_err(|e| format!("load_threads members query error: {e}"))?;

    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("load_threads members row error: {e}"))
}

/// Trash and Junk mailboxes, whose emails don't count toward a conversation,
/// unless the viewed mailbox is one of them.
fn excluded_mailboxes(
    conn: &Connection,
    account_id: &str,
    viewed_mailbox_id: &str,
) -> Result<HashSet<String>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT mailbox_id FROM folders
             WHERE account_id = ?1 AND role IN ('trash', 'junk')",
        )
        .map_err(|e| format!("excluded_mailboxes prepare error: {e}"))?;
    let ids = stmt
        .query_map([account_id], |row| row.get::<_, String>(0))
        .map_err(|e| format!("excluded_mailboxes query error: {e}"))?
        .collect::<Result<HashSet<_>, _>>()
        .map_err(|e| format!("excluded_mailboxes row error: {e}"))?;

    if ids.contains(viewed_mailbox_id) {
        return Ok(HashSet::new());
    }
    Ok(ids)
}

fn summarize(
    account_id: &str,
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
        let Some(summary) = summarize_thread(account_id, key, &members, excluded) else {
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
        latest,
        message_count: counted.len() as u32,
        unread_count: mailbox_emails.iter().filter(|e| !e.is_read).count() as u32,
        is_starred: mailbox_emails.iter().any(|e| e.is_starred),
        has_attachments: counted.iter().any(|m| m.has_attachments),
        participants,
        mailbox_emails,
    })
}

/// Whether an email belongs in the conversation as shown from the viewed
/// mailbox: it is in the view, or in some mailbox other than Trash/Junk.
/// Emails with no known membership (cleared by a coverage reset) are left out.
fn counts_toward_conversation(member: &ThreadMember, excluded: &HashSet<String>) -> bool {
    member.has_membership
        && (member.in_view
            || member
                .summary
                .mailbox_ids
                .iter()
                .any(|mb| !excluded.contains(mb)))
}

/// A thread's cached emails for the conversation view, oldest first. Trash
/// and Junk are left out unless the viewed mailbox is one of them.
pub(super) fn do_load_conversation(
    conn: &Connection,
    account_id: &str,
    thread_id: &str,
    viewed_mailbox_id: &str,
) -> Result<Vec<MessageSummary>, String> {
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
pub(super) fn do_save_conversation(
    conn: &Connection,
    account_id: &str,
    thread_id: &str,
    messages: &[MessageSummary],
) -> Result<(), String> {
    let tx = conn
        .unchecked_transaction()
        .map_err(|e| format!("Cache tx error: {e}"))?;

    save_by_context_in_tx(&tx, account_id, messages)?;

    let live: HashSet<&str> = messages.iter().map(|m| m.email_id.as_str()).collect();
    let cached: Vec<String> = {
        let mut stmt = tx
            .prepare("SELECT email_id FROM messages WHERE account_id = ?1 AND thread_id = ?2")
            .map_err(|e| format!("save_conversation prepare error: {e}"))?;
        let rows = stmt
            .query_map(rusqlite::params![account_id, thread_id], |row| {
                row.get::<_, String>(0)
            })
            .map_err(|e| format!("save_conversation query error: {e}"))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("save_conversation row error: {e}"))?
    };

    for ghost in cached.iter().filter(|id| !live.contains(id.as_str())) {
        for sql in [
            "DELETE FROM attachments WHERE account_id = ?1 AND email_id = ?2",
            "DELETE FROM message_mailboxes WHERE account_id = ?1 AND email_id = ?2",
            "DELETE FROM messages WHERE account_id = ?1 AND email_id = ?2",
        ] {
            tx.execute(sql, rusqlite::params![account_id, ghost])
                .map_err(|e| format!("save_conversation remove error: {e}"))?;
        }
    }

    tx.commit()
        .map_err(|e| format!("Cache commit error: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{CoverageMark, FetchedThreadPage, ThreadPageRequest};
    use crate::store::coverage_queries::do_save_thread_page;
    use crate::store::message_queries::do_save_messages;
    use crate::store::test_support::{email, setup_conn, ACCOUNT};

    /// Save `messages` as a head page for `mailbox`, with the given coverage.
    fn save_head(
        conn: &Connection,
        mailbox: &str,
        messages: Vec<MessageSummary>,
        oldest: Option<(&str, i64)>,
        end: CoverageEnd,
    ) {
        let page = FetchedThreadPage {
            thread_count: 0,
            messages,
            oldest: oldest.map(|(email_id, received_at)| CoverageMark {
                email_id: email_id.to_string(),
                received_at,
            }),
            end,
            email_state: None,
        };
        do_save_thread_page(conn, ACCOUNT, mailbox, ThreadPageRequest::Head, &page)
            .expect("save head");
    }

    fn load(
        conn: &Connection,
        mailbox: &str,
        after: Option<&ThreadCursor>,
        limit: u32,
    ) -> CachedThreadPage {
        do_load_threads(conn, ACCOUNT, mailbox, after, limit).expect("load threads")
    }

    fn ids(page: &CachedThreadPage) -> Vec<&str> {
        page.threads.iter().map(|t| t.thread_id.as_str()).collect()
    }

    #[test]
    fn thread_row_matches_its_list_row_and_is_none_outside_the_mailbox() {
        let conn = setup_conn();
        let mut unread = email("e1", "t1", &["inbox"], 100);
        unread.is_read = false;
        let reply = email("e2", "t1", &["sent"], 200);
        save_head(
            &conn,
            "inbox",
            vec![unread, reply],
            Some(("e1", 100)),
            CoverageEnd::Reached,
        );

        let row = do_load_thread_row(&conn, ACCOUNT, "inbox", "t1")
            .expect("load row")
            .expect("row in inbox");
        let listed = &load(&conn, "inbox", None, 50).threads[0];
        assert_eq!(row.latest.email_id, listed.latest.email_id);
        assert_eq!(row.message_count, listed.message_count);
        assert_eq!(row.mailbox_emails, listed.mailbox_emails);
        assert_eq!(row.unread_count, 1);

        let elsewhere = do_load_thread_row(&conn, ACCOUNT, "archive", "t1").expect("load row");
        assert!(elsewhere.is_none(), "no email of t1 in archive");
    }

    #[test]
    fn thread_is_one_row_with_conversation_aggregates() {
        let conn = setup_conn();
        let mut first = email("e1", "t1", &["inbox"], 100);
        first.is_read = false;
        first.has_attachments = true;
        first.is_starred = true;
        let reply = email("e2", "t1", &["sent"], 200);
        let mut second = email("e3", "t1", &["inbox"], 300);
        second.is_read = false;
        let mut sent_starred = email("e4", "t1", &["sent"], 400);
        sent_starred.is_starred = true;
        save_head(
            &conn,
            "inbox",
            vec![first, reply, second, sent_starred],
            Some(("e1", 100)),
            CoverageEnd::Reached,
        );

        let page = load(&conn, "inbox", None, 50);
        assert_eq!(ids(&page), vec!["t1"]);
        let t = &page.threads[0];
        assert_eq!(
            t.latest.email_id, "e3",
            "newest email in the viewed mailbox"
        );
        assert_eq!(t.latest.context_mailbox_id, "inbox");
        assert_eq!(t.message_count, 4, "whole conversation, including Sent");
        assert_eq!(t.unread_count, 2, "unread is mailbox-scoped");
        assert!(t.is_starred, "starred is mailbox-scoped");
        let in_mailbox: Vec<&str> = t
            .mailbox_emails
            .iter()
            .map(|e| e.email_id.as_str())
            .collect();
        assert_eq!(in_mailbox, vec!["e3", "e1"], "viewed mailbox, newest first");
        assert!(t.has_attachments);
        assert_eq!(
            t.participants,
            vec![
                "e4@example.com",
                "e3@example.com",
                "e2@example.com",
                "e1@example.com"
            ]
        );
    }

    #[test]
    fn trash_and_junk_do_not_count_unless_viewed() {
        let conn = setup_conn();
        save_head(
            &conn,
            "inbox",
            vec![
                email("e1", "t1", &["inbox"], 100),
                email("e2", "t1", &["trash"], 200),
                email("e3", "t1", &["junk"], 300),
            ],
            Some(("e1", 100)),
            CoverageEnd::Reached,
        );
        save_head(
            &conn,
            "trash",
            vec![],
            Some(("e2", 200)),
            CoverageEnd::Reached,
        );

        let inbox = load(&conn, "inbox", None, 50);
        assert_eq!(inbox.threads[0].message_count, 1);

        let trash = load(&conn, "trash", None, 50);
        assert_eq!(trash.threads[0].message_count, 3);
        assert_eq!(trash.threads[0].latest.email_id, "e2");
    }

    #[test]
    fn threads_sort_by_newest_in_mailbox_email() {
        let conn = setup_conn();
        save_head(
            &conn,
            "inbox",
            vec![
                email("a1", "ta", &["inbox"], 100),
                email("b1", "tb", &["inbox"], 200),
                // Newer, but not in the inbox: doesn't move ta up.
                email("a2", "ta", &["sent"], 900),
            ],
            Some(("a1", 100)),
            CoverageEnd::Reached,
        );
        assert_eq!(ids(&load(&conn, "inbox", None, 50)), vec!["tb", "ta"]);
    }

    #[test]
    fn keyset_pages_cover_every_thread_once() {
        let conn = setup_conn();
        let messages: Vec<MessageSummary> = (0..7)
            .flat_map(|i| {
                let t = format!("t{i}");
                // Two in-mailbox emails per thread: a page never splits them.
                vec![
                    email(&format!("{t}a"), &t, &["inbox"], 100 + i * 10),
                    email(&format!("{t}b"), &t, &["inbox"], 105 + i * 10),
                ]
            })
            .collect();
        save_head(
            &conn,
            "inbox",
            messages,
            Some(("t0a", 100)),
            CoverageEnd::Reached,
        );

        let mut seen = Vec::new();
        let mut after: Option<ThreadCursor> = None;
        loop {
            let page = load(&conn, "inbox", after.as_ref(), 3);
            seen.extend(page.threads.iter().map(|t| t.thread_id.clone()));
            match page.end {
                CachedPageEnd::More(cursor) => after = Some(cursor),
                CachedPageEnd::End => break,
                CachedPageEnd::NeedsFetch => panic!("fully covered mailbox needs no fetch"),
            }
        }
        assert_eq!(seen, vec!["t6", "t5", "t4", "t3", "t2", "t1", "t0"]);
    }

    #[test]
    fn new_mail_at_head_does_not_shift_next_page() {
        let conn = setup_conn();
        save_head(
            &conn,
            "inbox",
            (0..4)
                .map(|i| email(&format!("e{i}"), &format!("t{i}"), &["inbox"], 100 + i))
                .collect(),
            Some(("e0", 100)),
            CoverageEnd::Reached,
        );

        let first = load(&conn, "inbox", None, 2);
        assert_eq!(ids(&first), vec!["t3", "t2"]);
        let CachedPageEnd::More(cursor) = first.end else {
            panic!("expected More");
        };

        do_save_messages(
            &conn,
            ACCOUNT,
            "inbox",
            &[email("new", "tnew", &["inbox"], 999)],
        )
        .expect("new mail");

        let second = load(&conn, "inbox", Some(&cursor), 2);
        assert_eq!(ids(&second), vec!["t1", "t0"]);
    }

    #[test]
    fn reply_moves_thread_to_top() {
        let conn = setup_conn();
        save_head(
            &conn,
            "inbox",
            vec![
                email("e1", "t1", &["inbox"], 100),
                email("e2", "t2", &["inbox"], 200),
            ],
            Some(("e1", 100)),
            CoverageEnd::Reached,
        );
        do_save_messages(
            &conn,
            ACCOUNT,
            "inbox",
            &[email("e3", "t1", &["inbox"], 300)],
        )
        .expect("reply");

        let page = load(&conn, "inbox", None, 50);
        assert_eq!(ids(&page), vec!["t1", "t2"]);
        assert_eq!(page.threads[0].latest.email_id, "e3");
    }

    #[test]
    fn equal_timestamps_order_by_thread_id_across_pages() {
        let conn = setup_conn();
        save_head(
            &conn,
            "inbox",
            vec![
                email("e1", "tc", &["inbox"], 100),
                email("e2", "ta", &["inbox"], 100),
                email("e3", "tb", &["inbox"], 100),
            ],
            Some(("e1", 100)),
            CoverageEnd::Reached,
        );
        let first = load(&conn, "inbox", None, 2);
        assert_eq!(ids(&first), vec!["ta", "tb"]);
        let CachedPageEnd::More(cursor) = first.end else {
            panic!("expected More");
        };
        assert_eq!(ids(&load(&conn, "inbox", Some(&cursor), 2)), vec!["tc"]);
    }

    #[test]
    fn nothing_below_coverage_mark_is_listed_while_server_has_more() {
        let conn = setup_conn();
        save_head(
            &conn,
            "inbox",
            vec![email("e2", "t2", &["inbox"], 200)],
            Some(("e2", 200)),
            CoverageEnd::MoreOnServer,
        );
        // An old email that arrived by delta (moved in from Archive): its
        // neighbours below the mark aren't cached yet, so it waits.
        do_save_messages(
            &conn,
            ACCOUNT,
            "inbox",
            &[email("old", "told", &["inbox"], 50)],
        )
        .expect("old");

        let page = load(&conn, "inbox", None, 50);
        assert_eq!(ids(&page), vec!["t2"]);
        assert_eq!(page.end, CachedPageEnd::NeedsFetch);
    }

    #[test]
    fn whole_mailbox_cached_lists_everything_and_ends() {
        let conn = setup_conn();
        save_head(
            &conn,
            "inbox",
            vec![email("e2", "t2", &["inbox"], 200)],
            Some(("e2", 200)),
            CoverageEnd::Reached,
        );
        do_save_messages(
            &conn,
            ACCOUNT,
            "inbox",
            &[email("old", "told", &["inbox"], 50)],
        )
        .expect("old");

        let page = load(&conn, "inbox", None, 50);
        assert_eq!(ids(&page), vec!["t2", "told"]);
        assert_eq!(page.end, CachedPageEnd::End);
    }

    #[test]
    fn uncovered_mailbox_needs_fetch_even_with_cached_rows() {
        let conn = setup_conn();
        do_save_messages(
            &conn,
            ACCOUNT,
            "inbox",
            &(0..3)
                .map(|i| email(&format!("e{i}"), &format!("t{i}"), &["inbox"], 100 + i))
                .collect::<Vec<_>>(),
        )
        .expect("stale rows");

        let page = load(&conn, "inbox", None, 2);
        assert_eq!(ids(&page), vec!["t2", "t1"], "cached rows still show");
        assert_eq!(page.end, CachedPageEnd::NeedsFetch);
    }

    #[test]
    fn empty_covered_mailbox_ends() {
        let conn = setup_conn();
        save_head(&conn, "inbox", vec![], None, CoverageEnd::Reached);
        let page = load(&conn, "inbox", None, 50);
        assert!(page.threads.is_empty());
        assert_eq!(page.end, CachedPageEnd::End);
    }

    #[test]
    fn moving_every_email_out_removes_the_row() {
        let conn = setup_conn();
        save_head(
            &conn,
            "inbox",
            vec![
                email("e1", "t1", &["inbox"], 100),
                email("e2", "t2", &["inbox"], 200),
            ],
            Some(("e1", 100)),
            CoverageEnd::Reached,
        );
        // Archive t2: delta sync re-saves it with new membership.
        do_save_messages(
            &conn,
            ACCOUNT,
            "archive",
            &[email("e2", "t2", &["archive"], 200)],
        )
        .expect("archive");

        assert_eq!(ids(&load(&conn, "inbox", None, 50)), vec!["t1"]);
    }

    #[test]
    fn participants_are_distinct_and_capped() {
        let conn = setup_conn();
        let mut messages = Vec::new();
        for i in 0..6 {
            let mut m = email(&format!("e{i}"), "t1", &["inbox"], 100 + i);
            m.from = format!("sender{}", i % 5);
            messages.push(m);
        }
        save_head(
            &conn,
            "inbox",
            messages,
            Some(("e0", 100)),
            CoverageEnd::Reached,
        );

        let page = load(&conn, "inbox", None, 50);
        assert_eq!(
            page.threads[0].participants,
            vec!["sender0", "sender4", "sender3", "sender2"]
        );
    }

    #[test]
    fn conversation_is_oldest_first_and_spans_mailboxes() {
        let conn = setup_conn();
        save_head(
            &conn,
            "inbox",
            vec![
                email("e1", "t1", &["inbox"], 100),
                email("e2", "t1", &["sent"], 200),
                email("e3", "t1", &["inbox"], 300),
                email("e4", "t1", &["trash"], 400),
            ],
            Some(("e1", 100)),
            CoverageEnd::Reached,
        );

        let ids_of =
            |v: Vec<MessageSummary>| -> Vec<String> { v.into_iter().map(|m| m.email_id).collect() };
        let from_inbox = do_load_conversation(&conn, ACCOUNT, "t1", "inbox").expect("inbox");
        assert_eq!(ids_of(from_inbox), vec!["e1", "e2", "e3"]);

        let from_trash = do_load_conversation(&conn, ACCOUNT, "t1", "trash").expect("trash");
        assert_eq!(ids_of(from_trash), vec!["e1", "e2", "e3", "e4"]);
    }

    #[test]
    fn saving_conversation_removes_emails_the_server_dropped() {
        let conn = setup_conn();
        save_head(
            &conn,
            "inbox",
            vec![
                email("e1", "t1", &["inbox"], 100),
                email("ghost", "t1", &["inbox"], 150),
                email("x1", "t2", &["inbox"], 120),
            ],
            Some(("e1", 100)),
            CoverageEnd::Reached,
        );

        let server = vec![
            email("e1", "t1", &["inbox"], 100),
            email("e2", "t1", &["sent"], 200),
        ];
        do_save_conversation(&conn, ACCOUNT, "t1", &server).expect("save");

        let conversation = do_load_conversation(&conn, ACCOUNT, "t1", "inbox").expect("load");
        let ids: Vec<&str> = conversation.iter().map(|m| m.email_id.as_str()).collect();
        assert_eq!(ids, vec!["e1", "e2"]);

        // Other threads are untouched.
        let other = do_load_conversation(&conn, ACCOUNT, "t2", "inbox").expect("load t2");
        assert_eq!(other.len(), 1);
    }

    #[test]
    fn empty_server_thread_clears_the_conversation() {
        let conn = setup_conn();
        save_head(
            &conn,
            "inbox",
            vec![email("e1", "t1", &["inbox"], 100)],
            Some(("e1", 100)),
            CoverageEnd::Reached,
        );
        do_save_conversation(&conn, ACCOUNT, "t1", &[]).expect("save");
        assert!(do_load_conversation(&conn, ACCOUNT, "t1", "inbox")
            .expect("load")
            .is_empty());
        assert!(load(&conn, "inbox", None, 50).threads.is_empty());
    }
}
