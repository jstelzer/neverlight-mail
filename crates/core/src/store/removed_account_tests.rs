//! A removed account stays removed (#259): its rows are deleted, and any
//! written for it afterwards are refused, in every process (#306).

use super::*;
use crate::engine::drafts::{Draft, DraftId};
use crate::engine::models::Folder;
use crate::engine::store::CacheHandle;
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

    for table in ACCOUNT_TABLES {
        let (schema, table) = table.split_once('.').unwrap_or(("main", table));
        let guarded: bool = conn
            .query_row(
                &format!(
                    "SELECT count(*) = 1 AS guarded FROM {schema}.sqlite_master
                     WHERE type = 'trigger' AND name = 'removed_{table}' AND tbl_name = ?1"
                ),
                [table],
                |row| row.get("guarded"),
            )
            .expect("triggers");
        assert!(guarded, "{schema}.{table} takes a removed account's rows");
    }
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

/// Two processes on one cache (#306, tla/Removal.tla): two handles on the
/// same files, each with its own connection, as two processes have.
struct Shared {
    dir: std::path::PathBuf,
    remover: CacheHandle,
    other: CacheHandle,
}

impl Shared {
    fn open() -> Shared {
        let dir = std::env::temp_dir().join(format!("nm-removed-{}", DraftId::new().as_str()));
        let open = || CacheHandle::open_in(&dir, "t").expect("open");
        let (remover, other) = (open(), open());
        Shared {
            dir,
            remover,
            other,
        }
    }

    async fn remove(&self) {
        self.remover
            .remove_account("a".into())
            .await
            .expect("remove");
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn draft() -> Draft {
    Draft {
        id: DraftId::new(),
        account_id: "a".into(),
        from: "me@example.com".into(),
        to: "you@example.com".into(),
        cc: String::new(),
        bcc: String::new(),
        subject: "s".into(),
        body: "b".into(),
        in_reply_to: None,
        references: None,
        responds_to: None,
    }
}

/// The next sync elsewhere finds no state, so it's a new account's first
/// as far as the state check can tell.
#[tokio::test]
async fn a_first_sync_in_another_process_doesnt_bring_the_account_back() {
    let shared = Shared::open();
    let save = |cache: CacheHandle, base: Option<&str>| {
        let base = StateBase(base.map(str::to_owned));
        async move {
            cache
                .save_folders_and_set_state("a".into(), vec![inbox()], base, "m1".into())
                .await
        }
    };
    save(shared.other.clone(), None).await.expect("synced");
    shared.remove().await;

    let late = save(shared.other.clone(), None).await;
    let folders = shared.other.load_folders("a".into()).await.expect("load");
    assert!(folders.is_empty(), "the account's folders came back");
    assert!(matches!(late, Err(CacheError::AccountRemoved)), "{late:?}");
}

/// A composer open elsewhere saves its draft, and a push notes a copy.
#[tokio::test]
async fn a_draft_saved_in_another_process_doesnt_come_back() {
    let shared = Shared::open();
    let draft = draft();
    let id = draft.id.clone();
    shared.other.save_draft(draft.clone()).await.expect("saved");
    shared.remove().await;

    let late = shared.other.save_draft(draft).await;
    let queued = shared
        .other
        .outbox_queue(id.clone(), 1)
        .await
        .expect("queue");
    assert!(!queued, "a removed account's message was queued to send");
    assert!(matches!(late, Err(CacheError::AccountRemoved)), "{late:?}");
    let noted = shared
        .other
        .note_draft_copy(id, "a".into(), "<m@example.com>".into(), 1)
        .await;
    assert!(
        matches!(noted, Err(CacheError::AccountRemoved)),
        "{noted:?}"
    );
}

/// A send claimed elsewhere stops at its last check before submitting.
#[tokio::test]
async fn a_send_claimed_in_another_process_loses_its_claim() {
    let shared = Shared::open();
    let draft = draft();
    let id = draft.id.clone();
    shared.other.save_draft(draft).await.expect("saved");
    assert!(
        shared
            .other
            .outbox_queue(id.clone(), 1)
            .await
            .expect("queue")
    );
    assert!(
        shared
            .other
            .outbox_claim(id.clone(), 2, 0)
            .await
            .expect("claim")
    );
    shared.remove().await;
    assert!(!shared.other.outbox_renew(id, 2, 3).await.expect("renew"));
}

/// Nor does a process that opens the cache later bring it back.
#[tokio::test]
async fn a_removed_account_is_refused_after_a_reopen() {
    let shared = Shared::open();
    shared.remove().await;
    let later = CacheHandle::open_in(&shared.dir, "t").expect("reopen");
    let late = later.save_draft(draft()).await;
    assert!(matches!(late, Err(CacheError::AccountRemoved)), "{late:?}");
}
