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

use serde_json::json;

use std::sync::atomic::{AtomicI64, Ordering};

use super::send::{push_for_sending, sent_patch, submit_pushed};
use super::{DraftId, DraftSync, OutboxItem, SendError, SendMailboxes, SendState};
use crate::engine::address::parse_address_list;
use crate::engine::client::JmapClient;
use crate::engine::error::{JmapError, MethodErrorKind, Recovery, check_set, response};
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
    if to.is_empty() && cc.is_empty() {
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
    // The push can outlast the claim. Renewed, it can't expire before the
    // submission lands (an API call times out first); taken over, the
    // other drain reconciles and sends, so this one mustn't (#258).
    if !claim.renew(cache, id, now_ms()).await? {
        return Ok(Sent::TakenOver);
    }
    submit_pushed(client, cache, id, pushed, mailboxes).await?;
    Ok(Sent::Sent)
}

/// Whether the server copy `email_id` was sent, so sending it again would
/// send it twice. Its state says so first: a send moves it to Sent and
/// clears `$draft`. A copy still a draft in Drafts, or gone, may have been
/// sent anyway, if the submission's reply was lost and the server applied
/// those changes late or not at all, so the submissions decide (#155); a
/// sent copy kept as a draft is then moved to Sent.
///
/// A submission canceled in another app was never delivered, so it isn't
/// a send (#240). Canceled ones only, any not yet reported: `Canceled`, and
/// the outbox shows the message failed. Once reported, they're seen, and a
/// retry sends the message.
async fn already_sent(
    client: &JmapClient,
    cache: &CacheHandle,
    id: &DraftId,
    email_id: &str,
    mailboxes: SendMailboxes<'_>,
) -> Result<bool, SendError> {
    let copy = copy_state(client, email_id, mailboxes.drafts).await?;
    if copy == Copy::LeftDrafts {
        return Ok(true);
    }
    match submissions(client, email_id).await? {
        Submissions::None => Ok(false),
        Submissions::Canceled(canceled) => {
            let seen = cache.outbox_canceled_seen(id.clone()).await?;
            match canceled.iter().all(|s| seen.contains(s)) {
                true => Ok(false),
                false => Err(SendError::Canceled(canceled)),
            }
        }
        Submissions::Live => {
            log::info!("{email_id} was submitted, though its copy says otherwise ({copy:?})");
            if copy == Copy::Draft {
                mark_sent(client, email_id, mailboxes).await;
            }
            Ok(true)
        }
    }
}

/// Where a server copy stands, as far as sending goes.
#[derive(Debug, PartialEq, Eq)]
enum Copy {
    /// Still a draft in Drafts.
    Draft,
    /// Moved out of Drafts, or no longer a draft: sent.
    LeftDrafts,
    Gone,
}

async fn copy_state(
    client: &JmapClient,
    email_id: &str,
    drafts_mailbox: &str,
) -> Result<Copy, JmapError> {
    let call = client.method(
        "Email/get",
        json!({ "ids": [email_id], "properties": ["keywords", "mailboxIds"] }),
        "g",
    );
    let resp = client.call(vec![call]).await?;
    let got = response(&resp, "g", "Email/get")?;
    let Some(copy) = got["list"].as_array().and_then(|l| l.first()) else {
        return Ok(Copy::Gone);
    };
    let is_draft = copy["keywords"]["$draft"].as_bool() == Some(true);
    let in_drafts = copy["mailboxIds"][drafts_mailbox].as_bool() == Some(true);
    Ok(match is_draft && in_drafts {
        true => Copy::Draft,
        false => Copy::LeftDrafts,
    })
}

/// What the server holds of `email_id`'s submissions.
#[derive(Debug, PartialEq, Eq)]
enum Submissions {
    /// None, or the server can't say.
    None,
    /// Every one canceled (`undoStatus` `canceled`); their IDs.
    Canceled(Vec<String>),
    /// At least one `pending` or `final`: it's sent, or will be.
    Live,
}

/// `email_id`'s submissions and their `undoStatus`, in one request. A
/// server that can't be asked (no `EmailSubmission/query`, or no `emailIds`
/// filter) answers `None`, leaving it to the copy's state as before; any
/// other failure is returned, so a message isn't sent while that's unknown.
async fn submissions(client: &JmapClient, email_id: &str) -> Result<Submissions, JmapError> {
    let query = client.method(
        "EmailSubmission/query",
        json!({ "filter": { "emailIds": [email_id] } }),
        "q",
    );
    let get = client.method(
        "EmailSubmission/get",
        json!({
            "#ids": JmapClient::result_ref("q", "EmailSubmission/query", "/ids"),
            "properties": ["undoStatus"],
        }),
        "g",
    );
    let resp = match client.call(vec![query, get]).await {
        Ok(resp) => resp,
        Err(JmapError::Method {
            kind: MethodErrorKind::UnknownMethod | MethodErrorKind::UnsupportedFilter,
            ..
        }) => {
            log::info!("The server can't list submissions; the copy's state decides");
            return Ok(Submissions::None);
        }
        Err(e) => return Err(e),
    };
    let list = response(&resp, "g", "EmailSubmission/get")?["list"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    if list.is_empty() {
        return Ok(Submissions::None);
    }
    let mut canceled = Vec::new();
    for submission in &list {
        let (Some(id), Some("canceled")) =
            (submission["id"].as_str(), submission["undoStatus"].as_str())
        else {
            // pending, final, or a status this doesn't know: a send.
            return Ok(Submissions::Live);
        };
        canceled.push(id.to_owned());
    }
    Ok(Submissions::Canceled(canceled))
}

/// Make a sent copy what a submission would have: in Sent, not a draft.
/// It's sent either way, so a failure is logged, not returned.
async fn mark_sent(client: &JmapClient, email_id: &str, mailboxes: SendMailboxes<'_>) {
    let result = async {
        let update = client.method(
            "Email/set",
            json!({ "update": { (email_id): sent_patch(mailboxes) } }),
            "m",
        );
        let resp = client.call(vec![update]).await?;
        check_set(response(&resp, "m", "Email/set")?, "Email/set")
    }
    .await;
    if let Err(e) = result {
        log::warn!("{email_id} was sent, but moving it to Sent failed: {e}");
    }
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
