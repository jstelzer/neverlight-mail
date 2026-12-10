//! The bookkeeping behind copying drafts to the server (#10): what to push,
//! which attachments are uploaded, which server copy is current, and
//! drafts fetched from the server. The network side is `crate::drafts`.

use rusqlite::{params, Connection, OptionalExtension};
use tokio::sync::oneshot;

use super::commands::CacheCmd;
use super::drafts::{do_load_draft, now_ms, sync_state};
use super::error::{sqlite, CacheError};
use super::handle::CacheHandle;
use crate::drafts::{DraftId, DraftSync, ImportedDraft, PushPlan};

type Reply<T> = oneshot::Sender<Result<T, CacheError>>;

pub(super) enum DraftSyncCmd {
    Plan(DraftId, Reply<Option<PushPlan>>),
    RecordBlobs(DraftId, i64, Vec<Option<String>>, Reply<()>),
    MarkSynced(DraftId, String, i64, Reply<Option<DraftSync>>),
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
    /// at `synced_at` (its `updated_at` when pushed). Returns where the draft
    /// now stands, or `None` if it was discarded meanwhile.
    pub(crate) async fn mark_draft_synced(
        &self,
        id: DraftId,
        server_email_id: String,
        synced_at: i64,
    ) -> Result<Option<DraftSync>, CacheError> {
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
            |row| row.get(0),
        )
        .map_err(sqlite("Draft plan error"))?;
    let blob_ids = conn
        .prepare("SELECT blob_id FROM drafts.draft_attachment WHERE draft_id = ?1 ORDER BY idx")
        .and_then(|mut stmt| {
            stmt.query_map([id.as_str()], |row| row.get(0))?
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
) -> Result<Option<DraftSync>, CacheError> {
    conn.query_row(
        "UPDATE drafts.draft SET server_email_id = ?2, synced_at = ?3 WHERE draft_id = ?1
         RETURNING server_email_id, synced_at, updated_at",
        params![id.as_str(), server_email_id, synced_at],
        |row| Ok(sync_state(row.get(0)?, row.get(1)?, row.get(2)?)),
    )
    .optional()
    .map_err(sqlite("Draft sync record error"))
}

fn do_find_by_server_email(
    conn: &Connection,
    account_id: &str,
    email_id: &str,
) -> Result<Option<DraftId>, CacheError> {
    conn.query_row(
        "SELECT draft_id FROM drafts.draft WHERE account_id = ?1 AND server_email_id = ?2",
        [account_id, email_id],
        |row| Ok(DraftId(row.get(0)?)),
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
             attachments_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11, ?11)",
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
