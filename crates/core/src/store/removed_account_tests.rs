//! A removed account stays removed (#259): its rows are deleted, and any
//! written for it afterwards in this process are refused.

use super::*;
use crate::engine::models::Folder;
use crate::engine::store::folder_queries::{
    do_get_state, do_load_folders, do_save_folders, do_save_folders_and_set_state,
};
use crate::engine::store::schema::migrated_in_memory;
use crate::engine::store::state_base::StateBase;

fn inbox() -> Folder {
    Folder {
        parent_id: None,
        rights: Default::default(),
        name: "Inbox".into(),
        path: "Inbox".into(),
        unread_count: 0,
        total_count: 0,
        mailbox_id: "inbox".into(),
        role: Some("inbox".into()),
        sort_order: 0,
    }
}

/// The mechanical gate: a new table holding an account's rows is cleared
/// with the account, and guarded against a late write, or this fails.
#[test]
fn every_account_table_is_cleared_and_guarded() {
    let conn = migrated_in_memory();
    let mut with_account = Vec::new();
    for schema in ["main", "drafts"] {
        let tables: Vec<String> = conn
            .prepare(&format!(
                "SELECT name FROM {schema}.sqlite_master WHERE type = 'table'"
            ))
            .and_then(|mut stmt| stmt.query_map([], |row| row.get("name"))?.collect())
            .expect("tables");
        for table in tables {
            let has_account: bool = conn
                .query_row(
                    &format!(
                        "SELECT count(*) > 0 AS has_account FROM pragma_table_info('{table}', '{schema}')
                         WHERE name = 'account_id'"
                    ),
                    [],
                    |row| row.get("has_account"),
                )
                .expect("columns");
            if has_account {
                with_account.push(match schema {
                    "main" => table,
                    _ => format!("{schema}.{table}"),
                });
            }
        }
    }
    with_account.sort();
    let mut listed: Vec<String> = ACCOUNT_TABLES.iter().map(|t| (*t).to_owned()).collect();
    listed.sort();
    assert_eq!(with_account, listed);
}

#[test]
fn a_write_for_a_removed_account_is_refused_and_others_go_on() {
    let conn = migrated_in_memory();
    do_save_folders(&conn, "a", &[inbox()]).expect("save a");
    do_remove_account(&conn, "a").expect("remove a");

    let late = do_save_folders_and_set_state(&conn, "a", &[inbox()], &StateBase(None), "m2");
    assert!(matches!(late, Err(CacheError::AccountRemoved)), "{late:?}");
    assert!(do_load_folders(&conn, "a").expect("a").is_empty());
    assert_eq!(do_get_state(&conn, "a", "Mailbox").expect("state"), None);

    do_save_folders_and_set_state(&conn, "b", &[inbox()], &StateBase(None), "m1").expect("save b");
    assert_eq!(do_load_folders(&conn, "b").expect("b").len(), 1);
    // Removing another account, or the same one again, keeps both refused.
    do_remove_account(&conn, "b").expect("remove b");
    do_remove_account(&conn, "a").expect("remove a again");
    assert!(do_save_folders(&conn, "b", &[inbox()]).is_err());
}

#[test]
fn removing_an_account_clears_its_thread_index() {
    // The gate's first find: `mailbox_threads` was left behind.
    let conn = migrated_in_memory();
    conn.execute(
        "INSERT INTO mailbox_threads (account_id, mailbox_id, thread_key, latest_ts)
         VALUES ('a', 'inbox', 't1', 1), ('b', 'inbox', 't1', 1)",
        [],
    )
    .expect("seed");
    do_remove_account(&conn, "a").expect("remove");
    let left = |account: &str| -> i64 {
        conn.query_row(
            "SELECT count(*) AS threads FROM mailbox_threads WHERE account_id = ?1",
            [account],
            |row| row.get("threads"),
        )
        .expect("count")
    };
    assert_eq!((left("a"), left("b")), (0, 1));
}
