//! The outbox (#11): every send is queued, then drained.
//!
//! [`queue`] checks what can be checked offline and marks a saved draft for
//! sending. [`drain`] sends an account's due messages, one at a time, each
//! claimed first so two apps sharing the drafts database never both send it.
//! A failure the connection explains (`Reconnect`, `RetryLater`, …) queues the
//! message again with [`backoff`] and stops the drain; a permanent one marks
//! it failed, visible with its error until [`retry`]. [`unqueue`] makes a
//! queued or failed message a draft again, to edit it.
//!
//! Frontends drain after queueing, after connecting or reconnecting, and at
//! [`Drained::next_attempt_at`].

use std::sync::atomic::{AtomicI64, Ordering};

use super::reconcile::{Guard, already_sent, guard};
use super::send::{push_for_sending, submit_pushed};
use super::{DraftId, DraftSync, OutboxItem, SendError, SendMailboxes, SendState};
use crate::engine::address::parse_address_list;
use crate::engine::client::JmapClient;
use crate::engine::error::{JmapError, Recovery};
use crate::engine::mailbox::{self, find_by_role};
use crate::engine::store::{CacheHandle, Unqueued};
use crate::engine::submit::{self, Identity};

/// How long a claim lasts before it's taken to be from an app that died
/// mid-send (ms). Before sending again, [`drain`] checks the server copy, so
/// a message that did go out isn't sent twice. A send still alive past it (a
/// slow upload, an app suspended mid-send) finds its claim taken over when
/// it renews it before submitting, and stops (#258).
pub(crate) const CLAIM_EXPIRES_MS: i64 = 10 * 60 * 1000;

/// A claim this drain holds: when it was taken or last renewed, its token in
/// the store (#258).
struct Claim(AtomicI64);

impl Claim {
    fn at(&self) -> i64 {
        self.0.load(Ordering::Relaxed)
    }

    /// Renew it to `now`, if it's still this drain's.
    async fn renew(&self, cache: &CacheHandle, id: &DraftId, now: i64) -> Result<bool, SendError> {
        let held = cache.outbox_renew(id.clone(), self.at(), now).await?;
        if held {
            self.0.store(now, Ordering::Relaxed);
        }
        Ok(held)
    }
}

/// What a claimed send did.
enum Sent {
    /// Sent now, or found already sent.
    Sent,
    /// Another drain took the claim over meanwhile: it's that one's now.
    TakenOver,
}

/// What a [`drain`] did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Drained {
    /// Sent now, or found already sent.
    pub sent: Vec<DraftId>,
    /// Refused for good now, with the error.
    pub failed: Vec<(DraftId, String)>,
    /// When the next queued message is due (ms since the epoch), if any.
    pub next_attempt_at: Option<i64>,
}

/// The wait before attempt `attempts + 1`, after `attempts` failures (ms):
/// 30 s, 1 min, 2 min, 5 min, then every 15 min.
pub(crate) fn backoff(attempts: u32) -> i64 {
    const SECS: [i64; 4] = [30, 60, 120, 300];
    let index = usize::try_from(attempts.saturating_sub(1)).unwrap_or(usize::MAX);
    SECS.get(index).copied().unwrap_or(900) * 1000
}

pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// Queue a saved draft for sending now. Its recipients must all be
/// addresses; the From address and identity are settled when it's sent.
/// Call [`drain`] next when connected.
pub async fn queue(cache: &CacheHandle, id: &DraftId) -> Result<(), SendError> {
    let Some(saved) = cache.load_draft(id.clone()).await? else {
        return Err(SendError::NoDraft(id.as_str().to_owned()));
    };
    let to = parse_address_list(&saved.draft.to).map_err(SendError::Recipients)?;
    let cc = parse_address_list(&saved.draft.cc).map_err(SendError::Recipients)?;
    let bcc = parse_address_list(&saved.draft.bcc).map_err(SendError::Recipients)?;
    if to.is_empty() && cc.is_empty() && bcc.is_empty() {
        return Err(SendError::NoRecipients);
    }
    put_in_queue(cache, id).await
}

/// Queue a failed (or waiting) message to be sent now.
pub async fn retry(cache: &CacheHandle, id: &DraftId) -> Result<(), SendError> {
    put_in_queue(cache, id).await
}

async fn put_in_queue(cache: &CacheHandle, id: &DraftId) -> Result<(), SendError> {
    if cache.outbox_queue(id.clone(), now_ms()).await? {
        return Ok(());
    }
    match cache.load_draft(id.clone()).await? {
        Some(_) => Err(SendError::BeingSent),
        None => Err(SendError::NoDraft(id.as_str().to_owned())),
    }
}

/// Take a queued or failed message out of the outbox, leaving it a draft.
pub async fn unqueue(cache: &CacheHandle, id: &DraftId) -> Result<Unqueued, JmapError> {
    Ok(cache.outbox_unqueue(id.clone()).await?)
}

/// The account's outbox, oldest first.
pub async fn list(cache: &CacheHandle, account_id: &str) -> Result<Vec<OutboxItem>, JmapError> {
    Ok(cache.list_outbox(account_id.to_owned()).await?)
}

/// Send the account's due messages. An error is returned only when nothing
/// could be tried (the cache, or fetching identities or mailboxes); the
/// messages then stay queued as they were.
pub async fn drain(
    client: &JmapClient,
    cache: &CacheHandle,
    account_id: &str,
) -> Result<Drained, JmapError> {
    drain_at(client, cache, account_id, &now_ms).await
}

/// [`drain`] on the clock `now` (ms since the epoch): a test runs one
/// later than another.
async fn drain_at(
    client: &JmapClient,
    cache: &CacheHandle,
    account_id: &str,
    now_ms: &(impl Fn() -> i64 + Sync),
) -> Result<Drained, JmapError> {
    let now = now_ms();
    let due = cache
        .outbox_due(account_id.to_owned(), now, now - CLAIM_EXPIRES_MS)
        .await?;
    let mut drained = Drained::default();
    if due.is_empty() {
        drained.next_attempt_at = next_attempt(cache, account_id, None).await?;
        return Ok(drained);
    }

    let identities = submit::get_identities(client).await?;
    let (drafts_mailbox, sent_mailbox) = send_mailboxes(client, cache, account_id).await?;
    let mailboxes = SendMailboxes {
        drafts: &drafts_mailbox,
        sent: &sent_mailbox,
    };
    let attempts = attempts_by_id(&cache.list_outbox(account_id.to_owned()).await?);

    let mut held_until = None;
    for id in due {
        let now = now_ms();
        if !cache
            .outbox_claim(id.clone(), now, now - CLAIM_EXPIRES_MS)
            .await?
        {
            continue; // Another app has it, or it changed meanwhile.
        }
        let claim = Claim(AtomicI64::new(now));
        match send_one(client, cache, &id, &identities, mailboxes, &claim, now_ms).await {
            Ok(Sent::Sent) => drained.sent.push(id),
            Ok(Sent::TakenOver) => {
                log::info!("Send of {} was taken over by another drain", id.as_str());
            }
            Err(SendError::NoDraft(_)) => {} // Discarded meanwhile.
            Err(SendError::Canceled(submissions)) => {
                // Failed, with the cancellations kept as seen: a retry then
                // sends it (`already_sent`).
                let error = SendError::Canceled(Vec::new()).to_string();
                log::warn!("Send of {} was canceled in another app", id.as_str());
                cache
                    .outbox_fail_canceled(id.clone(), claim.at(), error.clone(), submissions)
                    .await?;
                drained.failed.push((id, error));
            }
            Err(SendError::CopyChanged(copy)) => {
                let error = SendError::CopyChanged(String::new()).to_string();
                log::warn!("Send of {}: its copy {copy} changed", id.as_str());
                cache
                    .outbox_fail_copy_changed(id.clone(), claim.at(), error.clone(), copy)
                    .await?;
                drained.failed.push((id, error));
            }
            Err(e) if retries(&e) => {
                let tried = attempts.iter().find(|(i, _)| *i == id).map_or(0, |a| a.1) + 1;
                let next_at = now_ms() + backoff(tried);
                log::info!("Send of {} will retry: {e}", id.as_str());
                cache
                    .outbox_requeue(id, claim.at(), next_at, e.to_string())
                    .await?;
                // The connection is the problem: the rest would fail too.
                held_until = Some(next_at);
                break;
            }
            Err(e) => {
                log::warn!("Send of {} failed: {e}", id.as_str());
                cache
                    .outbox_fail(id.clone(), claim.at(), e.to_string())
                    .await?;
                drained.failed.push((id, e.to_string()));
            }
        }
    }
    drained.next_attempt_at = next_attempt(cache, account_id, held_until).await?;
    Ok(drained)
}

/// Whether a failure is the connection's or the server's for now, so the
/// message waits and tries again, rather than being refused for good.
fn retries(e: &SendError) -> bool {
    match e.recovery() {
        Recovery::Reconnect
        | Recovery::RetryLater
        | Recovery::NeedsCredentials
        | Recovery::Resync => true,
        Recovery::Permanent => false,
    }
}

/// Send one claimed message: settle its From if it has none, skip the send
/// if its server copy already went out, else push it and, if the claim is
/// still this drain's, renew it and submit.
async fn send_one(
    client: &JmapClient,
    cache: &CacheHandle,
    id: &DraftId,
    identities: &[Identity],
    mailboxes: SendMailboxes<'_>,
    claim: &Claim,
    now_ms: &(impl Fn() -> i64 + Sync),
) -> Result<Sent, SendError> {
    let Some(saved) = cache.load_draft(id.clone()).await? else {
        return Err(SendError::NoDraft(id.as_str().to_owned()));
    };
    if let DraftSync::Synced { server_email_id } | DraftSync::Behind { server_email_id } =
        &saved.sync
        && already_sent(client, cache, id, server_email_id, mailboxes).await?
    {
        // A previous version may have gone out while local edits were pending.
        if matches!(saved.sync, DraftSync::Behind { .. }) {
            return Err(SendError::CopyChanged(server_email_id.clone()));
        }
        log::info!("{} was already sent (copy {server_email_id})", id.as_str());
        cache.discard_draft(id.clone()).await?;
        return Ok(Sent::Sent);
    }
    if saved.draft.from.trim().is_empty() {
        // No address chosen: the server's identity, else the signed-in
        // address, supplies one (#128).
        let Some((_, from)) = submit::resolve_sender(identities, None, &client.signed_in_as())
        else {
            return Err(SendError::NoSender);
        };
        let mut draft = saved.draft;
        draft.from = from;
        cache.save_draft(draft).await?;
    }
    let pushed = push_for_sending(client, cache, id, identities, mailboxes).await?;
    // Read the state before checking submissions. The guarded set then
    // catches even a submission that landed during that check (#266, #385).
    // Two sends of it can race: one stalled past its claim (an app
    // suspended after renewing) and the drain that took the claim over.
    // Whichever lands second is refused (stateMismatch), and requeued; the
    // next drain finds it sent.
    let if_in_state = match guard(client, cache, id, pushed.email_id(), mailboxes).await? {
        Guard::Sent => {
            log::info!(
                "{} was already sent (copy {})",
                id.as_str(),
                pushed.email_id()
            );
            cache.discard_draft(id.clone()).await?;
            return Ok(Sent::Sent);
        }
        Guard::Clear(state) => state,
    };
    // The push can outlast the claim: taken over, the other drain
    // reconciles and sends, so this one mustn't (#258).
    if !claim.renew(cache, id, now_ms()).await? {
        return Ok(Sent::TakenOver);
    }
    submit_pushed(client, cache, id, pushed, mailboxes, if_in_state).await?;
    Ok(Sent::Sent)
}

/// The account's Drafts and Sent mailboxes, from the cache, else the server.
async fn send_mailboxes(
    client: &JmapClient,
    cache: &CacheHandle,
    account_id: &str,
) -> Result<(String, String), JmapError> {
    let cached = cache.load_folders(account_id.to_owned()).await?;
    if let Some(both) = find_by_role(&cached, "drafts").zip(find_by_role(&cached, "sent")) {
        return Ok(both);
    }
    let folders = mailbox::fetch_all(client).await?;
    find_by_role(&folders, "drafts")
        .zip(find_by_role(&folders, "sent"))
        .ok_or_else(|| JmapError::Protocol("This account has no Drafts or Sent mailbox".into()))
}

fn attempts_by_id(items: &[OutboxItem]) -> Vec<(DraftId, u32)> {
    items
        .iter()
        .map(|item| {
            let attempts = match item.state {
                SendState::Queued { attempts, .. } | SendState::Failed { attempts, .. } => attempts,
                SendState::Sending { .. } => 0,
            };
            (item.id.clone(), attempts)
        })
        .collect()
}

/// When the next queued message is due: the earliest, but not before
/// `held_until` (a drain stopped by the connection holds the rest).
async fn next_attempt(
    cache: &CacheHandle,
    account_id: &str,
    held_until: Option<i64>,
) -> Result<Option<i64>, JmapError> {
    let items = cache.list_outbox(account_id.to_owned()).await?;
    let earliest = items
        .iter()
        .filter_map(|item| match item.state {
            SendState::Queued {
                next_attempt_at, ..
            } => Some(next_attempt_at),
            SendState::Sending { since } => Some(since + CLAIM_EXPIRES_MS),
            SendState::Failed { .. } => None,
        })
        .min();
    Ok(earliest.map(|at| held_until.map_or(at, |held| at.max(held))))
}

#[cfg(test)]
#[path = "outbox_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "outbox_claim_tests.rs"]
mod claim_tests;
