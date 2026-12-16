//! Tests for `folder_queries`.
use crate::engine::rights::MailboxRights;

use super::*;
use crate::engine::store::schema::migrated_in_memory;

fn setup_conn() -> rusqlite::Connection {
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

#[test]
fn folders_are_isolated_per_account() {
    let conn = setup_conn();

    do_save_folders(
        &conn,
        "a",
        &[Folder {
            mailbox_id: "mb1".into(),
            unread_count: 1,
            total_count: 2,
            ..sample_folder("mb1")
        }],
    )
    .expect("save folders a");

    do_save_folders(
        &conn,
        "b",
        &[Folder {
            mailbox_id: "mb1".into(),
            unread_count: 9,
            total_count: 10,
            ..sample_folder("mb1")
        }],
    )
    .expect("save folders b");

    let a_folders = do_load_folders(&conn, "a").expect("load folders a");
    let b_folders = do_load_folders(&conn, "b").expect("load folders b");

    assert_eq!(a_folders.len(), 1);
    assert_eq!(b_folders.len(), 1);
    assert_eq!(a_folders[0].unread_count, 1);
    assert_eq!(b_folders[0].unread_count, 9);
}

#[test]
fn a_mailboxs_rights_load_back_and_the_next_save_replaces_them() {
    let conn = setup_conn();
    let read_only = crate::engine::rights::MailboxRights::from_json(Some(&serde_json::json!({
        "maySetSeen": false, "maySetKeywords": false, "mayAddItems": false,
        "mayRemoveItems": false,
    })));
    let shared = Folder {
        rights: read_only,
        ..sample_folder("mb1")
    };
    do_save_folders(&conn, "a", std::slice::from_ref(&shared)).expect("save");
    assert_eq!(
        do_load_folders(&conn, "a").expect("load")[0].rights,
        read_only
    );

    // Granted later: the delta path updates them too.
    let granted = Folder {
        rights: MailboxRights::ALL,
        ..shared
    };
    do_delta_folders_and_set_state(&conn, "a", &[granted], &[], "Mailbox", "s2").expect("delta");
    assert_eq!(
        do_load_folders(&conn, "a").expect("load")[0].rights,
        MailboxRights::ALL
    );
}

#[test]
fn state_get_set_round_trip() {
    let conn = setup_conn();

    // No prior state → None
    let none = do_get_state(&conn, "a", "Mailbox").expect("get empty");
    assert!(none.is_none());

    // Set and get
    do_set_state(&conn, "a", "Mailbox", "s42").expect("set");
    let some = do_get_state(&conn, "a", "Mailbox").expect("get");
    assert_eq!(some.as_deref(), Some("s42"));

    // Overwrite
    do_set_state(&conn, "a", "Mailbox", "s99").expect("set again");
    let updated = do_get_state(&conn, "a", "Mailbox").expect("get updated");
    assert_eq!(updated.as_deref(), Some("s99"));

    // Different resource is independent
    let other = do_get_state(&conn, "a", "Email:mb1").expect("get other");
    assert!(other.is_none());

    // Different account is independent
    let other_acct = do_get_state(&conn, "b", "Mailbox").expect("get other account");
    assert!(other_acct.is_none());
}

#[test]
fn parent_ids_round_trip_and_children_load_after_their_parent() {
    let conn = setup_conn();
    let mut child = sample_folder_named("mb-child", "Drafts");
    child.path = "[Gmail]/Drafts".into();
    child.parent_id = Some("mb-gmail".into());
    do_save_folders(
        &conn,
        "a",
        &[
            child,
            sample_folder_named("mb-gmail", "[Gmail]"),
            sample_folder_named("mb-z", "Zeta"),
        ],
    )
    .expect("save folders");

    let folders = do_load_folders(&conn, "a").expect("load folders");
    let order: Vec<_> = folders.iter().map(|f| f.mailbox_id.as_str()).collect();
    assert_eq!(order, ["mb-z", "mb-gmail", "mb-child"]);
    assert_eq!(folders[2].parent_id.as_deref(), Some("mb-gmail"));
}

#[test]
fn load_folders_sorts_inbox_first_then_by_sort_order_then_alpha() {
    let conn = setup_conn();

    do_save_folders(
        &conn,
        "a",
        &[
            Folder {
                parent_id: None,
                rights: Default::default(),
                name: "Zeta".into(),
                path: "Zeta".into(),
                mailbox_id: "mb3".into(),
                role: None,
                sort_order: 5,
                unread_count: 0,
                total_count: 0,
            },
            Folder {
                parent_id: None,
                rights: Default::default(),
                name: "Alpha".into(),
                path: "Alpha".into(),
                mailbox_id: "mb2".into(),
                role: None,
                sort_order: 5,
                unread_count: 0,
                total_count: 0,
            },
            Folder {
                parent_id: None,
                rights: Default::default(),
                name: "Drafts".into(),
                path: "Drafts".into(),
                mailbox_id: "mb4".into(),
                role: Some("drafts".into()),
                sort_order: 3,
                unread_count: 0,
                total_count: 0,
            },
            Folder {
                parent_id: None,
                rights: Default::default(),
                name: "Inbox".into(),
                path: "Inbox".into(),
                mailbox_id: "mb1".into(),
                role: Some("inbox".into()),
                sort_order: 10,
                unread_count: 0,
                total_count: 0,
            },
        ],
    )
    .expect("save folders");

    let folders = do_load_folders(&conn, "a").expect("load");
    let names: Vec<&str> = folders.iter().map(|f| f.name.as_str()).collect();

    // Inbox always first regardless of sort_order
    assert_eq!(names[0], "Inbox");
    // Then by sort_order: Drafts (3) before Alpha/Zeta (5)
    assert_eq!(names[1], "Drafts");
    // Same sort_order: alphabetical by path
    assert_eq!(names[2], "Alpha");
    assert_eq!(names[3], "Zeta");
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
fn upsert_folders_does_not_delete_unmentioned() {
    let conn = setup_conn();

    // Save folder A via full save
    do_save_folders(&conn, "a", &[sample_folder_named("mb1", "Alpha")]).expect("save A");

    // Upsert folder B — A should survive
    do_upsert_folders(&conn, "a", &[sample_folder_named("mb2", "Beta")]).expect("upsert B");

    let folders = do_load_folders(&conn, "a").expect("load");
    assert_eq!(folders.len(), 2);
    let names: Vec<&str> = folders.iter().map(|f| f.name.as_str()).collect();
    assert!(names.contains(&"Alpha"));
    assert!(names.contains(&"Beta"));
}

#[test]
fn save_folders_updates_existing_mailbox_when_path_changes() {
    let conn = setup_conn();

    do_save_folders(&conn, "a", &[sample_folder_named("mb1", "Projects/Alpha")]).expect("save");
    do_save_folders(
        &conn,
        "a",
        &[sample_folder_named("mb1", "Projects/Renamed")],
    )
    .expect("rename save");

    let folders = do_load_folders(&conn, "a").expect("load");
    assert_eq!(folders.len(), 1);
    assert_eq!(folders[0].mailbox_id, "mb1");
    assert_eq!(folders[0].path, "Projects/Renamed");
    assert_eq!(folders[0].name, "Projects/Renamed");
}

#[test]
fn remove_folders_by_id_cascades() {
    let conn = setup_conn();
    use crate::engine::models::AttachmentData;
    use crate::engine::store::body_queries::{do_load_body, do_save_body};
    use crate::engine::store::message_queries::{do_load_messages, do_save_messages};
    use crate::engine::store::test_support::sample_message;

    do_save_folders(
        &conn,
        "a",
        &[
            sample_folder_named("mb1", "INBOX"),
            sample_folder_named("mb2", "Trash"),
        ],
    )
    .expect("save folders");

    let msg = sample_message("e1", "mb2", "trash msg");
    do_save_messages(&conn, "a", &[msg]).expect("save msg");
    do_save_body(
        &conn,
        "a",
        "e1",
        "# body",
        "body",
        &[AttachmentData {
            filename: "file.txt".into(),
            mime_type: "text/plain".into(),
            data: b"data".to_vec(),
        }],
    )
    .expect("save body");

    // Remove mb2 specifically
    do_remove_folders_by_id(&conn, "a", &["mb2".to_string()]).expect("remove mb2");

    // mb2's messages and body should be gone
    let msgs = do_load_messages(&conn, "a", "mb2", 50, 0).expect("load mb2");
    assert!(msgs.is_empty());
    let body = do_load_body(&conn, "a", "e1").expect("load body");
    assert!(body.is_none());

    // mb1 folder should still exist
    let folders = do_load_folders(&conn, "a").expect("load folders");
    assert_eq!(folders.len(), 1);
    assert_eq!(folders[0].mailbox_id, "mb1");
}

/// Removing a folder keeps an email that's in another mailbox too, even
/// when the folder was the first of its mailboxes. The legacy
/// `messages.mailbox_id` held that first mailbox with a foreign key to
/// `folders`, which refused the removal (#21).
#[test]
fn removing_an_emails_first_mailbox_keeps_it_in_the_others() {
    let conn = setup_conn();
    use crate::engine::store::message_queries::{do_load_messages, do_save_messages};
    use crate::engine::store::test_support::sample_message;

    do_save_folders(
        &conn,
        "a",
        &[
            sample_folder_named("mb1", "INBOX"),
            sample_folder_named("mb2", "Archive"),
        ],
    )
    .expect("save folders");
    let mut msg = sample_message("e1", "mb1", "in both");
    msg.mailbox_ids = vec!["mb1".into(), "mb2".into()];
    do_save_messages(&conn, "a", &[msg]).expect("save msg");

    do_remove_folders_by_id(&conn, "a", &["mb1".to_string()]).expect("remove mb1");

    let kept = do_load_messages(&conn, "a", "mb2", 50, 0).expect("load mb2");
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].mailbox_ids, ["mb2"]);
}

#[test]
fn coverage_goes_with_its_mailbox_or_account() {
    use crate::engine::models::Coverage;
    use crate::engine::store::coverage_queries::do_get_coverage;

    let conn = setup_conn();
    for (account, mailbox) in [("a", "mb1"), ("a", "mb2"), ("a", "mb3"), ("b", "mb1")] {
        conn.execute(
            "INSERT INTO mailbox_coverage (account_id, mailbox_id, oldest_email_id, oldest_received_at, reached_end)
             VALUES (?1, ?2, NULL, NULL, 1)",
            rusqlite::params![account, mailbox],
        )
        .expect("seed coverage");
    }
    let covered = |account: &str, mailbox: &str| {
        do_get_coverage(&conn, account, mailbox).expect("coverage") != Coverage::Uncovered
    };

    // Deleted on the server (delta), then missing from a full folder save.
    do_remove_folders_by_id(&conn, "a", &["mb2".to_string()]).expect("remove mb2");
    do_save_folders(&conn, "a", &[sample_folder_named("mb1", "INBOX")]).expect("save");
    assert!(covered("a", "mb1"));
    assert!(!covered("a", "mb2"));
    assert!(!covered("a", "mb3"));

    super::super::accounts::do_remove_account(&conn, "a").expect("remove account");
    assert!(!covered("a", "mb1"));
    assert!(covered("b", "mb1"));
}

#[test]
fn remove_folders_by_id_does_not_affect_others() {
    let conn = setup_conn();

    do_save_folders(
        &conn,
        "a",
        &[
            sample_folder_named("mb1", "INBOX"),
            sample_folder_named("mb2", "Sent"),
            sample_folder_named("mb3", "Trash"),
        ],
    )
    .expect("save folders");

    do_remove_folders_by_id(&conn, "a", &["mb2".to_string()]).expect("remove mb2");

    let folders = do_load_folders(&conn, "a").expect("load");
    assert_eq!(folders.len(), 2);
    let ids: Vec<&str> = folders.iter().map(|f| f.mailbox_id.as_str()).collect();
    assert!(ids.contains(&"mb1"));
    assert!(ids.contains(&"mb3"));
    assert!(!ids.contains(&"mb2"));
}

#[test]
fn a_folder_recreated_under_its_old_name_replaces_it() {
    // Deleted and recreated between syncs: a new id, the old path.
    let conn = setup_conn();
    do_save_folders(&conn, "a", &[sample_folder_named("mb1", "Projects")]).expect("save");

    // Delta: destroyed mb1, created mb9.
    do_delta_folders_and_set_state(
        &conn,
        "a",
        &[sample_folder_named("mb9", "Projects")],
        &["mb1".to_string()],
        "Mailbox",
        "s2",
    )
    .expect("delta");
    let folders = do_load_folders(&conn, "a").expect("load");
    assert_eq!(folders.len(), 1);
    assert_eq!(folders[0].mailbox_id, "mb9");

    // Full resync: the cache has mb9, the server mb10 under the same name.
    do_save_folders(&conn, "a", &[sample_folder_named("mb10", "Projects")]).expect("resync");
    let folders = do_load_folders(&conn, "a").expect("load");
    assert_eq!(folders.len(), 1);
    assert_eq!(folders[0].mailbox_id, "mb10");
}

/// A server that lists no mailboxes empties the account's cache (#159: no
/// test ran these statements): its folders, messages, memberships, bodies'
/// attachments and coverage go; another account keeps all of its.
#[test]
fn saving_no_folders_empties_the_account_and_only_it() {
    use crate::engine::models::{AttachmentData, Coverage};
    use crate::engine::store::body_queries::{do_load_body, do_save_body};
    use crate::engine::store::coverage_queries::do_get_coverage;
    use crate::engine::store::message_queries::{do_load_messages, do_save_messages};
    use crate::engine::store::test_support::sample_message;

    let conn = setup_conn();
    for account in ["a", "b"] {
        do_save_folders(&conn, account, &[sample_folder("mb1")]).expect("folders");
        do_save_messages(&conn, account, &[sample_message("e1", "mb1", "hi")]).expect("msg");
        do_save_body(
            &conn,
            account,
            "e1",
            "# body",
            "body",
            &[AttachmentData {
                filename: "file.txt".into(),
                mime_type: "text/plain".into(),
                data: b"data".to_vec(),
            }],
        )
        .expect("body");
        conn.execute(
            "INSERT INTO mailbox_coverage (account_id, mailbox_id, oldest_email_id, oldest_received_at, reached_end)
             VALUES (?1, 'mb1', NULL, NULL, 1)",
            [account],
        )
        .expect("coverage");
    }
    let attachments = |account: &str| -> i64 {
        conn.query_row(
            "SELECT COUNT(*) AS attachments FROM attachments WHERE account_id = ?1",
            [account],
            |row| row.get("attachments"),
        )
        .expect("count")
    };

    do_save_folders(&conn, "a", &[]).expect("save none");

    assert!(do_load_folders(&conn, "a").expect("folders").is_empty());
    assert!(
        do_load_messages(&conn, "a", "mb1", 50, 0)
            .expect("msgs")
            .is_empty()
    );
    assert!(do_load_body(&conn, "a", "e1").expect("body").is_none());
    assert_eq!(attachments("a"), 0);
    assert_eq!(
        do_get_coverage(&conn, "a", "mb1").expect("cov"),
        Coverage::Uncovered
    );

    assert_eq!(do_load_folders(&conn, "b").expect("folders").len(), 1);
    assert_eq!(
        do_load_messages(&conn, "b", "mb1", 50, 0)
            .expect("msgs")
            .len(),
        1
    );
    assert!(do_load_body(&conn, "b", "e1").expect("body").is_some());
    assert_eq!(attachments("b"), 1);
    assert_ne!(
        do_get_coverage(&conn, "b", "mb1").expect("cov"),
        Coverage::Uncovered
    );
}
