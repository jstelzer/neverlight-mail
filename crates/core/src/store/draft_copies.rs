//! The server copies a push created and no push has swept since (#296):
//! each one's Message-ID, random and given to the copy on create, so a later
//! push, send or discard finds it even if its create's reply was lost. A
//! row outlives its draft: copies of a draft discarded or sent meanwhile are
//! swept by `push_pending`. The network side is `drafts/sweep.rs`.

use rusqlite::{Connection, Transaction, params};
use tokio::sync::oneshot;

use super::commands::CacheCmd;
use super::error::{CacheError, sqlite};
use super::handle::CacheHandle;
use crate::engine::drafts::DraftId;

type Reply<T> = oneshot::Sender<Result<T, CacheError>>;

pub(super) enum DraftCopyCmd {
    Note(DraftId, String, String, i64, Reply<()>),
    Unswept(DraftId, Reply<Vec<UnsweptCopy>>),
    Swept(DraftId, Option<i64>, Reply<()>),
    Forget(String, Reply<()>),
    Abandoned(String, Reply<Vec<DraftId>>),
}

/// A copy created for a draft as it was at `updated_at`, not swept yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UnsweptCopy {
    pub message_id: String,
    pub updated_at: i64,
}

/// Drafts step 7 (#296).
pub(super) fn create_table(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS drafts.draft_copy (
            message_id TEXT PRIMARY KEY,
            draft_id   TEXT NOT NULL,
            account_id TEXT NOT NULL,
            updated_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS drafts.idx_draft_copy ON draft_copy(draft_id);",
    )
}

impl CacheHandle {
    /// Note a copy about to be created with `message_id`, for the draft as
    /// it was at `updated_at`. Noted before the create, and again if the
    /// create fails (a sweep may have dropped the note meanwhile), so one
    /// that lands unrecorded is found.
    pub(crate) async fn note_draft_copy(
        &self,
        id: DraftId,
        account_id: String,
        message_id: String,
        updated_at: i64,
    ) -> Result<(), CacheError> {
        self.ask(|reply| {
            CacheCmd::DraftCopy(DraftCopyCmd::Note(
                id, account_id, message_id, updated_at, reply,
            ))
        })
        .await
    }

    pub(crate) async fn unswept_draft_copies(
        &self,
        id: DraftId,
    ) -> Result<Vec<UnsweptCopy>, CacheError> {
        self.ask(|reply| CacheCmd::DraftCopy(DraftCopyCmd::Unswept(id, reply)))
            .await
    }

    /// The draft's copies up to `up_to` (`None`: all) are swept.
    pub(crate) async fn draft_copies_swept(
        &self,
        id: DraftId,
        up_to: Option<i64>,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::DraftCopy(DraftCopyCmd::Swept(id, up_to, reply)))
            .await
    }

    /// One copy is dealt with: destroyed, or sent.
    pub(crate) async fn forget_draft_copy(&self, message_id: String) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::DraftCopy(DraftCopyCmd::Forget(message_id, reply)))
            .await
    }

    /// The account's drafts that are gone here with copies not swept.
    pub(crate) async fn abandoned_draft_copies(
        &self,
        account_id: String,
    ) -> Result<Vec<DraftId>, CacheError> {
        self.ask(|reply| CacheCmd::DraftCopy(DraftCopyCmd::Abandoned(account_id, reply)))
            .await
    }
}

pub(super) fn run(conn: &Connection, cmd: DraftCopyCmd) {
    match cmd {
        DraftCopyCmd::Note(id, account_id, message_id, updated_at, reply) => {
            let _ = reply.send(do_note(conn, &id, &account_id, &message_id, updated_at));
        }
        DraftCopyCmd::Unswept(id, reply) => {
            let _ = reply.send(do_unswept(conn, &id));
        }
        DraftCopyCmd::Swept(id, up_to, reply) => {
            let _ = reply.send(do_swept(conn, &id, up_to));
        }
        DraftCopyCmd::Forget(message_id, reply) => {
            let _ = reply.send(
                conn.execute(
                    "DELETE FROM drafts.draft_copy WHERE message_id = ?1",
                    [message_id],
                )
                .map(|_| ())
                .map_err(sqlite("Draft copy error")),
            );
        }
        DraftCopyCmd::Abandoned(account_id, reply) => {
            let _ = reply.send(do_abandoned(conn, &account_id));
        }
    }
}

fn do_note(
    conn: &Connection,
    id: &DraftId,
    account_id: &str,
    message_id: &str,
    updated_at: i64,
) -> Result<(), CacheError> {
    conn.execute(
        "INSERT OR REPLACE INTO drafts.draft_copy (message_id, draft_id, account_id, updated_at)
         VALUES (?1, ?2, ?3, ?4)",
        params![message_id, id.as_str(), account_id, updated_at],
    )
    .map(|_| ())
    .map_err(sqlite("Draft copy error"))
}

fn do_unswept(conn: &Connection, id: &DraftId) -> Result<Vec<UnsweptCopy>, CacheError> {
    conn.prepare(
        "SELECT message_id, updated_at FROM drafts.draft_copy WHERE draft_id = ?1
         ORDER BY updated_at",
    )
    .and_then(|mut stmt| {
        stmt.query_map([id.as_str()], |row| {
            Ok(UnsweptCopy {
                message_id: row.get("message_id")?,
                updated_at: row.get("updated_at")?,
            })
        })?
        .collect()
    })
    .map_err(sqlite("Draft copy error"))
}

fn do_swept(conn: &Connection, id: &DraftId, up_to: Option<i64>) -> Result<(), CacheError> {
    conn.execute(
        "DELETE FROM drafts.draft_copy WHERE draft_id = ?1 AND (?2 IS NULL OR updated_at <= ?2)",
        params![id.as_str(), up_to],
    )
    .map(|_| ())
    .map_err(sqlite("Draft copy error"))
}

fn do_abandoned(conn: &Connection, account_id: &str) -> Result<Vec<DraftId>, CacheError> {
    conn.prepare(
        "SELECT DISTINCT c.draft_id FROM drafts.draft_copy c
         WHERE c.account_id = ?1
           AND NOT EXISTS (SELECT 1 FROM drafts.draft d WHERE d.draft_id = c.draft_id)",
    )
    .and_then(|mut stmt| {
        stmt.query_map([account_id], |row| Ok(DraftId(row.get("draft_id")?)))?
            .collect()
    })
    .map_err(sqlite("Draft copy error"))
}
