use rusqlite::Connection;

use super::*;
use crate::engine::store::accounts::do_remove_account;
use crate::engine::store::schema::migrated_in_memory;

fn draft(id: &str, account_id: &str, subject: &str) -> Draft {
    Draft {
        id: DraftId(id.into()),
        account_id: account_id.into(),
        from: "me@example.com".into(),
        to: "you@example.com, Them <them@example.com>".into(),
        cc: String::new(),
        bcc: "Boss <boss@example.com>".into(),
        subject: subject.into(),
        body: "Half a thought".into(),
        in_reply_to: Some("<parent@example.com>".into()),
        references: Some("<root@example.com> <parent@example.com>".into()),
        responds_to: None,
    }
}

fn attachment(name: &str, len: usize) -> AttachmentData {
    AttachmentData {
        filename: name.into(),
        mime_type: "application/octet-stream".into(),
        data: vec![7; len],
    }
}

fn load(conn: &Connection, id: &str) -> SavedDraft {
    do_load_draft(conn, &DraftId(id.into()))
        .expect("load")
        .expect("saved")
}

/// What step 2's sync will record: the server copy, current as of now.
fn mark_synced(conn: &Connection, id: &str, server_email_id: &str) {
    conn.execute(
        "UPDATE drafts.draft SET server_email_id = ?2, synced_at = updated_at WHERE draft_id = ?1",
        [id, server_email_id],
    )
    .expect("mark synced");
}

#[test]
fn a_saved_draft_loads_back_as_typed() {
    let conn = migrated_in_memory();
    let d = draft("d1", "a", "Hello");
    do_save_draft(&conn, &d).expect("save");

    let saved = load(&conn, "d1");
    assert_eq!(saved.draft, d);
    assert!(saved.attachments.is_empty());
    assert_eq!(saved.sync, DraftSync::LocalOnly);
    assert!(
        do_load_draft(&conn, &DraftId("nope".into()))
            .expect("load")
            .is_none()
    );
}

#[test]
fn the_message_a_draft_answers_loads_back_and_saving_again_replaces_it() {
    let conn = migrated_in_memory();
    let mut d = draft("d1", "a", "Re: Plans");
    d.responds_to = Some(RespondsTo::Reply {
        email_id: "M1".into(),
    });
    do_save_draft(&conn, &d).expect("save");
    assert_eq!(load(&conn, "d1").draft.responds_to, d.responds_to);

    d.responds_to = Some(RespondsTo::Forward {
        email_id: "M2".into(),
    });
    do_save_draft(&conn, &d).expect("save");
    assert_eq!(load(&conn, "d1").draft.responds_to, d.responds_to);

    d.responds_to = None;
    do_save_draft(&conn, &d).expect("save");
    assert_eq!(load(&conn, "d1").draft.responds_to, None);
}

#[test]
fn saving_again_replaces_the_content_and_moves_updated_at_forward() {
    let conn = migrated_in_memory();
    do_save_draft(&conn, &draft("d1", "a", "First")).expect("save");
    let first = load(&conn, "d1").updated_at;

    do_save_draft(&conn, &draft("d1", "a", "Second")).expect("save again");
    let saved = load(&conn, "d1");
    assert_eq!(saved.draft.subject, "Second");
    assert!(saved.updated_at > first, "even within one millisecond");
}

#[test]
fn a_draft_stays_with_its_account() {
    let conn = migrated_in_memory();
    do_save_draft(&conn, &draft("d1", "a", "Mine")).expect("save");
    let Err(CacheError::Invalid(_)) = do_save_draft(&conn, &draft("d1", "b", "Taken")) else {
        panic!("saving under another account is refused");
    };
    assert_eq!(load(&conn, "d1").draft.account_id, "a");
}

#[test]
fn an_edit_after_a_sync_leaves_the_server_copy_behind() {
    let conn = migrated_in_memory();
    do_save_draft(&conn, &draft("d1", "a", "Hello")).expect("save");
    mark_synced(&conn, "d1", "e1");
    assert_eq!(
        load(&conn, "d1").sync,
        DraftSync::Synced {
            server_email_id: "e1".into()
        }
    );

    do_save_draft(&conn, &draft("d1", "a", "Hello again")).expect("edit");
    assert_eq!(
        load(&conn, "d1").sync,
        DraftSync::Behind {
            server_email_id: "e1".into()
        }
    );
}

#[test]
fn attachments_are_replaced_whole_and_kept_across_content_saves() {
    let conn = migrated_in_memory();
    let id = DraftId("d1".into());
    do_save_draft(&conn, &draft("d1", "a", "Files")).expect("save");
    do_set_attachments(
        &conn,
        &id,
        &[attachment("a.bin", 3), attachment("b.bin", 5)],
    )
    .expect("attach");
    do_set_attachments(&conn, &id, &[attachment("c.bin", 2)]).expect("replace");
    do_save_draft(&conn, &draft("d1", "a", "Files, edited")).expect("save");

    assert_eq!(load(&conn, "d1").attachments, vec![attachment("c.bin", 2)]);
}

#[test]
fn attachments_need_a_saved_draft_and_room() {
    let conn = migrated_in_memory();
    let Err(CacheError::Invalid(_)) =
        do_set_attachments(&conn, &DraftId("nope".into()), &[attachment("a", 1)])
    else {
        panic!("no draft, no attachments");
    };

    do_save_draft(&conn, &draft("d1", "a", "Big")).expect("save");
    let id = DraftId("d1".into());
    let Err(CacheError::Invalid(_)) =
        do_set_attachments(&conn, &id, &[attachment("big", MAX_ATTACHMENT_BYTES + 1)])
    else {
        panic!("over the limit is refused");
    };
    assert!(load(&conn, "d1").attachments.is_empty());
}

#[test]
fn the_list_is_per_account_and_newest_first() {
    let conn = migrated_in_memory();
    do_save_draft(&conn, &draft("old", "a", "Old")).expect("save");
    do_save_draft(&conn, &draft("other", "b", "Other account")).expect("save");
    do_save_draft(&conn, &draft("new", "a", "New")).expect("save");
    do_save_draft(&conn, &draft("old", "a", "Old, edited last")).expect("save");

    let list = do_list_drafts(&conn, "a").expect("list");
    let subjects: Vec<_> = list.iter().map(|d| d.subject.as_str()).collect();
    assert_eq!(subjects, ["Old, edited last", "New"]);
    assert_eq!(list[0].to, "you@example.com, Them <them@example.com>");
    assert_eq!(list[0].sync, DraftSync::LocalOnly);
}

#[test]
fn discard_deletes_the_draft_and_names_its_server_copy() {
    let conn = migrated_in_memory();
    let id = DraftId("d1".into());
    do_save_draft(&conn, &draft("d1", "a", "Bye")).expect("save");
    do_set_attachments(&conn, &id, &[attachment("a", 1)]).expect("attach");
    mark_synced(&conn, "d1", "e1");

    assert_eq!(
        do_discard_draft(&conn, &id).expect("discard"),
        Some("e1".into())
    );
    assert!(do_load_draft(&conn, &id).expect("load").is_none());
    let left: i64 = conn
        .query_row(
            "SELECT COUNT(*) AS attachments FROM drafts.draft_attachment",
            [],
            |r| r.get("attachments"),
        )
        .expect("count");
    assert_eq!(left, 0, "attachments go with the draft");
    assert_eq!(do_discard_draft(&conn, &id).expect("discard again"), None);

    do_save_draft(&conn, &draft("d2", "a", "Never synced")).expect("save");
    assert_eq!(
        do_discard_draft(&conn, &DraftId("d2".into())).expect("discard"),
        None
    );
}

#[test]
fn removing_an_account_removes_its_drafts() {
    let conn = migrated_in_memory();
    do_save_draft(&conn, &draft("d1", "a", "Gone")).expect("save");
    do_save_draft(&conn, &draft("d2", "b", "Stays")).expect("save");
    do_remove_account(&conn, "a").expect("remove");

    assert!(do_list_drafts(&conn, "a").expect("list").is_empty());
    assert_eq!(do_list_drafts(&conn, "b").expect("list").len(), 1);
}

#[tokio::test]
async fn the_handle_round_trips_a_draft() {
    let cache = CacheHandle::open_in_memory().expect("open");
    let d = draft("d1", "a", "Via the handle");
    cache.save_draft(d.clone()).await.expect("save");
    cache
        .set_draft_attachments(d.id.clone(), vec![attachment("a", 1)])
        .await
        .expect("attach");

    let saved = cache
        .load_draft(d.id.clone())
        .await
        .expect("load")
        .expect("saved");
    assert_eq!(saved.draft, d);
    assert_eq!(saved.attachments.len(), 1);
    assert_eq!(cache.list_drafts("a".into()).await.expect("list").len(), 1);
    assert_eq!(cache.discard_draft(d.id).await.expect("discard"), None);
}

#[tokio::test]
async fn a_newer_apps_cache_is_left_alone_and_drafts_stay() {
    let dir = std::env::temp_dir().join(format!("nm-drafts-{}", DraftId::new().as_str()));
    let d = draft("d1", "a", "Survives");
    {
        let cache = CacheHandle::open_in(&dir, "t").expect("open");
        cache.save_draft(d.clone()).await.expect("save");
    }
    let newer = Connection::open(dir.join("cache-t.db")).expect("open cache file");
    newer
        .pragma_update(None, "user_version", 999)
        .expect("pretend a newer app wrote it");
    drop(newer);

    let cache = CacheHandle::open_in(&dir, "t").expect("reopen");
    let saved = cache.load_draft(d.id.clone()).await.expect("load");
    assert_eq!(saved.map(|s| s.draft), Some(d));
    let names: Vec<String> = std::fs::read_dir(&dir)
        .expect("read dir")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        !names.iter().any(|n| n.contains(".broken-")),
        "a newer app's cache is never set aside: {names:?}"
    );
    drop(cache);
    let newer = Connection::open(dir.join("cache-t.db")).expect("open cache file");
    let version: usize = newer
        .pragma_query_value(None, "user_version", |row| row.get("user_version"))
        .expect("version");
    assert_eq!(version, 999, "and left as the newer app wrote it");
    drop(newer);
    let _ = std::fs::remove_dir_all(&dir);
}
