//! Drafts: compose state saved on the device, then copied to the server (#10).
//!
//! The local copy lives in `drafts-<app>.db`, attached to the cache
//! connection but in its own file: the cache can be thrown away and fetched
//! again, a draft can't. `CacheHandle` saves, lists, loads and discards them.
//!
//! [`push`] copies a draft to the account's Drafts mailbox, replacing its last
//! server copy; [`import`] fetches a server draft to resume it here.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::address::{format_address, parse_unfinished_address_list};
use crate::client::JmapClient;
use crate::error::{check_set, response, JmapError, SetErrorKind};
use crate::models::AttachmentData;
use crate::store::CacheHandle;

/// The most attachment bytes one draft keeps.
pub const MAX_ATTACHMENT_BYTES: usize = 25 * 1024 * 1024;

/// A draft's local identifier, made on the device. Server copies have their
/// own email IDs, which change on every sync.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DraftId(pub String);

impl DraftId {
    /// A new, random ID for a draft started on this device.
    pub fn new() -> Self {
        Self(uuid::Uuid::new_v4().to_string())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for DraftId {
    fn default() -> Self {
        Self::new()
    }
}

/// What compose holds: everything but attachments, which are saved on their
/// own (`CacheHandle::set_draft_attachments`) so typing doesn't rewrite them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub id: DraftId,
    pub account_id: String,
    pub from: String,
    /// Recipients as typed; parsed when sent.
    pub to: String,
    pub cc: String,
    pub subject: String,
    pub body: String,
    /// Message-ID of the message replied to, as JMAP gives it: without
    /// angle brackets.
    pub in_reply_to: Option<String>,
    /// Space-separated Message-ID chain, for threading; same form.
    pub references: Option<String>,
}

/// Where a draft's copy on the server stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DraftSync {
    /// Never copied to the server.
    LocalOnly,
    /// Edited since the server copy `server_email_id` was made.
    Behind { server_email_id: String },
    /// The server copy `server_email_id` matches the local one.
    Synced { server_email_id: String },
}

/// A draft as stored: its content, attachments and sync state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedDraft {
    pub draft: Draft,
    pub attachments: Vec<AttachmentData>,
    pub sync: DraftSync,
    /// Milliseconds since the Unix epoch.
    pub updated_at: i64,
}

/// What a push needs: the draft as stored, when its attachments were last
/// replaced, and each attachment's uploaded blob, in order.
pub(crate) struct PushPlan {
    pub saved: SavedDraft,
    pub attachments_at: i64,
    pub blob_ids: Vec<Option<String>>,
}

/// A server draft fetched to resume here: its content, attachments with
/// their blobs, and its email ID.
pub(crate) struct ImportedDraft {
    pub draft: Draft,
    pub attachments: Vec<(AttachmentData, String)>,
    pub server_email_id: String,
}

/// One line of a drafts list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftSummary {
    pub id: DraftId,
    pub account_id: String,
    pub to: String,
    pub subject: String,
    pub sync: DraftSync,
    /// Milliseconds since the Unix epoch.
    pub updated_at: i64,
}

/// Copy a draft to the Drafts mailbox `drafts_mailbox_id`, replacing its
/// last server copy in the same request. Attachments are uploaded once; each
/// push then records the new copy's attachment blobs, which last as long as
/// that copy does, and the next push reuses them. Run one push at a time per
/// draft.
///
/// Returns where the draft stands afterwards: `Synced`, or `Behind` if it
/// was edited during the push. `None` if there's no such draft, including
/// one discarded during the push (its new server copy is destroyed).
pub async fn push(
    client: &JmapClient,
    cache: &CacheHandle,
    id: &DraftId,
    drafts_mailbox_id: &str,
) -> Result<Option<DraftSync>, JmapError> {
    let Some(plan) = cache.draft_push_plan(id.clone()).await? else {
        return Ok(None);
    };
    let replaces = match &plan.saved.sync {
        DraftSync::Synced { .. } => return Ok(Some(plan.saved.sync)),
        DraftSync::Behind { server_email_id } => Some(server_email_id.clone()),
        DraftSync::LocalOnly => None,
    };

    let mut blob_ids = Vec::with_capacity(plan.blob_ids.len());
    for (attachment, blob_id) in plan.saved.attachments.iter().zip(&plan.blob_ids) {
        match blob_id {
            Some(blob_id) => blob_ids.push(blob_id.clone()),
            None => {
                blob_ids.push(
                    client
                        .upload_blob(&attachment.data, &attachment.mime_type)
                        .await?,
                );
            }
        }
    }
    if plan.blob_ids.iter().any(Option::is_none) {
        let uploaded = blob_ids.iter().cloned().map(Some).collect();
        cache
            .record_draft_blobs(id.clone(), plan.attachments_at, uploaded)
            .await?;
    }

    let mut args = json!({
        "create": { "draft": email_create(&plan.saved, &blob_ids, drafts_mailbox_id) },
    });
    if let Some(old) = &replaces {
        args["destroy"] = json!([old]);
    }
    let created_attachments = client.method(
        "Email/get",
        json!({
            "#ids": JmapClient::result_ref("s", "Email/set", "/created/draft/id"),
            "properties": ["attachments"],
        }),
        "g",
    );
    let resp = client
        .call(vec![
            client.method("Email/set", args, "s"),
            created_attachments,
        ])
        .await?;
    let set = response(&resp, "s", "Email/set")?;
    if let Err(e) = check_set(&json!({ "notCreated": set["notCreated"] }), "Email/set") {
        if let JmapError::SetFailed {
            kind: SetErrorKind::BlobNotFound,
            ..
        } = e
        {
            // The server dropped a blob: upload them all again next time.
            let forget = vec![None; blob_ids.len()];
            cache
                .record_draft_blobs(id.clone(), plan.attachments_at, forget)
                .await?;
        }
        return Err(e);
    }
    let Some(server_email_id) = set
        .pointer("/created/draft/id")
        .and_then(Value::as_str)
        .map(str::to_owned)
    else {
        return Err(JmapError::Protocol("Email/set created no draft".into()));
    };
    if let Some(old) = &replaces {
        warn_not_destroyed(set, old);
    }
    let copy_blobs: Vec<Option<String>> = response(&resp, "g", "Email/get")?
        .pointer("/list/0/attachments")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|part| part["blobId"].as_str().map(str::to_owned))
        .collect();
    if !copy_blobs.is_empty() && copy_blobs.len() == blob_ids.len() {
        cache
            .record_draft_blobs(id.clone(), plan.attachments_at, copy_blobs)
            .await?;
    }

    let marked = cache
        .mark_draft_synced(id.clone(), server_email_id.clone(), plan.saved.updated_at)
        .await?;
    if marked.is_none() {
        destroy_server_copy(client, &server_email_id).await?;
    }
    Ok(marked)
}

/// Destroy a draft's server copy. One already gone is fine.
pub async fn destroy_server_copy(client: &JmapClient, email_id: &str) -> Result<(), JmapError> {
    let resp = client
        .call(vec![client.method(
            "Email/set",
            json!({ "destroy": [email_id] }),
            "d",
        )])
        .await?;
    let set = response(&resp, "d", "Email/set")?;
    match check_set(set, "Email/set") {
        Err(JmapError::SetFailed {
            kind: SetErrorKind::NotFound,
            ..
        })
        | Ok(()) => Ok(()),
        Err(e) => Err(e),
    }
}

/// Fetch the server draft `email_id` to resume it here, with its
/// attachments, as a synced local draft. A draft already holding that
/// server copy is returned as it is.
pub async fn import(
    client: &JmapClient,
    cache: &CacheHandle,
    account_id: &str,
    email_id: &str,
) -> Result<DraftId, JmapError> {
    if let Some(id) = cache
        .find_draft_by_server_email(account_id.to_owned(), email_id.to_owned())
        .await?
    {
        return Ok(id);
    }
    let get = client.method(
        "Email/get",
        json!({
            "ids": [email_id],
            "properties": ["from", "to", "cc", "subject", "inReplyTo", "references",
                           "textBody", "bodyValues", "attachments"],
            "fetchTextBodyValues": true,
        }),
        "g",
    );
    let resp = client.call(vec![get]).await?;
    let Some(email) = response(&resp, "g", "Email/get")?.pointer("/list/0") else {
        return Err(JmapError::Protocol(format!(
            "No draft {email_id} on the server"
        )));
    };
    let text = |key: &str| email[key].as_str().unwrap_or_default().to_owned();
    let ids = |key: &str| {
        email[key].as_array().map(|ids| {
            ids.iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" ")
        })
    };
    let body = email["textBody"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|part| part["partId"].as_str())
        .filter_map(|part_id| email["bodyValues"][part_id]["value"].as_str())
        .collect::<Vec<_>>()
        .join("\n");

    let mut attachments = Vec::new();
    for part in email["attachments"].as_array().into_iter().flatten() {
        let Some(blob_id) = part["blobId"].as_str() else {
            continue;
        };
        let data = client.download_blob(blob_id).await?;
        let field = |key: &str, default: &str| part[key].as_str().unwrap_or(default).to_owned();
        attachments.push((
            AttachmentData {
                filename: field("name", "attachment"),
                mime_type: field("type", "application/octet-stream"),
                data,
            },
            blob_id.to_owned(),
        ));
    }

    let imported = ImportedDraft {
        draft: Draft {
            id: DraftId::new(),
            account_id: account_id.to_owned(),
            from: email["from"][0]["email"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            to: addresses(&email["to"]),
            cc: addresses(&email["cc"]),
            subject: text("subject"),
            body,
            in_reply_to: ids("inReplyTo"),
            references: ids("references"),
        },
        attachments,
        server_email_id: email_id.to_owned(),
    };
    Ok(cache.import_draft(imported).await?)
}

/// The Email/set create object for a draft's server copy (RFC 8621 §4.6).
fn email_create(saved: &SavedDraft, blob_ids: &[String], drafts_mailbox_id: &str) -> Value {
    let d = &saved.draft;
    let mut email = json!({
        "mailboxIds": { (drafts_mailbox_id): true },
        "keywords": { "$draft": true, "$seen": true },
        "from": recipients(&d.from),
        "to": recipients(&d.to),
        "cc": recipients(&d.cc),
        "subject": d.subject,
        "bodyValues": { "text": { "value": d.body } },
        "textBody": [{ "partId": "text", "type": "text/plain" }],
    });
    // JMAP takes Message-IDs without angle brackets (RFC 8621 §4.1.3).
    let bare = |id: &str| id.trim_matches(['<', '>']).to_owned();
    if let Some(irt) = &d.in_reply_to {
        email["inReplyTo"] = json!([bare(irt)]);
    }
    if let Some(refs) = &d.references {
        email["references"] = json!(refs.split_whitespace().map(bare).collect::<Vec<_>>());
    }
    if !saved.attachments.is_empty() {
        let parts: Vec<Value> = saved
            .attachments
            .iter()
            .zip(blob_ids)
            .map(|(a, blob_id)| {
                json!({
                    "blobId": blob_id,
                    "type": a.mime_type,
                    "name": a.filename,
                    "disposition": "attachment",
                })
            })
            .collect();
        email["attachments"] = Value::Array(parts);
    }
    email
}

/// JMAP addresses for a field as typed. A draft is unfinished, so an entry
/// that doesn't parse yet is kept as typed.
fn recipients(input: &str) -> Value {
    parse_unfinished_address_list(input)
        .iter()
        .map(|r| match &r.name {
            Some(name) => json!({ "name": name, "email": r.email }),
            None => json!({ "email": r.email }),
        })
        .collect()
}

/// A JMAP address list in the form people type: `Name <addr>, addr`.
fn addresses(list: &Value) -> String {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let email = a["email"].as_str()?;
            Some(format_address(a["name"].as_str(), email))
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn warn_not_destroyed(set: &Value, old: &str) {
    let Some(err) = set["notDestroyed"].get(old) else {
        return;
    };
    if err["type"].as_str() != Some("notFound") {
        log::warn!("Draft's old server copy {old} not destroyed: {err}");
    }
}

#[cfg(test)]
#[path = "drafts_tests.rs"]
mod tests;
