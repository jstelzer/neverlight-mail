//! The outbox (#11): drafts marked for sending, in the attached `drafts`
//! database. `crate::engine::drafts::outbox` drives it; these are its queries.
//!
//! A message is claimed (`queued` → `sending`) by one atomic update before
//! it's sent, so two processes sharing the drafts database never both send
//! it. A claim older than `stale_before` is taken to be from a process that
//! died mid-send (or was suspended, or is stuck in a slow upload) and may be
//! claimed again. The time a claim was taken is its token (#258): the send
//! renews it just before submitting, only if it's still that one, and each
//! outcome is recorded only by the claim's holder, so a send whose claim
//! was taken over neither submits nor overwrites the new holder's outcome.

use rusqlite::{Connection, OptionalExtension, params};
use tokio::sync::oneshot;

use super::commands::CacheCmd;
use super::error::{CacheError, sqlite};
use super::handle::CacheHandle;
use crate::engine::drafts::{DraftId, OutboxItem, SendState};

type Reply<T> = oneshot::Sender<Result<T, CacheError>>;

pub(super) enum OutboxCmd {
    Queue(DraftId, i64, Reply<bool>),
    Claim(DraftId, i64, i64, Reply<bool>),
    Renew(DraftId, i64, i64, Reply<bool>),
    Due(String, i64, i64, Reply<Vec<DraftId>>),
    Requeue(DraftId, i64, i64, String, Reply<()>),
    Fail(DraftId, i64, String, Reply<()>),
    FailCanceled(DraftId, i64, String, Vec<String>, Reply<()>),
    FailCopyChanged(DraftId, i64, String, String, Reply<()>),
    CanceledSeen(DraftId, Reply<Vec<String>>),
    Unqueue(DraftId, Reply<Unqueued>),
    List(String, Reply<Vec<OutboxItem>>),
}

/// What taking a message out of the outbox found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unqueued {
    /// It's a draft again.
    Done,
    /// It's being sent right now, so it stays.
    Sending,
    /// It wasn't in the outbox (already a draft, sent, or discarded).
    NotQueued,
}

impl CacheHandle {
    /// Put a draft in the outbox, due at `at` (ms), with no attempts. A
    /// failed one is queued again the same way. `false` if there's no such
    /// draft or it's being sent.
    pub(crate) async fn outbox_queue(&self, id: DraftId, at: i64) -> Result<bool, CacheError> {
        self.ask(|reply| CacheCmd::Outbox(OutboxCmd::Queue(id, at, reply)))
            .await
    }

    /// Claim a due message for sending at `now`; `false` if another process
    /// has it or it isn't due.
    pub(crate) async fn outbox_claim(
        &self,
        id: DraftId,
        now: i64,
        stale_before: i64,
    ) -> Result<bool, CacheError> {
        self.ask(|reply| CacheCmd::Outbox(OutboxCmd::Claim(id, now, stale_before, reply)))
            .await
    }

    /// The account's messages due at `now`, oldest queued first, including
    /// claims older than `stale_before`.
    pub(crate) async fn outbox_due(
        &self,
        account_id: String,
        now: i64,
        stale_before: i64,
    ) -> Result<Vec<DraftId>, CacheError> {
        self.ask(|reply| CacheCmd::Outbox(OutboxCmd::Due(account_id, now, stale_before, reply)))
            .await
    }

    /// Renew the claim taken at `claim` to `now`, if it's still that one:
    /// `false` if another drain took it over (#258).
    pub(crate) async fn outbox_renew(
        &self,
        id: DraftId,
        claim: i64,
        now: i64,
    ) -> Result<bool, CacheError> {
        self.ask(|reply| CacheCmd::Outbox(OutboxCmd::Renew(id, claim, now, reply)))
            .await
    }

    /// A message claimed at `claim` failed for now: queue it for `next_at`
    /// (ms), one more attempt, with the error. Nothing if the claim was
    /// taken over.
    pub(crate) async fn outbox_requeue(
        &self,
        id: DraftId,
        claim: i64,
        next_at: i64,
        error: String,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::Outbox(OutboxCmd::Requeue(id, claim, next_at, error, reply)))
            .await
    }

    /// A message claimed at `claim` was refused for good. Nothing if the
    /// claim was taken over.
    pub(crate) async fn outbox_fail(
        &self,
        id: DraftId,
        claim: i64,
        error: String,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::Outbox(OutboxCmd::Fail(id, claim, error, reply)))
            .await
    }

    /// A message claimed at `claim` had its submissions canceled in another
    /// app (#240): fail it, and keep `submissions` as seen, so a retry sends
    /// it. Nothing if the claim was taken over.
    pub(crate) async fn outbox_fail_canceled(
        &self,
        id: DraftId,
        claim: i64,
        error: String,
        submissions: Vec<String>,
    ) -> Result<(), CacheError> {
        self.ask(|reply| {
            CacheCmd::Outbox(OutboxCmd::FailCanceled(
                id,
                claim,
                error,
                submissions,
                reply,
            ))
        })
        .await
    }

    /// A message claimed at `claim` found its server copy `copy` moved or
    /// sent without the last edits (#385): fail it, and forget that copy, so
    /// a retry uploads a new one. A newer copy recorded meanwhile stays.
    /// Nothing if the claim was taken over.
    pub(crate) async fn outbox_fail_copy_changed(
        &self,
        id: DraftId,
        claim: i64,
        error: String,
        copy: String,
    ) -> Result<(), CacheError> {
        self.ask(|reply| {
            CacheCmd::Outbox(OutboxCmd::FailCopyChanged(id, claim, error, copy, reply))
        })
        .await
    }

    /// The canceled submissions already reported for this draft (#240).
    pub(crate) async fn outbox_canceled_seen(
        &self,
        id: DraftId,
    ) -> Result<Vec<String>, CacheError> {
        self.ask(|reply| CacheCmd::Outbox(OutboxCmd::CanceledSeen(id, reply)))
            .await
    }

    /// Make a queued or failed message a draft again (to edit it).
    pub async fn outbox_unqueue(&self, id: DraftId) -> Result<Unqueued, CacheError> {
        self.ask(|reply| CacheCmd::Outbox(OutboxCmd::Unqueue(id, reply)))
            .await
    }

    /// The account's outbox, oldest queued first.
    pub async fn list_outbox(&self, account_id: String) -> Result<Vec<OutboxItem>, CacheError> {
        self.ask(|reply| CacheCmd::Outbox(OutboxCmd::List(account_id, reply)))
            .await
    }
}

pub(super) fn run(conn: &Connection, cmd: OutboxCmd) {
    match cmd {
        OutboxCmd::Queue(id, at, reply) => {
            let _ = reply.send(do_queue(conn, &id, at));
        }
        OutboxCmd::Claim(id, now, stale_before, reply) => {
            let _ = reply.send(do_claim(conn, &id, now, stale_before));
        }
        OutboxCmd::Renew(id, claim, now, reply) => {
            let _ = reply.send(do_renew(conn, &id, claim, now));
        }
        OutboxCmd::Due(account_id, now, stale_before, reply) => {
            let _ = reply.send(do_due(conn, &account_id, now, stale_before));
        }
        OutboxCmd::Requeue(id, claim, next_at, error, reply) => {
            let _ = reply.send(do_requeue(conn, &id, claim, next_at, &error));
        }
        OutboxCmd::Fail(id, claim, error, reply) => {
            let _ = reply.send(do_fail(conn, &id, claim, &error));
        }
        OutboxCmd::FailCanceled(id, claim, error, submissions, reply) => {
            let _ = reply.send(do_fail_canceled(conn, &id, claim, &error, &submissions));
        }
        OutboxCmd::FailCopyChanged(id, claim, error, copy, reply) => {
            let _ = reply.send(do_fail_copy_changed(conn, &id, claim, &error, &copy));
        }
        OutboxCmd::CanceledSeen(id, reply) => {
            let _ = reply.send(do_canceled_seen(conn, &id));
        }
        OutboxCmd::Unqueue(id, reply) => {
            let _ = reply.send(do_unqueue(conn, &id));
        }
        OutboxCmd::List(account_id, reply) => {
            let _ = reply.send(do_list(conn, &account_id));
        }
    }
}

pub(super) fn do_queue(conn: &Connection, id: &DraftId, at: i64) -> Result<bool, CacheError> {
    conn.execute(
        "UPDATE drafts.draft SET send_state = 'queued', queued_at = ?2, send_attempts = 0,
             send_next_at = ?2, send_claimed_at = NULL, send_error = NULL
         WHERE draft_id = ?1 AND (send_state IS NULL OR send_state IN ('queued', 'failed'))",
        params![id.as_str(), at],
    )
    .map(|n| n == 1)
    .map_err(sqlite("Outbox queue error"))
}

pub(super) fn do_claim(
    conn: &Connection,
    id: &DraftId,
    now: i64,
    stale_before: i64,
) -> Result<bool, CacheError> {
    conn.execute(
        "UPDATE drafts.draft SET send_state = 'sending', send_claimed_at = ?2
         WHERE draft_id = ?1 AND (
             (send_state = 'queued' AND send_next_at <= ?2)
             OR (send_state = 'sending' AND send_claimed_at < ?3))",
        params![id.as_str(), now, stale_before],
    )
    .map(|n| n == 1)
    .map_err(sqlite("Outbox claim error"))
}

pub(super) fn do_renew(
    conn: &Connection,
    id: &DraftId,
    claim: i64,
    now: i64,
) -> Result<bool, CacheError> {
    conn.execute(
        "UPDATE drafts.draft SET send_claimed_at = ?3
         WHERE draft_id = ?1 AND send_state = 'sending' AND send_claimed_at = ?2",
        params![id.as_str(), claim, now],
    )
    .map(|n| n == 1)
    .map_err(sqlite("Outbox renew error"))
}

pub(super) fn do_due(
    conn: &Connection,
    account_id: &str,
    now: i64,
    stale_before: i64,
) -> Result<Vec<DraftId>, CacheError> {
    conn.prepare(
        "SELECT draft_id FROM drafts.draft
         WHERE account_id = ?1 AND (
             (send_state = 'queued' AND send_next_at <= ?2)
             OR (send_state = 'sending' AND send_claimed_at < ?3))
         ORDER BY queued_at, draft_id",
    )
    .and_then(|mut stmt| {
        stmt.query_map(params![account_id, now, stale_before], |row| {
            Ok(DraftId(row.get("draft_id")?))
        })?
        .collect()
    })
    .map_err(sqlite("Outbox due error"))
}

pub(super) fn do_requeue(
    conn: &Connection,
    id: &DraftId,
    claim: i64,
    next_at: i64,
    error: &str,
) -> Result<(), CacheError> {
    conn.execute(
        "UPDATE drafts.draft SET send_state = 'queued', send_attempts = send_attempts + 1,
             send_next_at = ?2, send_claimed_at = NULL, send_error = ?3
         WHERE draft_id = ?1 AND send_state = 'sending' AND send_claimed_at = ?4",
        params![id.as_str(), next_at, error, claim],
    )
    .map(|_| ())
    .map_err(sqlite("Outbox requeue error"))
}

pub(super) fn do_fail(
    conn: &Connection,
    id: &DraftId,
    claim: i64,
    error: &str,
) -> Result<(), CacheError> {
    conn.execute(
        "UPDATE drafts.draft SET send_state = 'failed', send_attempts = send_attempts + 1,
             send_next_at = NULL, send_claimed_at = NULL, send_error = ?2
         WHERE draft_id = ?1 AND send_state = 'sending' AND send_claimed_at = ?3",
        params![id.as_str(), error, claim],
    )
    .map(|_| ())
    .map_err(sqlite("Outbox fail error"))
}

pub(super) fn do_fail_canceled(
    conn: &Connection,
    id: &DraftId,
    claim: i64,
    error: &str,
    submissions: &[String],
) -> Result<(), CacheError> {
    let seen = serde_json::to_string(submissions)
        .map_err(|e| CacheError::Invalid(format!("Canceled submissions: {e}")))?;
    conn.execute(
        "UPDATE drafts.draft SET send_state = 'failed', send_attempts = send_attempts + 1,
             send_next_at = NULL, send_claimed_at = NULL, send_error = ?2, canceled_seen = ?3
         WHERE draft_id = ?1 AND send_state = 'sending' AND send_claimed_at = ?4",
        params![id.as_str(), error, seen, claim],
    )
    .map(|_| ())
    .map_err(sqlite("Outbox fail error"))
}

fn do_fail_copy_changed(
    conn: &Connection,
    id: &DraftId,
    claim: i64,
    error: &str,
    copy: &str,
) -> Result<(), CacheError> {
    conn.execute(
        "UPDATE drafts.draft SET send_state = 'failed', send_attempts = send_attempts + 1,
             send_next_at = NULL, send_claimed_at = NULL, send_error = ?2,
             synced_at = CASE WHEN server_email_id = ?3 THEN NULL ELSE synced_at END,
             server_email_id = NULLIF(server_email_id, ?3)
         WHERE draft_id = ?1 AND send_state = 'sending' AND send_claimed_at = ?4",
        params![id.as_str(), error, copy, claim],
    )
    .map(|_| ())
    .map_err(sqlite("Outbox fail error"))
}

pub(super) fn do_canceled_seen(conn: &Connection, id: &DraftId) -> Result<Vec<String>, CacheError> {
    let seen: Option<String> = conn
        .query_row(
            "SELECT canceled_seen FROM drafts.draft WHERE draft_id = ?1",
            [id.as_str()],
            |row| row.get("canceled_seen"),
        )
        .optional()
        .map_err(sqlite("Outbox canceled error"))?
        .flatten();
    let Some(seen) = seen else {
        return Ok(Vec::new());
    };
    serde_json::from_str(&seen)
        .map_err(|e| CacheError::Invalid(format!("Canceled submissions: {e}")))
}

pub(super) fn do_unqueue(conn: &Connection, id: &DraftId) -> Result<Unqueued, CacheError> {
    let state: Option<Option<String>> = conn
        .query_row(
            "SELECT send_state FROM drafts.draft WHERE draft_id = ?1",
            [id.as_str()],
            |row| row.get("send_state"),
        )
        .optional()
        .map_err(sqlite("Outbox unqueue error"))?;
    match state.flatten().as_deref() {
        Some("sending") => Ok(Unqueued::Sending),
        Some("queued" | "failed") => {
            conn.execute(
                "UPDATE drafts.draft SET send_state = NULL, queued_at = NULL,
                     send_attempts = 0, send_next_at = NULL, send_claimed_at = NULL,
                     send_error = NULL
                 WHERE draft_id = ?1 AND send_state IN ('queued', 'failed')",
                [id.as_str()],
            )
            .map_err(sqlite("Outbox unqueue error"))?;
            Ok(Unqueued::Done)
        }
        _ => Ok(Unqueued::NotQueued),
    }
}

fn do_list(conn: &Connection, account_id: &str) -> Result<Vec<OutboxItem>, CacheError> {
    conn.prepare(
        "SELECT draft_id, to_addrs, subject, queued_at, send_state, send_attempts,
                send_next_at, send_claimed_at, send_error
         FROM drafts.draft WHERE account_id = ?1 AND send_state IS NOT NULL
         ORDER BY queued_at, draft_id",
    )
    .and_then(|mut stmt| {
        stmt.query_map([account_id], |row| {
            let state: String = row.get("send_state")?;
            let attempts: u32 = row.get("send_attempts")?;
            let error: Option<String> = row.get("send_error")?;
            let state = match state.as_str() {
                "sending" => SendState::Sending {
                    since: row
                        .get::<_, Option<i64>>("send_claimed_at")?
                        .unwrap_or_default(),
                },
                "failed" => SendState::Failed {
                    attempts,
                    error: error.unwrap_or_default(),
                },
                _ => SendState::Queued {
                    attempts,
                    next_attempt_at: row
                        .get::<_, Option<i64>>("send_next_at")?
                        .unwrap_or_default(),
                    last_error: error,
                },
            };
            Ok(OutboxItem {
                id: DraftId(row.get("draft_id")?),
                account_id: account_id.to_owned(),
                to: row.get("to_addrs")?,
                subject: row.get("subject")?,
                queued_at: row.get::<_, Option<i64>>("queued_at")?.unwrap_or_default(),
                state,
            })
        })?
        .collect()
    })
    .map_err(sqlite("Outbox list error"))
}

#[cfg(test)]
#[path = "outbox_tests.rs"]
mod tests;
