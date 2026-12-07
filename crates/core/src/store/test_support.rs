//! Shared fixtures for coverage and thread-query tests.

use rusqlite::Connection;

use super::folder_queries::do_save_folders;
use super::schema::{run_migrations, SCHEMA};
use crate::models::{Folder, MessageSummary};

pub(super) const ACCOUNT: &str = "acct";

pub(super) fn setup_conn() -> Connection {
    let conn = Connection::open_in_memory().expect("open in-memory db");
    conn.execute_batch("PRAGMA foreign_keys = ON;")
        .expect("foreign keys");
    conn.execute_batch(SCHEMA).expect("create schema");
    run_migrations(&conn);
    do_save_folders(
        &conn,
        ACCOUNT,
        &[
            folder("inbox", Some("inbox")),
            folder("sent", Some("sent")),
            folder("archive", Some("archive")),
            folder("trash", Some("trash")),
            folder("junk", Some("junk")),
        ],
    )
    .expect("save folders");
    conn
}

fn folder(mailbox_id: &str, role: Option<&str>) -> Folder {
    Folder {
        name: mailbox_id.to_string(),
        path: mailbox_id.to_string(),
        unread_count: 0,
        total_count: 0,
        mailbox_id: mailbox_id.to_string(),
        role: role.map(str::to_string),
        sort_order: 0,
    }
}

/// An email in `thread_id`, in the given mailboxes, received at `ts`.
pub(super) fn email(
    email_id: &str,
    thread_id: &str,
    mailboxes: &[&str],
    ts: i64,
) -> MessageSummary {
    MessageSummary {
        account_id: ACCOUNT.to_string(),
        email_id: email_id.to_string(),
        subject: format!("subject {thread_id}"),
        from: format!("{email_id}@example.com"),
        to: "me@example.com".to_string(),
        date: String::new(),
        is_read: true,
        is_starred: false,
        has_attachments: false,
        thread_id: Some(thread_id.to_string()),
        mailbox_ids: mailboxes.iter().map(|m| m.to_string()).collect(),
        context_mailbox_id: mailboxes.first().map(|m| m.to_string()).unwrap_or_default(),
        timestamp: ts,
        message_id: format!("<{email_id}@example.com>"),
        in_reply_to: None,
        reply_to: None,
        thread_depth: 0,
    }
}
