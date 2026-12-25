//! Removing a draft's server copies that no longer hold it (#296,
//! `tla/Drafts.tla`). A copy can be sent from another device, or by a send
//! whose reply was lost, at any time, and `Email/set` destroys a sent message
//! as readily as a draft. So each copy is read first, only those still drafts
//! are destroyed, and the destroy is made only in the Email state they were
//! read in (`ifInState`; on a mismatch, read again).
//!
//! A copy whose create reply was lost isn't known by ID. Every copy carries
//! a random Message-ID, noted before its create (`store/draft_copies.rs`),
//! so it's found by listing the account's drafts.

use serde_json::{Value, json};

use super::reconcile::{Copy, copy_state};
use super::{DraftId, DraftSync, PushNotice};
use crate::engine::client::JmapClient;
use crate::engine::error::{JmapError, MethodErrorKind, check_set, response};
use crate::engine::store::{CacheHandle, UnsweptCopy};

/// Reads and destroys before giving up on a server that keeps changing.
const ATTEMPTS: usize = 3;

/// What to sweep.
pub(super) struct Sweep<'a> {
    /// Copies known by ID: the one a push replaced, one it superseded, a
    /// discarded draft's.
    pub copies: Vec<String>,
    /// The draft's own copies not swept, by Message-ID.
    pub own: Vec<String>,
    /// The copy that holds the draft now: never destroyed.
    pub keep: Option<&'a str>,
}

/// What a sweep found.
pub(super) enum Swept {
    /// Every copy that was still a draft is gone.
    Done,
    /// That, and one of `copies` was no longer a draft: sent.
    SomeSent,
}

/// Read the copies, then destroy those still drafts.
pub(super) async fn sweep(client: &JmapClient, sweep: &Sweep<'_>) -> Result<Swept, JmapError> {
    if sweep.copies.is_empty() && sweep.own.is_empty() {
        return Ok(Swept::Done);
    }
    let mut attempt = 0;
    loop {
        attempt += 1;
        let read = read(client, sweep).await?;
        let swept = match read.sent {
            true => Swept::SomeSent,
            false => Swept::Done,
        };
        if read.kill.is_empty() {
            return Ok(swept);
        }
        match destroy(client, &read.kill, &read.state).await {
            Ok(()) => return Ok(swept),
            Err(JmapError::Method {
                kind: MethodErrorKind::StateMismatch,
                ..
            }) if attempt < ATTEMPTS => {}
            Err(e) => return Err(e),
        }
    }
}

/// Sweep a draft's own copies, all of them up to `up_to` but `keep`, and
/// note them swept. A failure leaves them noted, for the next push.
pub(super) async fn own_copies(
    client: &JmapClient,
    cache: &CacheHandle,
    id: &DraftId,
    unswept: &[UnsweptCopy],
    keep: Option<&str>,
    up_to: Option<i64>,
) -> Result<(), JmapError> {
    let own = unswept
        .iter()
        .filter(|c| up_to.is_none_or(|u| c.updated_at <= u))
        .map(|c| c.message_id.clone())
        .collect();
    let swept = Sweep {
        copies: Vec::new(),
        own,
        keep,
    };
    sweep(client, &swept).await?;
    cache.draft_copies_swept(id.clone(), up_to).await?;
    Ok(())
}

/// What a push says about the copy it replaces, read before it makes a new
/// one: sent, or no longer there though this device's draft still records
/// it (another device replaced or discarded it).
pub(super) async fn replaced_notice(
    client: &JmapClient,
    cache: &CacheHandle,
    id: &DraftId,
    replaced: &str,
    drafts_mailbox: &str,
) -> Result<Option<PushNotice>, JmapError> {
    match copy_state(client, replaced, drafts_mailbox).await? {
        Copy::Draft => Ok(None),
        Copy::Filed(_) => Ok(Some(PushNotice::AlreadySent)),
        Copy::Moved | Copy::Gone => {
            // An overlapping push here may have replaced it: not a notice.
            let still = cache
                .draft_push_plan(id.clone())
                .await?
                .is_some_and(|plan| match plan.saved.sync {
                    DraftSync::Synced { server_email_id }
                    | DraftSync::Behind { server_email_id } => server_email_id == replaced,
                    DraftSync::LocalOnly => false,
                });
            Ok(still.then_some(PushNotice::ChangedElsewhere))
        }
    }
}

/// A random Message-ID for a draft's next copy, at its From address's
/// domain. None without one: the copy then gets the server's.
pub(super) fn new_message_id(from: &str) -> Option<String> {
    let domain = from.rsplit_once('@')?.1.trim().trim_end_matches('>').trim();
    (!domain.is_empty()).then(|| format!("{}@{domain}", uuid::Uuid::new_v4()))
}

struct Read {
    state: String,
    kill: Vec<String>,
    sent: bool,
}

async fn read(client: &JmapClient, sweep: &Sweep<'_>) -> Result<Read, JmapError> {
    let mut calls = Vec::new();
    if !sweep.copies.is_empty() {
        calls.push(client.method(
            "Email/get",
            json!({ "ids": sweep.copies, "properties": ["keywords"] }),
            "g",
        ));
    }
    if !sweep.own.is_empty() {
        calls.push(client.method(
            "Email/query",
            json!({ "filter": { "hasKeyword": "$draft" } }),
            "q",
        ));
        calls.push(client.method(
            "Email/get",
            json!({
                "#ids": { "resultOf": "q", "name": "Email/query", "path": "/ids" },
                "properties": ["messageId", "keywords"],
            }),
            "l",
        ));
    }
    let resp = client.call(calls).await?;
    let is_draft = |e: &Value| e["keywords"]["$draft"].as_bool() == Some(true);
    let kept = |e: &&Value| e["id"].as_str().is_some_and(|id| Some(id) != sweep.keep);
    let mut read = Read {
        state: String::new(),
        kill: Vec::new(),
        sent: false,
    };
    if !sweep.copies.is_empty() {
        let got = response(&resp, "g", "Email/get")?;
        read.state = got["state"].as_str().unwrap_or_default().to_owned();
        for email in got["list"].as_array().into_iter().flatten().filter(kept) {
            match is_draft(email) {
                true => read.kill.extend(email["id"].as_str().map(str::to_owned)),
                false => read.sent = true,
            }
        }
    }
    if !sweep.own.is_empty() {
        let listed = response(&resp, "l", "Email/get")?;
        read.state = listed["state"].as_str().unwrap_or_default().to_owned();
        let own = |e: &&Value| {
            e["messageId"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .any(|m| sweep.own.iter().any(|o| o == m))
        };
        for email in listed["list"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(kept)
            .filter(own)
        {
            let id = email["id"].as_str().unwrap_or_default().to_owned();
            if is_draft(email) && !read.kill.contains(&id) {
                read.kill.push(id);
            }
        }
    }
    Ok(read)
}

/// Destroy `ids` if the Email state is still `state`. One already gone is
/// fine.
async fn destroy(client: &JmapClient, ids: &[String], state: &str) -> Result<(), JmapError> {
    let resp = client
        .call(vec![client.method(
            "Email/set",
            json!({ "ifInState": state, "destroy": ids }),
            "d",
        )])
        .await?;
    let set = response(&resp, "d", "Email/set")?;
    let refused: serde_json::Map<String, Value> = set["notDestroyed"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, err)| err["type"].as_str() != Some("notFound"))
        .map(|(id, err)| (id.clone(), err.clone()))
        .collect();
    check_set(&json!({ "notDestroyed": refused }), "Email/set")
}
