//! The bookkeeping behind copying drafts to the server (#10): what to push,
//! which attachments are uploaded, which server copy is current, and
//! drafts fetched from the server. The network side is `crate::engine::drafts`.

use rusqlite::{Connection, OptionalExtension, params};
use tokio::sync::oneshot;

use super::commands::CacheCmd;
use super::drafts::{do_load_draft, now_ms, sync_state};
use super::error::{CacheError, sqlite};
use super::handle::CacheHandle;
use crate::engine::drafts::{DraftId, ImportedDraft, Marked, PushPlan};

type Reply<T> = oneshot::Sender<Result<T, CacheError>>;

pub(super) enum DraftSyncCmd {
    Plan(DraftId, Reply<Option<PushPlan>>),
    RecordBlobs(DraftId, i64, Vec<Option<String>>, Reply<()>),
    MarkSynced(DraftId, String, i64, Reply<Marked>),
    FindByServerEmail(String, String, Reply<Option<DraftId>>),
    Import(Box<ImportedDraft>, Reply<DraftId>),
}

impl CacheHandle {
    pub(crate) async fn draft_push_plan(
        &self,
        id: DraftId,
    ) -> Result<Option<PushPlan>, CacheError> {
        self.ask(|reply| CacheCmd::DraftSync(DraftSyncCmd::Plan(id, reply)))
            .await
    }

    /// Record each attachment's blob (`None` forgets one), if the
    /// attachments are still the ones replaced at `attachments_at`.
    pub(crate) async fn record_draft_blobs(
        &self,
        id: DraftId,
        attachments_at: i64,
        blob_ids: Vec<Option<String>>,
    ) -> Result<(), CacheError> {
        self.ask(|reply| {
            CacheCmd::DraftSync(DraftSyncCmd::RecordBlobs(
                id,
                attachments_at,
                blob_ids,
                reply,
            ))
        })
        .await
    }

    /// Record `server_email_id` as the server copy of the draft as it was
    /// at `synced_at` (its `updated_at` when pushed), unless a push of the
    /// same or a newer version got there first. Pushes can overlap (an
    /// autosave still in flight when compose sends); only the newest is kept.
    pub(crate) async fn mark_draft_synced(
        &self,
        id: DraftId,
        server_email_id: String,
        synced_at: i64,
    ) -> Result<Marked, CacheError> {
        self.ask(|reply| {
            CacheCmd::DraftSync(DraftSyncCmd::MarkSynced(
                id,
                server_email_id,
                synced_at,
                reply,
            ))
        })
        .await
    }

    /// The local draft whose server copy is `email_id`, if any.
    pub(crate) async fn find_draft_by_server_email(
        &self,
        account_id: String,
        email_id: String,
    ) -> Result<Option<DraftId>, CacheError> {
        self.ask(|reply| {
            CacheCmd::DraftSync(DraftSyncCmd::FindByServerEmail(account_id, email_id, reply))
        })
        .await
    }

    /// Store a draft fetched from the server, synced. If one already has
    /// that server copy, that one's ID is returned and nothing changes.
    pub(crate) async fn import_draft(
        &self,
        imported: ImportedDraft,
    ) -> Result<DraftId, CacheError> {
        self.ask(|reply| CacheCmd::DraftSync(DraftSyncCmd::Import(Box::new(imported), reply)))
            .await
    }
}

pub(super) fn run(conn: &Connection, cmd: DraftSyncCmd) {
    match cmd {
        DraftSyncCmd::Plan(id, reply) => {
            let _ = reply.send(do_plan(conn, &id));
        }
        DraftSyncCmd::RecordBlobs(id, attachments_at, blob_ids, reply) => {
            let _ = reply.send(do_record_blobs(conn, &id, attachments_at, &blob_ids));
        }
        DraftSyncCmd::MarkSynced(id, server_email_id, synced_at, reply) => {
            let _ = reply.send(do_mark_synced(conn, &id, &server_email_id, synced_at));
        }
        DraftSyncCmd::FindByServerEmail(account_id, email_id, reply) => {
            let _ = reply.send(do_find_by_server_email(conn, &account_id, &email_id));
        }
        DraftSyncCmd::Import(imported, reply) => {
            let _ = reply.send(do_import(conn, &imported));
        }
    }
}

fn do_plan(conn: &Connection, id: &DraftId) -> Result<Option<PushPlan>, CacheError> {
    let Some(saved) = do_load_draft(conn, id)? else {
        return Ok(None);
    };
    let attachments_at = conn
        .query_row(
            "SELECT attachments_at FROM drafts.draft WHERE draft_id = ?1",
            [id.as_str()],
            |row| row.get("attachments_at"),
        )
        .map_err(sqlite("Draft plan error"))?;
    let blob_ids = conn
        .prepare("SELECT blob_id FROM drafts.draft_attachment WHERE draft_id = ?1 ORDER BY idx")
        .and_then(|mut stmt| {
            stmt.query_map([id.as_str()], |row| row.get("blob_id"))?
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .map_err(sqlite("Draft plan error"))?;
    Ok(Some(PushPlan {
        saved,
        attachments_at,
        blob_ids,
    }))
}

fn do_record_blobs(
    conn: &Connection,
    id: &DraftId,
    attachments_at: i64,
    blob_ids: &[Option<String>],
) -> Result<(), CacheError> {
    let tx = conn
        .unchecked_transaction()
        .map_err(sqlite("Draft tx error"))?;
    for (idx, blob_id) in blob_ids.iter().enumerate() {
        tx.execute(
            "UPDATE drafts.draft_attachment SET blob_id = ?3
             WHERE draft_id = ?1 AND idx = ?2 AND EXISTS (
                 SELECT 1 FROM drafts.draft WHERE draft_id = ?1 AND attachments_at = ?4)",
            params![id.as_str(), idx, blob_id, attachments_at],
        )
        .map_err(sqlite("Draft blob record error"))?;
    }
    tx.commit().map_err(sqlite("Draft tx commit error"))
}

fn do_mark_synced(
    conn: &Connection,
    id: &DraftId,
    server_email_id: &str,
    synced_at: i64,
) -> Result<Marked, CacheError> {
    let tx = conn
        .unchecked_transaction()
        .map_err(sqlite("Draft tx error"))?;
    let current: Option<(Option<String>, Option<i64>, i64)> = tx
        .query_row(
            "SELECT server_email_id, synced_at, updated_at FROM drafts.draft WHERE draft_id = ?1",
            [id.as_str()],
            |row| {
                Ok((
                    row.get("server_email_id")?,
                    row.get("synced_at")?,
                    row.get("updated_at")?,
                ))
            },
        )
        .optional()
        .map_err(sqlite("Draft sync record error"))?;
    let Some((recorded, recorded_at, updated_at)) = current else {
        return Ok(Marked::Gone);
    };
    if recorded_at.is_some_and(|at| at >= synced_at) {
        return Ok(Marked::Stale(sync_state(recorded, recorded_at, updated_at)));
    }
    tx.execute(
        "UPDATE drafts.draft SET server_email_id = ?2, synced_at = ?3 WHERE draft_id = ?1",
        params![id.as_str(), server_email_id, synced_at],
    )
    .map_err(sqlite("Draft sync record error"))?;
    tx.commit().map_err(sqlite("Draft tx commit error"))?;
    Ok(Marked::Recorded {
        sync: sync_state(
            Some(server_email_id.to_owned()),
            Some(synced_at),
            updated_at,
        ),
        superseded: recorded,
    })
}

fn do_find_by_server_email(
    conn: &Connection,
    account_id: &str,
    email_id: &str,
) -> Result<Option<DraftId>, CacheError> {
    conn.query_row(
        "SELECT draft_id FROM drafts.draft WHERE account_id = ?1 AND server_email_id = ?2",
        [account_id, email_id],
        |row| Ok(DraftId(row.get("draft_id")?)),
    )
    .optional()
    .map_err(sqlite("Draft lookup error"))
}

fn do_import(conn: &Connection, imported: &ImportedDraft) -> Result<DraftId, CacheError> {
    let d = &imported.draft;
    if let Some(existing) = do_find_by_server_email(conn, &d.account_id, &imported.server_email_id)?
    {
        return Ok(existing);
    }
    let tx = conn
        .unchecked_transaction()
        .map_err(sqlite("Draft tx error"))?;
    let now = now_ms();
    tx.execute(
        "INSERT INTO drafts.draft (draft_id, account_id, from_addr, to_addrs, cc_addrs, subject,
             body, in_reply_to, reference_ids, server_email_id, updated_at, synced_at,
             attachments_at, bcc_addrs)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11, ?11, ?12)",
        params![
            d.id.as_str(),
            d.account_id,
            d.from,
            d.to,
            d.cc,
            d.subject,
            d.body,
            d.in_reply_to,
            d.references,
            imported.server_email_id,
            now,
            d.bcc,
        ],
    )
    .map_err(sqlite("Draft import error"))?;
    for (idx, (a, blob_id)) in imported.attachments.iter().enumerate() {
        tx.execute(
            "INSERT INTO drafts.draft_attachment (draft_id, idx, filename, mime_type, data, blob_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![d.id.as_str(), idx, a.filename, a.mime_type, a.data, blob_id],
        )
        .map_err(sqlite("Draft import error"))?;
    }
    tx.commit().map_err(sqlite("Draft tx commit error"))?;
    Ok(d.id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::drafts::{Draft, DraftSync};
    use crate::engine::store::drafts::do_save_draft;
    use crate::engine::store::schema::migrated_in_memory;

    fn saved(conn: &Connection) -> (DraftId, i64) {
        let id = DraftId("d1".into());
        let draft = Draft {
            id: id.clone(),
            account_id: "a".into(),
            from: String::new(),
            to: String::new(),
            cc: String::new(),
            bcc: String::new(),
            subject: "s".into(),
            body: "b".into(),
            in_reply_to: None,
            references: None,
            responds_to: None,
        };
        do_save_draft(conn, &draft).expect("save");
        let updated_at = do_load_draft(conn, &id)
            .expect("load")
            .expect("saved")
            .updated_at;
        (id, updated_at)
    }

    #[test]
    fn the_newest_push_is_kept_and_an_older_one_is_stale() {
        let conn = migrated_in_memory();
        let (id, v1) = saved(&conn);

        let Marked::Recorded { sync, superseded } =
            do_mark_synced(&conn, &id, "e1", v1).expect("mark")
        else {
            panic!("the first push is recorded");
        };
        assert_eq!(
            sync,
            DraftSync::Synced {
                server_email_id: "e1".into()
            }
        );
        assert_eq!(superseded, None);

        // An overlapping push of the same version lost the race.
        let Marked::Stale(sync) = do_mark_synced(&conn, &id, "e2", v1).expect("mark") else {
            panic!("a push of the same version is stale");
        };
        assert_eq!(
            sync,
            DraftSync::Synced {
                server_email_id: "e1".into()
            }
        );

        // A newer version replaces it and names the copy it supersedes.
        let Marked::Recorded { superseded, .. } =
            do_mark_synced(&conn, &id, "e3", v1 + 5).expect("mark")
        else {
            panic!("a newer push is recorded");
        };
        assert_eq!(superseded.as_deref(), Some("e1"));
        let Marked::Stale(_) = do_mark_synced(&conn, &id, "e4", v1 + 1).expect("mark") else {
            panic!("an older push finishing late is stale");
        };
        assert!(matches!(
            do_mark_synced(&conn, &DraftId("gone".into()), "e5", v1).expect("mark"),
            Marked::Gone
        ));
    }

    /// A draft fetched from the server (#159: only the interop suites ran
    /// these statements): stored synced with its attachments and their
    /// blobs, found by its server copy, imported once, and its blobs
    /// recorded only against the attachments they were uploaded for.
    #[test]
    fn an_imported_draft_is_found_by_its_server_copy_and_keeps_its_blobs() {
        use crate::engine::models::AttachmentData;

        let conn = migrated_in_memory();
        let file = |name: &str| AttachmentData {
            filename: name.into(),
            mime_type: "text/plain".into(),
            data: name.as_bytes().to_vec(),
        };
        let draft = |id: &str| Draft {
            id: DraftId(id.into()),
            account_id: "a".into(),
            from: "me@example.com".into(),
            to: "bob@example.com".into(),
            cc: String::new(),
            bcc: String::new(),
            subject: "From the phone".into(),
            body: "b".into(),
            in_reply_to: Some("<m1@example.com>".into()),
            references: None,
            responds_to: None,
        };
        let imported = |id: &str| ImportedDraft {
            draft: draft(id),
            attachments: vec![(file("a.txt"), "B1".into()), (file("b.txt"), "B2".into())],
            server_email_id: "M7".into(),
        };
        let id = DraftId("d2".into());

        assert_eq!(do_import(&conn, &imported("d2")).expect("import"), id);

        let found = do_find_by_server_email(&conn, "a", "M7").expect("find");
        assert_eq!(found, Some(id.clone()));
        let elsewhere = do_find_by_server_email(&conn, "b", "M7").expect("find");
        assert_eq!(elsewhere, None, "another account's copy");
        let saved = do_load_draft(&conn, &id).expect("load").expect("saved");
        assert_eq!(saved.draft.subject, "From the phone");
        assert_eq!(saved.draft.in_reply_to.as_deref(), Some("<m1@example.com>"));
        assert_eq!(saved.attachments, vec![file("a.txt"), file("b.txt")]);
        assert_eq!(
            saved.sync,
            DraftSync::Synced {
                server_email_id: "M7".into()
            }
        );

        // The same server copy again: the draft already here, unchanged.
        assert_eq!(do_import(&conn, &imported("d3")).expect("again"), id);
        assert!(
            do_load_draft(&conn, &DraftId("d3".into()))
                .expect("load")
                .is_none()
        );

        let plan = do_plan(&conn, &id).expect("plan").expect("planned");
        assert_eq!(plan.blob_ids, [Some("B1".into()), Some("B2".into())]);
        // Blobs uploaded for attachments since replaced aren't recorded.
        do_record_blobs(&conn, &id, plan.attachments_at - 1, &[None, None]).expect("stale");
        let unchanged = do_plan(&conn, &id).expect("plan").expect("planned");
        assert_eq!(unchanged.blob_ids, plan.blob_ids);
        do_record_blobs(&conn, &id, plan.attachments_at, &[None, Some("B3".into())])
            .expect("record");
        let recorded = do_plan(&conn, &id).expect("plan").expect("planned");
        assert_eq!(recorded.blob_ids, [None, Some("B3".into())]);
    }
}
