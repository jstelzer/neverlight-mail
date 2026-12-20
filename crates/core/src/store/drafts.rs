//! Drafts in the attached `drafts` database (#10): the `CacheHandle`
//! methods, their commands, and the queries behind them.

use rusqlite::{Connection, OptionalExtension, params};
use tokio::sync::oneshot;

use super::commands::CacheCmd;
use super::error::{CacheError, sqlite};
use super::handle::CacheHandle;
use crate::engine::drafts::{
    Draft, DraftId, DraftSummary, DraftSync, MAX_ATTACHMENT_BYTES, RespondsTo, SavedDraft,
};
use crate::engine::models::AttachmentData;

type Reply<T> = oneshot::Sender<Result<T, CacheError>>;

pub(super) enum DraftCmd {
    Save(Box<Draft>, Reply<()>),
    SetAttachments(DraftId, Vec<AttachmentData>, Reply<()>),
    Load(DraftId, Reply<Option<SavedDraft>>),
    List(String, Reply<Vec<DraftSummary>>),
    Discard(DraftId, Reply<Option<String>>),
}

impl CacheHandle {
    /// Save a draft's content, creating it on first save. Attachments are
    /// kept. A draft stays with the account it was started in: saving it
    /// under another is refused (start a new draft instead).
    pub async fn save_draft(&self, draft: Draft) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::Drafts(DraftCmd::Save(Box::new(draft), reply)))
            .await
    }

    /// Replace a saved draft's attachments; at most `MAX_ATTACHMENT_BYTES`.
    pub async fn set_draft_attachments(
        &self,
        id: DraftId,
        attachments: Vec<AttachmentData>,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::Drafts(DraftCmd::SetAttachments(id, attachments, reply)))
            .await
    }

    pub async fn load_draft(&self, id: DraftId) -> Result<Option<SavedDraft>, CacheError> {
        self.ask(|reply| CacheCmd::Drafts(DraftCmd::Load(id, reply)))
            .await
    }

    /// An account's drafts, most recently edited first.
    pub async fn list_drafts(&self, account_id: String) -> Result<Vec<DraftSummary>, CacheError> {
        self.ask(|reply| CacheCmd::Drafts(DraftCmd::List(account_id, reply)))
            .await
    }

    /// Delete a draft and its attachments. Returns the email ID of its
    /// server copy, if it had one, for the caller to destroy.
    pub async fn discard_draft(&self, id: DraftId) -> Result<Option<String>, CacheError> {
        self.ask(|reply| CacheCmd::Drafts(DraftCmd::Discard(id, reply)))
            .await
    }
}

pub(super) fn run(conn: &Connection, cmd: DraftCmd) {
    match cmd {
        DraftCmd::Save(draft, reply) => {
            let _ = reply.send(do_save_draft(conn, &draft));
        }
        DraftCmd::SetAttachments(id, attachments, reply) => {
            let _ = reply.send(do_set_attachments(conn, &id, &attachments));
        }
        DraftCmd::Load(id, reply) => {
            let _ = reply.send(do_load_draft(conn, &id));
        }
        DraftCmd::List(account_id, reply) => {
            let _ = reply.send(do_list_drafts(conn, &account_id));
        }
        DraftCmd::Discard(id, reply) => {
            let _ = reply.send(do_discard_draft(conn, &id));
        }
    }
}

pub(super) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

fn responds_how(r: &RespondsTo) -> &'static str {
    match r {
        RespondsTo::Reply { .. } => "reply",
        RespondsTo::Forward { .. } => "forward",
    }
}

/// The stored columns back into a [`RespondsTo`]. Anything else is no
/// original: the draft still sends, just without marking one.
fn responds_to(email_id: Option<String>, how: Option<String>) -> Option<RespondsTo> {
    let email_id = email_id?;
    match how.as_deref() {
        Some("reply") => Some(RespondsTo::Reply { email_id }),
        Some("forward") => Some(RespondsTo::Forward { email_id }),
        _ => None,
    }
}

/// `updated_at` only moves forward, so an edit is always newer than the last
/// sync even within one millisecond.
pub(super) fn do_save_draft(conn: &Connection, d: &Draft) -> Result<(), CacheError> {
    let changed = conn
        .execute(
            "INSERT INTO drafts.draft (draft_id, account_id, from_addr, to_addrs, cc_addrs,
                 subject, body, in_reply_to, reference_ids, responds_to, responds_how,
                 updated_at, bcc_addrs)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
             ON CONFLICT (draft_id) DO UPDATE SET
                 from_addr = excluded.from_addr, to_addrs = excluded.to_addrs,
                 cc_addrs = excluded.cc_addrs, bcc_addrs = excluded.bcc_addrs,
                 subject = excluded.subject,
                 body = excluded.body, in_reply_to = excluded.in_reply_to,
                 reference_ids = excluded.reference_ids,
                 responds_to = excluded.responds_to, responds_how = excluded.responds_how,
                 updated_at = MAX(excluded.updated_at, draft.updated_at + 1)
             WHERE draft.account_id = excluded.account_id",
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
                d.responds_to.as_ref().map(RespondsTo::email_id),
                d.responds_to.as_ref().map(responds_how),
                now_ms(),
                d.bcc,
            ],
        )
        .map_err(sqlite("Draft save error"))?;
    match changed {
        0 => Err(CacheError::Invalid(format!(
            "Draft {} belongs to another account",
            d.id.as_str()
        ))),
        _ => Ok(()),
    }
}

fn do_set_attachments(
    conn: &Connection,
    id: &DraftId,
    attachments: &[AttachmentData],
) -> Result<(), CacheError> {
    let total: usize = attachments.iter().map(|a| a.data.len()).sum();
    if total > MAX_ATTACHMENT_BYTES {
        return Err(CacheError::Invalid(format!(
            "Attachments are {} MB; a draft keeps at most {} MB",
            total.div_ceil(1024 * 1024),
            MAX_ATTACHMENT_BYTES / (1024 * 1024)
        )));
    }
    let tx = conn
        .unchecked_transaction()
        .map_err(sqlite("Draft tx error"))?;
    let found = tx
        .execute(
            "UPDATE drafts.draft SET updated_at = MAX(?2, updated_at + 1),
                 attachments_at = MAX(?2, updated_at + 1) WHERE draft_id = ?1",
            params![id.as_str(), now_ms()],
        )
        .map_err(sqlite("Draft attachment save error"))?;
    if found == 0 {
        return Err(CacheError::Invalid(format!("No draft {}", id.as_str())));
    }
    tx.execute(
        "DELETE FROM drafts.draft_attachment WHERE draft_id = ?1",
        [id.as_str()],
    )
    .map_err(sqlite("Draft attachment save error"))?;
    for (idx, a) in attachments.iter().enumerate() {
        tx.execute(
            "INSERT INTO drafts.draft_attachment (draft_id, idx, filename, mime_type, data)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id.as_str(), idx, a.filename, a.mime_type, a.data],
        )
        .map_err(sqlite("Draft attachment save error"))?;
    }
    tx.commit().map_err(sqlite("Draft tx commit error"))
}

pub(super) fn sync_state(
    server_email_id: Option<String>,
    synced_at: Option<i64>,
    updated_at: i64,
) -> DraftSync {
    match (server_email_id, synced_at) {
        (Some(server_email_id), Some(at)) if at >= updated_at => {
            DraftSync::Synced { server_email_id }
        }
        (Some(server_email_id), _) => DraftSync::Behind { server_email_id },
        (None, _) => DraftSync::LocalOnly,
    }
}

pub(super) fn do_load_draft(
    conn: &Connection,
    id: &DraftId,
) -> Result<Option<SavedDraft>, CacheError> {
    let row = conn
        .query_row(
            "SELECT account_id, from_addr, to_addrs, cc_addrs, bcc_addrs, subject, body, in_reply_to,
                    reference_ids, server_email_id, synced_at, updated_at,
                    responds_to, responds_how
             FROM drafts.draft WHERE draft_id = ?1",
            [id.as_str()],
            |row| {
                let updated_at = row.get("updated_at")?;
                Ok((
                    Draft {
                        id: id.clone(),
                        account_id: row.get("account_id")?,
                        from: row.get("from_addr")?,
                        to: row.get("to_addrs")?,
                        cc: row.get("cc_addrs")?,
                        bcc: row.get("bcc_addrs")?,
                        subject: row.get("subject")?,
                        body: row.get("body")?,
                        in_reply_to: row.get("in_reply_to")?,
                        references: row.get("reference_ids")?,
                        responds_to: responds_to(row.get("responds_to")?, row.get("responds_how")?),
                    },
                    sync_state(
                        row.get("server_email_id")?,
                        row.get("synced_at")?,
                        updated_at,
                    ),
                    updated_at,
                ))
            },
        )
        .optional()
        .map_err(sqlite("Draft load error"))?;
    let Some((draft, sync, updated_at)) = row else {
        return Ok(None);
    };
    let attachments = conn
        .prepare(
            "SELECT filename, mime_type, data FROM drafts.draft_attachment
             WHERE draft_id = ?1 ORDER BY idx",
        )
        .and_then(|mut stmt| {
            stmt.query_map([id.as_str()], |row| {
                Ok(AttachmentData {
                    filename: row.get("filename")?,
                    mime_type: row.get("mime_type")?,
                    data: row.get("data")?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()
        })
        .map_err(sqlite("Draft attachment load error"))?;
    Ok(Some(SavedDraft {
        draft,
        attachments,
        sync,
        updated_at,
    }))
}

fn do_list_drafts(conn: &Connection, account_id: &str) -> Result<Vec<DraftSummary>, CacheError> {
    conn.prepare(
        "SELECT draft_id, to_addrs, subject, server_email_id, synced_at, updated_at
         FROM drafts.draft WHERE account_id = ?1 ORDER BY updated_at DESC",
    )
    .and_then(|mut stmt| {
        stmt.query_map([account_id], |row| {
            let updated_at = row.get("updated_at")?;
            Ok(DraftSummary {
                id: DraftId(row.get("draft_id")?),
                account_id: account_id.to_owned(),
                to: row.get("to_addrs")?,
                subject: row.get("subject")?,
                sync: sync_state(
                    row.get("server_email_id")?,
                    row.get("synced_at")?,
                    updated_at,
                ),
                updated_at,
            })
        })?
        .collect()
    })
    .map_err(sqlite("Draft list error"))
}

fn do_discard_draft(conn: &Connection, id: &DraftId) -> Result<Option<String>, CacheError> {
    conn.query_row(
        "DELETE FROM drafts.draft WHERE draft_id = ?1 RETURNING server_email_id",
        [id.as_str()],
        |row| row.get("server_email_id"),
    )
    .optional()
    .map(Option::flatten)
    .map_err(sqlite("Draft discard error"))
}

#[cfg(test)]
#[path = "drafts_tests.rs"]
mod tests;
