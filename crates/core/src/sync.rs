//! Delta sync loop: Email/changes + Mailbox/changes (RFC 8620 §5.2).
//!
//! Replaces IMAP polling with efficient state-based delta sync.
//! Only fetches what changed since the last known state token.

use serde_json::Value;

use crate::client::{JmapClient, JmapError};
use crate::email;
use crate::mailbox;
use crate::models::{Folder, MessageSummary};
use crate::store::CacheHandle;
use crate::types::State;

/// Wrap a cache error string into JmapError::CacheError.
fn cache_err(e: String) -> JmapError {
    JmapError::CacheError(e)
}

/// Result of a delta sync operation.
#[derive(Debug)]
pub struct SyncResult {
    pub new_state: State,
    pub created: Vec<String>,
    pub updated: Vec<String>,
    pub destroyed: Vec<String>,
    pub has_more_changes: bool,
}

/// Sync mailboxes: fetch changes since `since_state`.
///
/// If `since_state` is None, performs a full fetch.
/// Returns the new state and lists of changed/destroyed mailbox IDs.
pub async fn sync_mailboxes(
    client: &JmapClient,
    cache: &CacheHandle,
    account_id: &str,
) -> Result<Vec<Folder>, JmapError> {
    log::debug!("sync_mailboxes: start for account {}", account_id);
    let since_state = cache
        .get_state(account_id.to_string(), "Mailbox".to_string())
        .await
        .map_err(cache_err)?;

    log::debug!(
        "sync_mailboxes: state={:?}",
        since_state.as_deref().unwrap_or("(none)")
    );
    let folders = match since_state {
        Some(state) => sync_mailboxes_delta(client, cache, account_id, &state).await?,
        None => sync_mailboxes_full(client, cache, account_id).await?,
    };

    log::debug!("sync_mailboxes: done, {} folders", folders.len());
    Ok(folders)
}

async fn sync_mailboxes_full(
    client: &JmapClient,
    cache: &CacheHandle,
    account_id: &str,
) -> Result<Vec<Folder>, JmapError> {
    log::info!(
        "sync_mailboxes_full: fetching all mailboxes for {}",
        account_id
    );
    let call = client.method(
        "Mailbox/get",
        serde_json::json!({
            "properties": ["id", "name", "parentId", "role", "sortOrder", "totalEmails", "unreadEmails"],
        }),
        "m0",
    );

    let resp = client.call(vec![call]).await?;
    let mc = resp
        .method_responses
        .iter()
        .find(|mc| mc.2 == "m0")
        .ok_or_else(|| JmapError::RequestError("Missing Mailbox/get response".into()))?;

    let state =
        mc.1.get("state")
            .and_then(|v| v.as_str())
            .unwrap_or_default();

    let list =
        mc.1.get("list")
            .and_then(|v| v.as_array())
            .ok_or_else(|| JmapError::RequestError("Missing list in Mailbox/get".into()))?;

    let folders = mailbox::parse_mailboxes_from_list(list)?;

    // Persist folders + state atomically
    cache
        .save_folders_and_set_state(
            account_id.to_string(),
            folders.clone(),
            "Mailbox".to_string(),
            state.to_string(),
        )
        .await
        .map_err(cache_err)?;

    Ok(folders)
}

async fn sync_mailboxes_delta(
    client: &JmapClient,
    cache: &CacheHandle,
    account_id: &str,
    since_state: &str,
) -> Result<Vec<Folder>, JmapError> {
    log::debug!(
        "sync_mailboxes_delta: since_state={} for {}",
        since_state,
        account_id
    );
    let call = client.method(
        "Mailbox/changes",
        serde_json::json!({ "sinceState": since_state }),
        "mc0",
    );

    let resp = match client.call(vec![call]).await {
        Err(JmapError::CannotCalculateChanges) => {
            log::info!("Mailbox cannotCalculateChanges — full resync");
            return sync_mailboxes_full(client, cache, account_id).await;
        }
        other => other?,
    };
    let mc = resp
        .method_responses
        .iter()
        .find(|mc| mc.2 == "mc0")
        .ok_or_else(|| JmapError::RequestError("Missing Mailbox/changes response".into()))?;

    let changes = parse_changes_response(&mc.1)?;

    if changes.created.is_empty() && changes.updated.is_empty() && changes.destroyed.is_empty() {
        // No changes — just update state and return cached folders
        cache
            .set_state(
                account_id.to_string(),
                "Mailbox".to_string(),
                changes.new_state.0.clone(),
            )
            .await
            .map_err(cache_err)?;
        let folders = cache
            .load_folders(account_id.to_string())
            .await
            .map_err(cache_err)?;
        return Ok(folders);
    }

    // Fetch only created + updated mailboxes by ID
    let fetch_ids: Vec<String> = changes
        .created
        .iter()
        .chain(changes.updated.iter())
        .cloned()
        .collect();

    let mut upsert = Vec::new();
    if !fetch_ids.is_empty() {
        let fetched = mailbox::fetch_by_ids(client, &fetch_ids).await?;
        upsert = fetched;
    }

    if !changes.destroyed.is_empty() {
        log::info!(
            "Mailbox delta: removing {} destroyed folders",
            changes.destroyed.len()
        );
    }

    // Atomic: upsert + remove + set state in one transaction
    cache
        .delta_folders_and_set_state(
            account_id.to_string(),
            upsert,
            changes.destroyed,
            "Mailbox".to_string(),
            changes.new_state.0.clone(),
        )
        .await
        .map_err(cache_err)?;

    // Return full folder list from cache
    let folders = cache
        .load_folders(account_id.to_string())
        .await
        .map_err(cache_err)?;
    Ok(folders)
}

/// Outcome of catching up on account-global `Email/changes`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmailChanges {
    /// No `Email` state yet: nothing to catch up on. The first thread page
    /// fetched (`threads::threads_page`) seeds it.
    NotStarted,
    /// Changes applied (possibly none).
    Applied { changed: usize, destroyed: usize },
    /// The server couldn't calculate changes. All coverage, membership, and
    /// the `Email` state were reset; every mailbox re-fetches its head on its
    /// next page.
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
        .await
        .map_err(cache_err)?;

    let Some(mut since_state) = cache
        .get_state(account_id.to_string(), "Email".to_string())
        .await
        .map_err(cache_err)?
    else {
        return Ok(EmailChanges::NotStarted);
    };

    let mut changed = 0;
    let mut destroyed = 0;
    for iteration in 0..50 {
        let call = client.method(
            "Email/changes",
            serde_json::json!({ "sinceState": since_state }),
            "ec0",
        );
        let resp = match client.call(vec![call]).await {
            Err(JmapError::CannotCalculateChanges) => {
                log::info!("Email cannotCalculateChanges for {account_id}: resetting coverage");
                cache
                    .reset_coverage(account_id.to_string())
                    .await
                    .map_err(cache_err)?;
                return Ok(EmailChanges::Reset);
            }
            other => other?,
        };
        let mc = resp
            .method_responses
            .iter()
            .find(|mc| mc.2 == "ec0")
            .ok_or_else(|| JmapError::RequestError("Missing Email/changes response".into()))?;
        let changes = parse_changes_response(&mc.1)?;

        let fetch_ids: Vec<String> = changes
            .created
            .iter()
            .chain(changes.updated.iter())
            .cloned()
            .collect();
        // An empty fallback mailbox: each email keeps one of its own mailboxes
        // as context.
        let fetched = email::get_summaries(client, &fetch_ids, "").await?;
        let fetched = crate::threads::stamp_and_keep_placed(fetched, account_id);
        changed += fetched.len();
        destroyed += changes.destroyed.len();

        let mut groups: Vec<(String, Vec<MessageSummary>)> = Vec::new();
        for m in fetched {
            match groups
                .iter_mut()
                .find(|(mb, _)| *mb == m.context_mailbox_id)
            {
                Some((_, group)) => group.push(m),
                None => groups.push((m.context_mailbox_id.clone(), vec![m])),
            }
        }

        cache
            .delta_email_batch(
                account_id.to_string(),
                changes.destroyed,
                groups,
                "Email".to_string(),
                changes.new_state.0.clone(),
            )
            .await
            .map_err(cache_err)?;

        if !changes.has_more_changes {
            return Ok(EmailChanges::Applied { changed, destroyed });
        }
        log::info!("Email/changes hasMoreChanges for {account_id} (iteration {iteration})");
        since_state = changes.new_state.0;
    }

    log::warn!("Email/changes for {account_id}: still more after 50 batches; resuming next sync");
    Ok(EmailChanges::Applied { changed, destroyed })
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
mod tests {
    use super::*;

    #[test]
    fn parses_changes_response() {
        let data = serde_json::json!({
            "accountId": "u1234",
            "oldState": "s1",
            "newState": "s2",
            "created": ["M100", "M101"],
            "updated": ["M050"],
            "destroyed": ["M001"],
            "hasMoreChanges": false
        });

        let result = parse_changes_response(&data).unwrap();
        assert_eq!(result.new_state.0, "s2");
        assert_eq!(result.created, vec!["M100", "M101"]);
        assert_eq!(result.updated, vec!["M050"]);
        assert_eq!(result.destroyed, vec!["M001"]);
        assert!(!result.has_more_changes);
    }

    #[test]
    fn parses_empty_changes() {
        let data = serde_json::json!({
            "oldState": "s1",
            "newState": "s1",
            "created": [],
            "updated": [],
            "destroyed": [],
            "hasMoreChanges": false
        });

        let result = parse_changes_response(&data).unwrap();
        assert!(result.created.is_empty());
        assert!(result.updated.is_empty());
        assert!(result.destroyed.is_empty());
    }

    #[test]
    fn parses_changes_with_more() {
        let data = serde_json::json!({
            "newState": "s3",
            "created": ["M200"],
            "updated": [],
            "destroyed": [],
            "hasMoreChanges": true
        });

        let result = parse_changes_response(&data).unwrap();
        assert!(result.has_more_changes);
        assert_eq!(result.created.len(), 1);
    }

    #[test]
    fn handles_missing_fields() {
        let data = serde_json::json!({ "newState": "s1" });
        let result = parse_changes_response(&data).unwrap();
        assert!(result.created.is_empty());
        assert!(result.updated.is_empty());
        assert!(result.destroyed.is_empty());
    }
}
