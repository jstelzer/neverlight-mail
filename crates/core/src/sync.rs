//! Delta sync loop: Email/changes + Mailbox/changes (RFC 8620 §5.2).
//!
//! Replaces IMAP polling with efficient state-based delta sync.
//! Only fetches what changed since the last known state token.

use serde_json::Value;

use crate::engine::client::{JmapClient, JmapError};
use crate::engine::email;
use crate::engine::mailbox;
use crate::engine::models::{Folder, MessageSummary};
use crate::engine::store::{BatchCreated, BatchSaved, CacheHandle, Saved, StateBase};
use crate::engine::types::State;

/// Result of a delta sync operation.
#[derive(Debug)]
pub(crate) struct SyncResult {
    pub new_state: State,
    pub created: Vec<String>,
    pub updated: Vec<String>,
    pub destroyed: Vec<String>,
    pub has_more_changes: bool,
}

/// Sync mailboxes: fetch changes since the cache's `Mailbox` state, or every
/// mailbox when there's none. Returns the cache's folders after.
///
/// Every write lands only if the `Mailbox` state is still the one read here
/// (#271, `tla/Mailboxes.tla`): another sync that got there first has
/// written what the cache returns.
pub async fn sync_mailboxes(
    client: &JmapClient,
    cache: &CacheHandle,
    account_id: &str,
) -> Result<Vec<Folder>, JmapError> {
    log::debug!("sync_mailboxes: start for account {}", account_id);
    let since_state = cache
        .get_state(account_id.to_string(), "Mailbox".to_string())
        .await?;

    log::debug!(
        "sync_mailboxes: state={:?}",
        since_state.as_deref().unwrap_or("(none)")
    );
    let folders = match since_state {
        Some(state) => sync_mailboxes_delta(client, cache, account_id, state).await?,
        None => sync_mailboxes_full(client, cache, account_id, StateBase(None)).await?,
    };

    log::debug!("sync_mailboxes: done, {} folders", folders.len());
    Ok(folders)
}

async fn sync_mailboxes_full(
    client: &JmapClient,
    cache: &CacheHandle,
    account_id: &str,
    since: StateBase,
) -> Result<Vec<Folder>, JmapError> {
    log::info!(
        "sync_mailboxes_full: fetching all mailboxes for {}",
        account_id
    );
    let call = client.method(
        "Mailbox/get",
        serde_json::json!({
            // The same properties as `mailbox::fetch_all`, myRights included
            // (#103): a list of its own here left full syncs without them.
            "properties": mailbox::MAILBOX_PROPERTIES,
        }),
        "m0",
    );

    let resp = client.call(vec![call]).await?;
    let mc = resp
        .method_responses
        .iter()
        .find(|mc| mc.2 == "m0")
        .ok_or_else(|| JmapError::Protocol("Missing Mailbox/get response".into()))?;

    let state =
        mc.1.get("state")
            .and_then(|v| v.as_str())
            .unwrap_or_default();

    let list =
        mc.1.get("list")
            .and_then(|v| v.as_array())
            .ok_or_else(|| JmapError::Protocol("Missing list in Mailbox/get".into()))?;

    let folders = mailbox::parse_mailboxes_from_list(list)?;

    let saved = cache
        .save_folders_and_set_state(
            account_id.to_string(),
            folders.clone(),
            since,
            state.to_string(),
        )
        .await?;
    match saved {
        Saved::Written => Ok(folders),
        Saved::Stale => overtaken(cache, account_id).await,
    }
}

/// Another sync wrote the folders while this one fetched (#271): its
/// listing may be older than theirs, so the cache's are the answer.
async fn overtaken(cache: &CacheHandle, account_id: &str) -> Result<Vec<Folder>, JmapError> {
    log::info!("Mailbox sync for {account_id}: another sync got there first");
    Ok(cache.load_folders(account_id.to_string()).await?)
}

async fn sync_mailboxes_delta(
    client: &JmapClient,
    cache: &CacheHandle,
    account_id: &str,
    since_state: String,
) -> Result<Vec<Folder>, JmapError> {
    log::debug!("sync_mailboxes_delta: since_state={since_state} for {account_id}");
    let call = client.method(
        "Mailbox/changes",
        serde_json::json!({ "sinceState": since_state }),
        "mc0",
    );
    let since = StateBase(Some(since_state));

    let resp = match client.call(vec![call]).await {
        Err(e) if e.is_cannot_calculate_changes() => {
            log::info!("Mailbox cannotCalculateChanges — full resync");
            return sync_mailboxes_full(client, cache, account_id, since).await;
        }
        other => other?,
    };
    let mc = resp
        .method_responses
        .iter()
        .find(|mc| mc.2 == "mc0")
        .ok_or_else(|| JmapError::Protocol("Missing Mailbox/changes response".into()))?;

    let changes = parse_changes_response(&mc.1)?;

    if changes.created.is_empty() && changes.updated.is_empty() && changes.destroyed.is_empty() {
        // Nothing changed: only the state moves.
        cache
            .advance_state(
                account_id.to_string(),
                "Mailbox".to_string(),
                since,
                changes.new_state.0,
            )
            .await?;
        return Ok(cache.load_folders(account_id.to_string()).await?);
    }

    // Something changed: save the whole list, as a full sync does (#271).
    // Paths are built from every mailbox's parents, so a renamed parent
    // changes its subfolders' paths though only the parent is reported;
    // destroyed folders are pruned. The list may be newer than newState:
    // the cache is then ahead, and the next sync brings the rest.
    log::info!(
        "Mailbox delta for {account_id}: {} created, {} updated, {} destroyed",
        changes.created.len(),
        changes.updated.len(),
        changes.destroyed.len()
    );
    let folders = mailbox::fetch_all(client).await?;
    cache
        .save_folders_and_set_state(account_id.to_string(), folders, since, changes.new_state.0)
        .await?;
    Ok(cache.load_folders(account_id.to_string()).await?)
}

/// Outcome of catching up on account-global `Email/changes`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmailChanges {
    /// No `Email` state yet: nothing to catch up on. The first thread page
    /// fetched (`threads::threads_page`) seeds it.
    NotStarted,
    /// Changes applied (possibly none). `created`: the emails new in the
    /// account that the sorting rules haven't covered yet (`rules::sort_new`):
    /// this sync's, and any an earlier run left (#388).
    Applied {
        changed: usize,
        destroyed: usize,
        created: Vec<String>,
    },
    /// The server couldn't calculate changes. The account's cached emails,
    /// coverage, membership and `Email` state were dropped (#274); every
    /// mailbox re-fetches its head on its next page.
    Reset,
}

/// Bring the cache up to date with every email change in the account.
///
/// This has no mailbox focus and never head-syncs: uncovered mailboxes are filled by `threads::threads_page`. Saves each
/// batch with its state token atomically, so an interrupted run resumes.
pub async fn sync_email_changes(
    client: &JmapClient,
    cache: &CacheHandle,
    account_id: &str,
) -> Result<EmailChanges, JmapError> {
    cache
        .expire_pending_ops(account_id.to_string(), 300)
        .await?;

    let Some(mut since_state) = cache
        .get_state(account_id.to_string(), "Email".to_string())
        .await?
    else {
        return Ok(EmailChanges::NotStarted);
    };

    let mut changed = 0;
    let mut destroyed = 0;
    const BATCHES: usize = 50;
    for iteration in 1..=BATCHES {
        // At most one Email/get's worth of changes per round (#98): the
        // server pages the rest with hasMoreChanges.
        let call = client.method(
            "Email/changes",
            serde_json::json!({
                "sinceState": since_state,
                "maxChanges": client.limits().max_objects_in_get,
            }),
            "ec0",
        );
        let resp = match client.call(vec![call]).await {
            Err(e) if e.is_cannot_calculate_changes() => {
                log::info!("Email cannotCalculateChanges for {account_id}: resetting coverage");
                cache.reset_coverage(account_id.to_string()).await?;
                return Ok(EmailChanges::Reset);
            }
            other => other?,
        };
        let mc = resp
            .method_responses
            .iter()
            .find(|mc| mc.2 == "ec0")
            .ok_or_else(|| JmapError::Protocol("Missing Email/changes response".into()))?;
        let changes = parse_changes_response(&mc.1)?;

        let fetch_ids: Vec<String> = changes
            .created
            .iter()
            .chain(changes.updated.iter())
            .cloned()
            .collect();
        // An empty fallback mailbox: each email keeps one of its own mailboxes
        // as context.
        let mut fetched = email::get_summaries(client, &fetch_ids).await?;
        let rest =
            rest_of_new_threads(client, cache, account_id, &changes.created, &fetched).await?;
        fetched.extend(rest);
        let fetched = crate::engine::threads::stamp_and_keep_placed(fetched, account_id);
        let (batch_changed, batch_destroyed) = (fetched.len(), changes.destroyed.len());

        let saved = cache
            .delta_email_batch(
                account_id.to_string(),
                changes.destroyed,
                fetched,
                StateBase(Some(since_state)),
                changes.new_state.0.clone(),
                if changes.has_more_changes && iteration < BATCHES {
                    BatchCreated::More(changes.created)
                } else {
                    BatchCreated::Last(changes.created)
                },
            )
            .await?;
        let BatchSaved::Written(created) = saved else {
            // Another sync moved the state since this batch was asked for
            // (#269): its emails may be older than the cache's. Carry on
            // from where that one left the cache.
            log::info!("Email/changes for {account_id}: another sync got there first");
            let Some(stored) = cache
                .get_state(account_id.to_string(), "Email".to_string())
                .await?
            else {
                return Ok(EmailChanges::NotStarted);
            };
            since_state = stored;
            continue;
        };
        changed += batch_changed;
        destroyed += batch_destroyed;

        if !changes.has_more_changes || iteration == BATCHES {
            if changes.has_more_changes {
                log::warn!("Email/changes for {account_id}: still more after {BATCHES} batches");
            }
            return Ok(EmailChanges::Applied {
                changed,
                destroyed,
                created,
            });
        }
        log::info!("Email/changes hasMoreChanges for {account_id} (iteration {iteration})");
        since_state = changes.new_state.0;
    }

    // Another sync won the last batch. Its transaction will hand off
    // the pending IDs when it reaches the end of its run.
    Ok(EmailChanges::Applied {
        changed,
        destroyed,
        created: Vec::new(),
    })
}

/// The uncached emails of threads that just got a new email (#13): a reply
/// to an old thread whose earlier emails were never fetched would otherwise
/// count only itself until the conversation is opened. One `Thread/get` for
/// those threads, then only the emails neither cached nor in `fetched`.
async fn rest_of_new_threads(
    client: &JmapClient,
    cache: &CacheHandle,
    account_id: &str,
    created: &[String],
    fetched: &[MessageSummary],
) -> Result<Vec<MessageSummary>, JmapError> {
    let mut threads: Vec<String> = fetched
        .iter()
        .filter(|m| created.contains(&m.email_id))
        .filter_map(|m| m.thread_id.clone())
        .collect();
    threads.sort();
    threads.dedup();
    if threads.is_empty() {
        return Ok(Vec::new());
    }
    let mut candidates = email::thread_email_ids(client, &threads).await?;
    candidates.retain(|id| !fetched.iter().any(|m| m.email_id == *id));
    if candidates.is_empty() {
        return Ok(Vec::new());
    }
    let cached = cache
        .cached_email_ids(account_id.to_string(), candidates.clone())
        .await?;
    candidates.retain(|id| !cached.contains(id));
    // An empty fallback mailbox, as for the changes themselves.
    email::get_summaries(client, &candidates).await
}

// ---------------------------------------------------------------------------
// Parsing helpers
// ---------------------------------------------------------------------------

fn parse_changes_response(data: &Value) -> Result<SyncResult, JmapError> {
    let new_state = data
        .get("newState")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();

    let created = parse_id_list(data.get("created"));
    let updated = parse_id_list(data.get("updated"));
    let destroyed = parse_id_list(data.get("destroyed"));

    let has_more_changes = data
        .get("hasMoreChanges")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    Ok(SyncResult {
        new_state: State(new_state),
        created,
        updated,
        destroyed,
        has_more_changes,
    })
}

fn parse_id_list(v: Option<&Value>) -> Vec<String> {
    v.and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
#[path = "sync_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "sync_failure_tests.rs"]
mod failure_tests;

#[cfg(test)]
#[path = "sync_race_tests.rs"]
mod race_tests;
