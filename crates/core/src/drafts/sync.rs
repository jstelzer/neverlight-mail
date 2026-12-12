//! Copying drafts to the server and back (#10): [`push`], [`import`],
//! [`destroy_server_copy`]. The bookkeeping is in `store/draft_sync.rs`.

use serde_json::{Value, json};

use super::{AttachmentRefusal, Draft, DraftId, DraftSync, ImportedDraft, Marked, SavedDraft};
use crate::engine::address::{format_address, parse_unfinished_address_list};
use crate::engine::client::JmapClient;
use crate::engine::error::{JmapError, SetErrorKind, check_set, response};
use crate::engine::models::AttachmentData;
use crate::engine::store::CacheHandle;

/// Copy a draft to the Drafts mailbox `drafts_mailbox_id`, replacing its
/// last server copy in the same request. Attachments are uploaded once; each
/// push then records the new copy's attachment blobs, which last as long as
/// that copy does, and the next push reuses them. Pushes may overlap (an
/// autosave in flight when compose sends): the newest copy is kept and the
/// others destroyed.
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

    // Nothing goes up that the server says it would refuse (#99).
    client
        .attachment_limits()
        .check_all(&plan.saved.attachments)?;

    let mut blob_ids = Vec::with_capacity(plan.blob_ids.len());
    for (attachment, blob_id) in plan.saved.attachments.iter().zip(&plan.blob_ids) {
        match blob_id {
            Some(blob_id) => blob_ids.push(blob_id.clone()),
            None => blob_ids.push(upload_attachment(client, attachment).await?),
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
    // `Email/set` alone: a back-referenced `Email/get` of the new copy
    // (`#ids` -> `/created/draft/id`, a string, not an array) is refused by
    // Fastmail after the copy exists, which left the copy behind unrecorded.
    let resp = client
        .call(vec![client.method("Email/set", args, "s")])
        .await?;
    let set = response(&resp, "s", "Email/set")?;
    if let Err(e) = check_set(&json!({ "notCreated": set["notCreated"] }), "Email/set") {
        let JmapError::SetFailed { kind, .. } = &e else {
            return Err(e);
        };
        match kind {
            SetErrorKind::BlobNotFound => {
                // The server dropped a blob: upload them all again next time.
                let forget = vec![None; blob_ids.len()];
                cache
                    .record_draft_blobs(id.clone(), plan.attachments_at, forget)
                    .await?;
                return Err(e);
            }
            SetErrorKind::TooLarge => {
                return Err(AttachmentRefusal::RefusedByServer {
                    what: "the draft".into(),
                }
                .into());
            }
            _ => return Err(e),
        }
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

    // Record the copy before anything else can fail, so it's never orphaned.
    let sync = match cache
        .mark_draft_synced(id.clone(), server_email_id.clone(), plan.saved.updated_at)
        .await?
    {
        Marked::Recorded { sync, superseded } => {
            // An overlapping push recorded a copy this one didn't replace.
            if let Some(stray) = superseded.filter(|s| Some(s) != replaces.as_ref()) {
                destroy_server_copy(client, &stray).await?;
            }
            sync
        }
        // Another push of this version or a newer one won: drop this copy.
        Marked::Stale(sync) => {
            destroy_server_copy(client, &server_email_id).await?;
            return Ok(Some(sync));
        }
        Marked::Gone => {
            destroy_server_copy(client, &server_email_id).await?;
            return Ok(None);
        }
    };

    if !blob_ids.is_empty() {
        record_copy_blobs(
            client,
            cache,
            id,
            &server_email_id,
            plan.attachments_at,
            blob_ids.len(),
        )
        .await?;
    }
    Ok(Some(sync))
}

/// Remember the blob IDs of a pushed copy's attachments (the server gives
/// each copy its own), so the next push reuses them instead of uploading.
async fn record_copy_blobs(
    client: &JmapClient,
    cache: &CacheHandle,
    id: &DraftId,
    email_id: &str,
    attachments_at: i64,
    expected: usize,
) -> Result<(), JmapError> {
    let resp = client
        .call(vec![client.method(
            "Email/get",
            json!({ "ids": [email_id], "properties": ["attachments"] }),
            "g",
        )])
        .await?;
    let copy_blobs: Vec<Option<String>> = response(&resp, "g", "Email/get")?
        .pointer("/list/0/attachments")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|part| part["blobId"].as_str().map(str::to_owned))
        .collect();
    if copy_blobs.len() == expected {
        cache
            .record_draft_blobs(id.clone(), attachments_at, copy_blobs)
            .await?;
    }
    Ok(())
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
            "properties": ["from", "to", "cc", "header:To:asRaw", "header:Cc:asRaw",
                           "subject", "inReplyTo", "references",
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
    let body = draft_body(email);

    let mut attachments = Vec::new();
    for part in email["attachments"].as_array().into_iter().flatten() {
        let Some(blob_id) = part["blobId"].as_str() else {
            continue;
        };
        let data = client.download_blob(blob_id).await?;
        let field = |key: &str, default: &str| part[key].as_str().unwrap_or(default).to_owned();
        attachments.push((
            AttachmentData {
                filename: crate::engine::attachment::safe_filename(&field("name", "attachment")),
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
            to: draft_recipients(&email["to"], email["header:To:asRaw"].as_str()),
            cc: draft_recipients(&email["cc"], email["header:Cc:asRaw"].as_str()),
            subject: text("subject"),
            body,
            in_reply_to: ids("inReplyTo"),
            references: ids("references"),
            // The server copy doesn't say which message it answers; a draft
            // resumed from it sends without marking one (#102).
            responds_to: None,
        },
        attachments,
        server_email_id: email_id.to_owned(),
    };
    Ok(cache.import_draft(imported).await?)
}

/// Open the Drafts-mailbox message `email_id` for editing: this device's
/// draft if it has one, else the server's, fetched by [`import`].
pub async fn resume(
    client: &JmapClient,
    cache: &CacheHandle,
    account_id: &str,
    email_id: &str,
) -> Result<SavedDraft, JmapError> {
    let id = import(client, cache, account_id, email_id).await?;
    cache
        .load_draft(id)
        .await?
        .ok_or_else(|| JmapError::Protocol("The draft was discarded".into()))
}

/// Push each of an account's drafts that the server doesn't have as it is
/// here: ones saved offline, or before the app quit. Returns how many.
pub async fn push_pending(
    client: &JmapClient,
    cache: &CacheHandle,
    account_id: &str,
    drafts_mailbox_id: &str,
) -> Result<usize, JmapError> {
    let mut pushed = 0;
    for summary in cache.list_drafts(account_id.to_owned()).await? {
        if let DraftSync::Synced { .. } = summary.sync {
            continue;
        }
        push(client, cache, &summary.id, drafts_mailbox_id).await?;
        pushed += 1;
    }
    Ok(pushed)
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

/// A draft's text from its `textBody` parts, with LF line endings as the
/// editors keep them. Servers differ: Stalwart and Cyrus give back what was
/// sent, James converts it to CRLF, as a message on the wire has it.
fn draft_body(email: &Value) -> String {
    email["textBody"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|part| part["partId"].as_str())
        .filter_map(|part_id| email["bodyValues"][part_id]["value"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
        .replace("\r\n", "\n")
}

/// A JMAP address list in the form people type: `Name <addr>, addr`.
/// A draft's recipients as the user typed them. The server's parsed list
/// (`to`, `cc`) has names decoded, but servers differ on an entry that isn't
/// an address yet (`jo`): Stalwart keeps it, Cyrus drops it. So go by the
/// raw header, in its order, taking each entry the server parsed from its
/// parsed list and keeping the rest as typed.
fn draft_recipients(parsed: &Value, raw: Option<&str>) -> String {
    let parsed: Vec<(Option<&str>, &str)> = parsed
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| Some((a["name"].as_str(), a["email"].as_str()?)))
        .collect();
    let unfolded = raw.unwrap_or_default().replace(['\r', '\n'], " ");
    let mut taken = vec![false; parsed.len()];
    let mut out = Vec::new();
    for typed in parse_unfinished_address_list(&unfolded) {
        // Stalwart writes an unfinished entry as `<jo>`.
        let email = typed.email.trim_start_matches('<').trim_end_matches('>');
        let found = parsed
            .iter()
            .enumerate()
            .position(|(i, (_, parsed))| !taken[i] && parsed.eq_ignore_ascii_case(email));
        match found {
            Some(i) => {
                taken[i] = true;
                out.push(format_address(parsed[i].0, parsed[i].1));
            }
            None => out.push(format_address(typed.name.as_deref(), email)),
        }
    }
    // Anything parsed that the raw header didn't yield (no raw header).
    for (i, (name, email)) in parsed.iter().enumerate() {
        if !taken[i] {
            out.push(format_address(*name, email));
        }
    }
    out.join(", ")
}

fn warn_not_destroyed(set: &Value, old: &str) {
    let Some(err) = set["notDestroyed"].get(old) else {
        return;
    };
    if err["type"].as_str() != Some("notFound") {
        log::warn!("Draft's old server copy {old} not destroyed: {err}");
    }
}

/// Upload one attachment. A 413 means the server's real limit is lower
/// than it said: say which file.
async fn upload_attachment(
    client: &JmapClient,
    attachment: &AttachmentData,
) -> Result<String, JmapError> {
    match client
        .upload_blob(&attachment.data, &attachment.mime_type)
        .await
    {
        Err(JmapError::Status { status: 413, .. }) => Err(AttachmentRefusal::RefusedByServer {
            what: attachment.filename.clone(),
        }
        .into()),
        other => other,
    }
}

#[cfg(test)]
#[path = "sync_tests.rs"]
mod tests;
