use rusqlite::Connection;

use super::*;
use crate::models::{AttachmentData, Folder};
use crate::store::body_queries::{do_load_body, do_save_body};
use crate::store::flag_queries::do_update_flags;
use crate::store::flags::flags_to_u8;
use crate::store::folder_queries::{do_get_state, do_save_folders};
use crate::store::schema::migrated_in_memory;
use crate::store::test_support::sample_message;

fn setup_conn() -> Connection {
    migrated_in_memory()
}

fn sample_folder(mailbox_id: &str) -> Folder {
    Folder {
        parent_id: None,
        rights: Default::default(),
        name: "INBOX".into(),
        path: "INBOX".into(),
        unread_count: 0,
        total_count: 0,
        mailbox_id: mailbox_id.to_string(),
        role: Some("inbox".into()),
        sort_order: 0,
    }
}

fn sample_folder_named(mailbox_id: &str, name: &str) -> Folder {
    Folder {
        parent_id: None,
        rights: Default::default(),
        name: name.into(),
        path: name.into(),
        unread_count: 0,
        total_count: 0,
        mailbox_id: mailbox_id.to_string(),
        role: None,
        sort_order: 0,
    }
}

#[test]
fn messages_bodies_flags_and_removal_are_isolated_per_account() {
    let conn = setup_conn();
    do_save_folders(&conn, "a", &[sample_folder("mb1")]).expect("save folder a");
    do_save_folders(&conn, "b", &[sample_folder("mb1")]).expect("save folder b");

    do_save_messages(
        &conn,
        "a",
        "mb1",
        &[sample_message("e42", "mb1", "subject-a")],
    )
    .expect("save messages a");
    do_save_messages(
        &conn,
        "b",
        "mb1",
        &[sample_message("e42", "mb1", "subject-b")],
    )
    .expect("save messages b");

    let a_before = do_load_messages(&conn, "a", "mb1", 50, 0).expect("load a before");
    let b_before = do_load_messages(&conn, "b", "mb1", 50, 0).expect("load b before");
    assert_eq!(a_before[0].subject, "subject-a");
    assert_eq!(b_before[0].subject, "subject-b");

    do_save_body(
        &conn,
        "a",
        "e42",
        "md body",
        "plain body",
        &[AttachmentData {
            filename: "a.txt".to_string(),
            mime_type: "text/plain".to_string(),
            data: b"hello".to_vec(),
        }],
    )
    .expect("save body a");

    let a_body = do_load_body(&conn, "a", "e42").expect("load body a");
    let b_body = do_load_body(&conn, "b", "e42").expect("load body b");
    assert!(a_body.is_some());
    assert!(b_body.is_none());

    do_update_flags(&conn, "a", "e42", flags_to_u8(true, true), "pending").expect("update flags a");
    let a_after_flags = do_load_messages(&conn, "a", "mb1", 50, 0).expect("load a flags");
    let b_after_flags = do_load_messages(&conn, "b", "mb1", 50, 0).expect("load b flags");
    assert!(a_after_flags[0].is_read);
    assert!(a_after_flags[0].is_starred);
    assert!(!b_after_flags[0].is_read);
    assert!(!b_after_flags[0].is_starred);

    do_remove_message(&conn, "a", "e42").expect("remove message a");
    let a_after_remove = do_load_messages(&conn, "a", "mb1", 50, 0).expect("load a removed");
    let b_after_remove = do_load_messages(&conn, "b", "mb1", 50, 0).expect("load b removed");
    assert!(a_after_remove.is_empty());
    assert_eq!(b_after_remove.len(), 1);
}

#[test]
fn pending_op_preserved_during_sync_upsert() {
    let conn = setup_conn();
    do_save_folders(&conn, "a", &[sample_folder("mb1")]).expect("save folder");

    // Insert a message (unread, unstarred)
    do_save_messages(&conn, "a", "mb1", &[sample_message("e1", "mb1", "test")]).expect("save");

    // User marks it read+starred (optimistic)
    do_update_flags(
        &conn,
        "a",
        "e1",
        flags_to_u8(true, true),
        "mark_read_starred",
    )
    .expect("update flags");

    let mid = do_load_messages(&conn, "a", "mb1", 50, 0).expect("load mid");
    assert!(mid[0].is_read, "optimistic read flag should show");
    assert!(mid[0].is_starred, "optimistic star flag should show");

    // Background sync upserts the same message (server still shows unread)
    let server_msg = sample_message("e1", "mb1", "test — updated subject");
    do_save_messages(&conn, "a", "mb1", &[server_msg]).expect("sync upsert");

    // Optimistic flags must survive the sync upsert
    let after = do_load_messages(&conn, "a", "mb1", 50, 0).expect("load after");
    assert_eq!(
        after[0].subject, "test — updated subject",
        "subject should update"
    );
    assert!(after[0].is_read, "optimistic read flag must survive sync");
    assert!(
        after[0].is_starred,
        "optimistic star flag must survive sync"
    );
}

// -- Body cache tests --

#[test]
fn upsert_preserves_cached_body() {
    let conn = setup_conn();
    do_save_folders(&conn, "a", &[sample_folder("mb1")]).expect("save folder");

    do_save_messages(&conn, "a", "mb1", &[sample_message("e1", "mb1", "test")]).expect("save");

    // Cache a body
    do_save_body(&conn, "a", "e1", "# Hello", "Hello", &[]).expect("save body");

    let body_before = do_load_body(&conn, "a", "e1").expect("load body before");
    assert!(body_before.is_some());

    // Sync upserts the same message (new subject from server)
    let mut updated = sample_message("e1", "mb1", "updated subject");
    updated.timestamp = 200;
    do_save_messages(&conn, "a", "mb1", &[updated]).expect("sync upsert");

    // Body should still be cached
    let body_after = do_load_body(&conn, "a", "e1").expect("load body after");
    assert!(body_after.is_some(), "upsert must not NULL out cached body");
    let (md, _, _) = body_after.unwrap();
    assert_eq!(md, "# Hello");
}

// -- Folder cascade tests --

#[test]
fn folder_removal_cascades_to_messages_and_attachments() {
    let conn = setup_conn();
    do_save_folders(
        &conn,
        "a",
        &[
            sample_folder_named("mb1", "INBOX"),
            sample_folder_named("mb2", "Trash"),
        ],
    )
    .expect("save folders");

    do_save_messages(
        &conn,
        "a",
        "mb1",
        &[sample_message("e1", "mb1", "inbox msg")],
    )
    .expect("save mb1 msg");
    do_save_messages(
        &conn,
        "a",
        "mb2",
        &[sample_message("e2", "mb2", "trash msg")],
    )
    .expect("save mb2 msg");

    // Save a body+attachment for the trash message
    do_save_body(
        &conn,
        "a",
        "e2",
        "# body",
        "body",
        &[AttachmentData {
            filename: "file.txt".into(),
            mime_type: "text/plain".into(),
            data: b"data".to_vec(),
        }],
    )
    .expect("save body");

    // Now sync folders with only INBOX — Trash is gone
    do_save_folders(&conn, "a", &[sample_folder_named("mb1", "INBOX")])
        .expect("save folders update");

    // Trash message and its attachments should be gone
    let mb2 = do_load_messages(&conn, "a", "mb2", 50, 0).expect("load mb2");
    assert!(
        mb2.is_empty(),
        "messages in removed folder should be deleted"
    );

    let body = do_load_body(&conn, "a", "e2").expect("load body");
    assert!(body.is_none(), "body of removed message should be gone");

    // Inbox message should be untouched
    let mb1 = do_load_messages(&conn, "a", "mb1", 50, 0).expect("load mb1");
    assert_eq!(mb1.len(), 1);
}

// -- Multi-mailbox junction tests --

#[test]
fn message_in_multiple_mailboxes_loads_from_both() {
    let conn = setup_conn();
    do_save_folders(
        &conn,
        "a",
        &[
            sample_folder_named("mb1", "INBOX"),
            sample_folder_named("mb2", "Archive"),
        ],
    )
    .expect("save folders");

    let mut msg = sample_message("e1", "mb1", "multi-mailbox msg");
    msg.mailbox_ids = vec!["mb1".into(), "mb2".into()];
    do_save_messages(&conn, "a", "mb1", &[msg]).expect("save");

    let from_mb1 = do_load_messages(&conn, "a", "mb1", 50, 0).expect("load mb1");
    assert_eq!(from_mb1.len(), 1, "message should appear in mb1");
    assert_eq!(from_mb1[0].email_id, "e1");
    assert_eq!(from_mb1[0].context_mailbox_id, "mb1");
    assert!(from_mb1[0].mailbox_ids.contains(&"mb1".to_string()));
    assert!(from_mb1[0].mailbox_ids.contains(&"mb2".to_string()));

    let from_mb2 = do_load_messages(&conn, "a", "mb2", 50, 0).expect("load mb2");
    assert_eq!(from_mb2.len(), 1, "message should appear in mb2");
    assert_eq!(from_mb2[0].email_id, "e1");
    assert_eq!(from_mb2[0].context_mailbox_id, "mb2");
}

#[test]
fn delta_sync_move_removes_junction_row() {
    let conn = setup_conn();
    do_save_folders(
        &conn,
        "a",
        &[
            sample_folder_named("mb1", "INBOX"),
            sample_folder_named("mb2", "Sent"),
        ],
    )
    .expect("save folders");

    // Message starts in both mb1 and mb2
    let mut msg = sample_message("e1", "mb1", "will be moved");
    msg.mailbox_ids = vec!["mb1".into(), "mb2".into()];
    do_save_messages(&conn, "a", "mb1", &[msg]).expect("save initial");

    let from_mb1 = do_load_messages(&conn, "a", "mb1", 50, 0).expect("load mb1 before");
    assert_eq!(from_mb1.len(), 1);

    // Simulate delta sync: message updated to only be in mb2
    let mut moved = sample_message("e1", "mb2", "will be moved");
    moved.mailbox_ids = vec!["mb2".into()];
    do_save_messages(&conn, "a", "mb2", &[moved]).expect("save after move");

    // Message should be gone from mb1
    let from_mb1 = do_load_messages(&conn, "a", "mb1", 50, 0).expect("load mb1 after");
    assert!(
        from_mb1.is_empty(),
        "message should no longer appear in mb1 after move"
    );

    // Message should still be in mb2
    let from_mb2 = do_load_messages(&conn, "a", "mb2", 50, 0).expect("load mb2 after");
    assert_eq!(from_mb2.len(), 1);
    assert_eq!(from_mb2[0].email_id, "e1");
    assert_eq!(from_mb2[0].mailbox_ids, vec!["mb2".to_string()]);
}

// -- Atomic write + state tests --

#[test]
fn delta_email_batch_removes_and_saves_atomically() {
    let conn = setup_conn();
    do_save_folders(&conn, "a", &[sample_folder("mb1")]).expect("save folder");

    // Insert two messages
    do_save_messages(
        &conn,
        "a",
        "mb1",
        &[
            sample_message("e1", "mb1", "msg 1"),
            sample_message("e2", "mb1", "msg 2"),
        ],
    )
    .expect("save initial");

    // Delta: remove e1, add e3, set state
    let new_msg = sample_message("e3", "mb1", "msg 3");
    do_delta_email_batch(
        &conn,
        "a",
        &["e1".to_string()],
        &[("mb1".to_string(), vec![new_msg])],
        "Email",
        "s99",
    )
    .expect("delta batch");

    let msgs = do_load_messages(&conn, "a", "mb1", 50, 0).expect("load");
    let ids: Vec<&str> = msgs.iter().map(|m| m.email_id.as_str()).collect();
    assert!(!ids.contains(&"e1"), "e1 should be removed");
    assert!(ids.contains(&"e2"), "e2 should survive");
    assert!(ids.contains(&"e3"), "e3 should be added");

    let state = do_get_state(&conn, "a", "Email").expect("get state");
    assert_eq!(state.as_deref(), Some("s99"));
}

#[test]
fn delta_batch_saves_cross_mailbox_messages() {
    // Email/changes is account-global, so the delta batch must fan out
    // created/updated messages to ALL their mailboxes, not just the active one.
    let conn = setup_conn();
    do_save_folders(
        &conn,
        "a",
        &[
            sample_folder_named("inbox", "INBOX"),
            sample_folder_named("sent", "Sent"),
        ],
    )
    .expect("save folders");

    do_save_messages(
        &conn,
        "a",
        "inbox",
        &[sample_message("e1", "inbox", "existing inbox msg")],
    )
    .expect("seed inbox");

    // Delta batch: new message arrived in Sent, not Inbox.
    let mut sent_msg = sample_message("e2", "sent", "new mail in sent");
    sent_msg.mailbox_ids = vec!["sent".into()];
    do_delta_email_batch(
        &conn,
        "a",
        &[],
        &[("sent".to_string(), vec![sent_msg])],
        "Email",
        "s6",
    )
    .expect("delta batch");

    // New message should be loadable from Sent
    let from_sent = do_load_messages(&conn, "a", "sent", 50, 0).expect("load sent");
    assert_eq!(from_sent.len(), 1);
    assert_eq!(from_sent[0].email_id, "e2");
    assert_eq!(from_sent[0].subject, "new mail in sent");

    // Inbox should still have its original message
    let from_inbox = do_load_messages(&conn, "a", "inbox", 50, 0).expect("load inbox");
    assert_eq!(from_inbox.len(), 1);
    assert_eq!(from_inbox[0].email_id, "e1");

    // State should have advanced
    let state = do_get_state(&conn, "a", "Email").expect("get state");
    assert_eq!(state.as_deref(), Some("s6"));
}
