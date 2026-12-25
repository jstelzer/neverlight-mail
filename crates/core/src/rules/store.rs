//! Where the sorting rules live (#339): one message in the home account,
//! holding them as a JSON attachment (`rules.json`), found by its keyword
//! wherever it is. Stalwart can't find a message by a header of our own
//! (`docs/interop.md`), and the folder's name can be changed; James's
//! search also returns messages without the keyword, so each is checked.
//!
//! A save creates the replacement first, then destroys the previous copies
//! only after the server confirms creation. Each write is conditional on
//! the state from the previous step. Before that it checks the rules
//! messages are still the ones the client loaded (`Version`): if another
//! client saved meanwhile, the save stops (`SaveError::Changed`), and the
//! client shows the newer rules and says so. The newer save wins; nothing is
//! merged.
//!
//! A crash or a lost reply can leave more than one: the newest is read, and
//! the next save replaces them all. The message goes in the folder the
//! newest is in, unless that's a system folder (Trash: deleted in another
//! app), else a top-level `Neverlight` folder, made unsubscribed so other
//! mail apps leave it out.

use serde_json::{Value, json};

use super::format::{Loaded, RuleProblem, RuleSet, decode, encode};
use crate::engine::client::JmapClient;
use crate::engine::error::{JmapError, MethodErrorKind, check_set, response};

/// Marks the rules message.
pub(crate) const KEYWORD: &str = "$neverlight-rules";
/// The folder a first save makes.
const FOLDER: &str = "Neverlight";
const ATTACHMENT: &str = "rules.json";
/// Saves tried before giving up on an account whose mail keeps changing.
const ATTEMPTS: usize = 3;

/// The rules messages a load found: a save goes ahead only if they're still
/// the ones there. The default is none: a save from it goes ahead only if
/// the account holds no rules.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Version {
    /// Sorted.
    ids: Vec<String>,
}

impl Version {
    fn of(mut ids: Vec<String>) -> Self {
        ids.sort();
        Self { ids }
    }
}

/// What the home account holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// No rules yet.
    Nothing(Version),
    Rules {
        set: RuleSet,
        version: Version,
    },
    /// Not run; replaced only if the user says so.
    Unreadable {
        why: String,
        version: Version,
    },
    /// Written by a newer client: neither run nor replaced.
    Newer {
        format: u32,
    },
}

/// Why a save didn't happen.
#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    #[error("A rule has a problem, so the rules weren't saved")]
    Problems(Vec<RuleProblem>),
    #[error("The sorting rules were saved from another app first, so yours weren't saved")]
    Changed,
    #[error(transparent)]
    Jmap(#[from] JmapError),
}

/// Read the rules from `client`'s account, the home account.
pub async fn load(client: &JmapClient) -> Result<Found, JmapError> {
    let listing = list(client).await?;
    let version = listing.version();
    let Some(newest) = listing.messages.first() else {
        return Ok(Found::Nothing(version));
    };
    let Some(blob) = &newest.blob else {
        return Ok(Found::Unreadable {
            why: format!("the rules message has no {ATTACHMENT}"),
            version,
        });
    };
    let bytes = client.download_blob(blob).await?;
    Ok(match decode(&bytes) {
        Loaded::Rules(set) => Found::Rules { set, version },
        Loaded::Newer { format } => Found::Newer { format },
        Loaded::Unreadable(why) => Found::Unreadable { why, version },
    })
}

/// Save `set` over the rules `base` was loaded from; the new version.
pub async fn save(
    client: &JmapClient,
    base: &Version,
    set: &RuleSet,
) -> Result<Version, SaveError> {
    let json = encode(set).map_err(SaveError::Problems)?;
    let blob = client
        .upload_blob(json.as_bytes(), "application/json")
        .await?;
    commit(client, base, &blob).await
}

/// Replace `base` with a message holding the uploaded `blob`, if `base` is
/// still what's there.
pub(super) async fn commit(
    client: &JmapClient,
    base: &Version,
    blob: &str,
) -> Result<Version, SaveError> {
    let mut attempt = 0;
    loop {
        attempt += 1;
        let listing = list(client).await?;
        if listing.version() != *base {
            return Err(SaveError::Changed);
        }
        let current = listing
            .messages
            .first()
            .map(|m| m.mailboxes.as_slice())
            .unwrap_or_default();
        let folder = folder_for(client, current).await?;
        match replace(client, &listing.state, &folder, blob, &base.ids).await {
            Err(JmapError::Method {
                kind: MethodErrorKind::StateMismatch,
                ..
            }) if attempt < ATTEMPTS => {}
            done => return done.map_err(SaveError::from),
        }
    }
}

/// One rules message, as listed.
pub(super) struct Stored {
    mailboxes: Vec<String>,
    /// Its `rules.json`.
    blob: Option<String>,
    id: String,
}

/// The rules messages, newest first, and the Email state before the query.
pub(super) struct Listing {
    state: String,
    pub(super) messages: Vec<Stored>,
}

impl Listing {
    fn version(&self) -> Version {
        Version::of(self.messages.iter().map(|m| m.id.clone()).collect())
    }
}

pub(super) async fn list(client: &JmapClient) -> Result<Listing, JmapError> {
    let (state, resp) = client
        .call_from_state(
            "Email/get",
            vec![
                client.method(
                    "Email/query",
                    json!({
                        "filter": { "hasKeyword": KEYWORD },
                        "sort": [{ "property": "receivedAt", "isAscending": false }],
                    }),
                    "q",
                ),
                client.method(
                    "Email/get",
                    json!({
                        "#ids": { "resultOf": "q", "name": "Email/query", "path": "/ids" },
                        "properties": ["mailboxIds", "keywords", "attachments"],
                    }),
                    "g",
                ),
            ],
        )
        .await?;
    let order = response(&resp, "q", "Email/query")?["ids"].clone();
    let got = response(&resp, "g", "Email/get")?;
    let list = got["list"].as_array().cloned().unwrap_or_default();
    // In the query's order: Email/get's isn't promised.
    let messages = order
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|id| list.iter().find(|e| e["id"] == *id))
        // Checked here too: James's search matches messages without it.
        .filter(|e| e["keywords"][KEYWORD] == true)
        .filter_map(stored)
        .collect();
    Ok(Listing { state, messages })
}

fn stored(email: &Value) -> Option<Stored> {
    let blob = email["attachments"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|part| part["name"] == ATTACHMENT)
        .and_then(|part| part["blobId"].as_str())
        .map(str::to_owned);
    Some(Stored {
        id: email["id"].as_str()?.to_owned(),
        mailboxes: email["mailboxIds"]
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(_, member)| member.as_bool() == Some(true))
            .map(|(id, _)| id.clone())
            .collect(),
        blob,
    })
}

/// Whether a folder is the one a first save makes (a top-level, role-less
/// `Neverlight`), for a client to leave out of its folder list. One the user
/// renamed shows again, under its new name.
pub fn is_rules_folder(name: &str, parent_id: Option<&str>, role: Option<&str>) -> bool {
    name == FOLDER && parent_id.is_none_or(str::is_empty) && role.is_none_or(str::is_empty)
}

/// The folder a save puts the message in, made if there's none.
async fn folder_for(client: &JmapClient, current: &[String]) -> Result<String, JmapError> {
    let resp = client
        .call(vec![client.method(
            "Mailbox/get",
            json!({ "properties": ["name", "parentId", "role"] }),
            "m",
        )])
        .await?;
    let mailboxes = response(&resp, "m", "Mailbox/get")?["list"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    if let Some(id) = choose_folder(&mailboxes, current) {
        return Ok(id);
    }
    let resp = client
        .call(vec![client.method(
            "Mailbox/set",
            json!({ "create": { "f": { "name": FOLDER, "isSubscribed": false } } }),
            "f",
        )])
        .await?;
    let made = response(&resp, "f", "Mailbox/set")?;
    check_set(made, "Mailbox/set")?;
    made["created"]["f"]["id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| JmapError::Protocol("Mailbox/set created no folder".into()))
}

/// The folder the rules message is in, unless it's a system one; else a
/// top-level `Neverlight` that isn't.
fn choose_folder(mailboxes: &[Value], current: &[String]) -> Option<String> {
    let ours = |m: &&Value| m["role"].is_null();
    let in_current = mailboxes
        .iter()
        .filter(ours)
        .find(|m| current.iter().any(|id| m["id"] == *id));
    let named = || {
        mailboxes
            .iter()
            .filter(ours)
            .find(|m| m["parentId"].is_null() && m["name"] == FOLDER)
    };
    in_current.or_else(named)?["id"].as_str().map(str::to_owned)
}

/// A set may refuse creation but still destroy every old message (RFC
/// 8620 §5.3). Only a confirmed create authorizes cleanup (#385).
async fn replace(
    client: &JmapClient,
    state: &str,
    folder: &str,
    blob: &str,
    old: &[String],
) -> Result<Version, JmapError> {
    let resp = client
        .call(vec![client.method(
            "Email/set",
            json!({
                "ifInState": state,
                "create": { "r": message(folder, blob) },
            }),
            "s",
        )])
        .await?;
    let set = response(&resp, "s", "Email/set")?;
    check_set(set, "Email/set")?;
    let made = set["created"]["r"]["id"]
        .as_str()
        .ok_or_else(|| JmapError::Protocol("Email/set created no rules message".into()))?;
    let mut ids = vec![made.to_owned()];
    // Once created, a cleanup failure must never retry the create. Keep
    // any unconfirmed IDs in the version for the next save.
    let mut state = set["newState"].as_str().map(str::to_owned);
    for chunk in old.chunks(client.limits().max_objects_in_set.max(1)) {
        let Some(base) = state.take() else {
            ids.extend_from_slice(chunk);
            continue;
        };
        let destroy = client.method(
            "Email/set",
            json!({ "ifInState": base, "destroy": chunk }),
            "d",
        );
        match client.call(vec![destroy]).await {
            Ok(reply) => {
                let result = response(&reply, "d", "Email/set").ok();
                let destroyed = result.and_then(|r| r["destroyed"].as_array());
                for id in chunk {
                    if !destroyed.is_some_and(|list| list.iter().any(|v| v == id))
                        && !result.is_some_and(|r| r["notDestroyed"][id]["type"] == "notFound")
                    {
                        ids.push(id.clone());
                    }
                }
                state = result
                    .and_then(|r| r["newState"].as_str())
                    .map(str::to_owned);
            }
            Err(error) => {
                log::warn!("Saved rules, but could not remove older copies: {error}");
                ids.extend_from_slice(chunk);
            }
        }
    }
    Ok(Version::of(ids))
}

/// The rules message: created as drafts attach files, since James drops a
/// part given in `bodyStructure` (`docs/interop.md`).
fn message(folder: &str, blob: &str) -> Value {
    json!({
        "mailboxIds": { folder: true },
        "keywords": { "$seen": true, KEYWORD: true },
        "from": [{ "name": "Neverlight Mail", "email": "rules@neverlight.invalid" }],
        "subject": "Neverlight Mail sorting rules",
        "textBody": [{ "partId": "t", "type": "text/plain" }],
        "attachments": [{
            "blobId": blob,
            "type": "application/json",
            "name": ATTACHMENT,
            "disposition": "attachment",
        }],
        "bodyValues": { "t": { "value":
            "Neverlight Mail keeps your sorting rules in this message. \
             Deleting it deletes them.\n" } },
    })
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
