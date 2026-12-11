use rusqlite::Connection;

use super::*;
use crate::store::message_queries::do_save_messages;
use crate::store::test_support::{ACCOUNT, email, save_head, setup_conn};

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
    assert_eq!(t.mailbox_id, "inbox");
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

/// After a coverage reset an email's membership is unknown until it is
/// fetched again: it doesn't count toward its thread, and nothing reports a
/// mailbox for it from the leftover `messages.mailbox_id` column (#21).
#[test]
fn an_email_with_unknown_membership_does_not_count() {
    let conn = setup_conn();
    save_head(
        &conn,
        "inbox",
        vec![
            email("e1", "t1", &["inbox"], 100),
            email("e2", "t1", &["archive"], 200),
        ],
        Some(("e1", 100)),
        CoverageEnd::Reached,
    );
    crate::store::coverage_queries::do_reset_coverage(&conn, ACCOUNT).expect("reset");
    // The inbox is fetched again; the archived reply isn't.
    do_save_messages(
        &conn,
        ACCOUNT,
        "inbox",
        &[email("e1", "t1", &["inbox"], 100)],
    )
    .expect("refetch");

    let row = do_load_thread_row(&conn, ACCOUNT, "inbox", "t1")
        .expect("load row")
        .expect("t1 is in the inbox");
    assert_eq!(row.message_count, 1, "e2's membership is unknown");
}
