//! Copying drafts to the server and back (#10): [`push`], [`import`],
//! [`destroy_server_copy`]. The bookkeeping is in `store/draft_sync.rs`.

use serde_json::{Value, json};

use super::fields::{draft_body, draft_recipients};
use super::sweep::{self, Sweep, Swept};
use super::{
    AttachmentRefusal, Draft, DraftId, DraftSync, ImportedDraft, Marked, PushNotice, PushOutcome,
    SavedDraft,
};
use crate::engine::address::parse_unfinished_address_list;
use crate::engine::client::JmapClient;
use crate::engine::error::{JmapError, SetErrorKind, check_set, response};
use crate::engine::models::AttachmentData;
use crate::engine::store::CacheHandle;

/// Copy a draft to the Drafts mailbox `drafts_mailbox_id`, then remove the
/// copy it replaces (#296, `sweep.rs`): read first, it's destroyed only if
/// still a draft. One sent meanwhile (from another device, or by a send
/// whose reply was lost) stays, and the edit is a new draft:
/// `PushNotice::AlreadySent`. One another device replaced or discarded:
/// both versions stay, `PushNotice::ChangedElsewhere`. The draft's own
/// copies left by a push that didn't finish are swept too, by Message-ID,
/// even when it's already synced.
///
/// Attachments are uploaded once; each push then records the new copy's
/// attachment blobs, which last as long as that copy does, and the next
/// push reuses them. Pushes may overlap (an autosave in flight when compose
/// sends): the newest copy is kept and the others destroyed.
///
/// Returns where the draft stands afterwards: `Synced`, or `Behind` if it
/// was edited during the push. `None` if there's no such draft, including
/// one discarded during the push (its new server copy is destroyed).
pub async fn push(
    client: &JmapClient,
    cache: &CacheHandle,
    id: &DraftId,
    drafts_mailbox_id: &str,
) -> Result<Option<PushOutcome>, JmapError> {
    let Some(plan) = cache.draft_push_plan(id.clone()).await? else {
        return Ok(None);
    };
    let replaces = match &plan.saved.sync {
        DraftSync::Synced { server_email_id } => {
            let unswept = cache.unswept_draft_copies(id.clone()).await?;
            if !unswept.is_empty() {
                let up_to = Some(plan.saved.updated_at);
                let keep = Some(server_email_id.as_str());
                if let Err(e) = sweep::own_copies(client, cache, id, &unswept, keep, up_to).await {
                    // Still noted: the next push sweeps them.
                    log::warn!("Copies an earlier push left are swept later: {e}");
                }
            }
            return Ok(Some(PushOutcome {
                sync: plan.saved.sync,
                notice: None,
            }));
        }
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

    // Read before anything is made: a crash after the create doesn't lose
    // the notice.
    let mut notice = match &replaces {
        Some(old) => sweep::replaced_notice(client, cache, id, old, drafts_mailbox_id).await?,
        None => None,
    };

    let updated_at = plan.saved.updated_at;
    let mut email = email_create(&plan.saved, &blob_ids, drafts_mailbox_id);
    let message_id = sweep::new_message_id(&plan.saved.draft.from);
    let note = async |message_id: &str| {
        let account_id = plan.saved.draft.account_id.clone();
        cache
            .note_draft_copy(id.clone(), account_id, message_id.to_owned(), updated_at)
            .await
    };
    if let Some(message_id) = &message_id {
        note(message_id).await?;
        email["messageId"] = json!([message_id]);
    }
    // `Email/set` alone: a back-referenced `Email/get` of the new copy
    // (`#ids` -> `/created/draft/id`, a string, not an array) is refused by
    // Fastmail after the copy exists, which left the copy behind unrecorded.
    // It creates only: the replaced copy is read before it's destroyed.
    let args = json!({ "create": { "draft": email } });
    let resp = match client
        .call(vec![client.method("Email/set", args, "s")])
        .await
    {
        Ok(resp) => resp,
        Err(e) => {
            // It may have landed: noted again, in case a sweep meanwhile
            // dropped the note.
            if let Some(message_id) = &message_id {
                note(message_id).await?;
            }
            return Err(e);
        }
    };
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

    // Record the copy before anything else can fail, so it's never orphaned.
    let marked = cache
        .mark_draft_synced(id.clone(), server_email_id.clone(), updated_at)
        .await?;
    let sync = match marked {
        Marked::Recorded { sync, superseded } => {
            // The copy it replaced, one an overlapping push recorded, and
            // its own left by earlier pushes.
            let mut copies: Vec<String> = replaces.iter().cloned().collect();
            copies.extend(superseded.filter(|s| Some(s) != replaces.as_ref()));
            let own = cache
                .unswept_draft_copies(id.clone())
                .await?
                .into_iter()
                .filter(|c| {
                    c.updated_at <= updated_at && Some(&c.message_id) != message_id.as_ref()
                })
                .map(|c| c.message_id)
                .collect();
            let cleanup = Sweep {
                copies,
                own,
                keep: Some(&server_email_id),
            };
            // The copy is recorded: a failed sweep leaves the rest noted, for
            // the next push.
            match sweep::sweep(client, &cleanup).await {
                Ok(swept) => {
                    if let Swept::SomeSent = swept {
                        notice = Some(PushNotice::AlreadySent);
                    }
                    cache
                        .draft_copies_swept(id.clone(), Some(updated_at))
                        .await?;
                }
                Err(e) => log::warn!("Draft copies left for the next push: {e}"),
            }
            sync
        }
        // Another push of this version or a newer one won, or the draft
        // was discarded: drop this copy, if it's still a draft (it may have
        // been resumed elsewhere and sent).
        Marked::Stale(_) | Marked::Gone => {
            let new = Sweep {
                copies: vec![server_email_id.clone()],
                own: Vec::new(),
                keep: None,
            };
            sweep::sweep(client, &new).await?;
            if let Some(message_id) = message_id {
                cache.forget_draft_copy(message_id).await?;
            }
            return Ok(match marked {
                Marked::Stale(sync) => Some(PushOutcome { sync, notice }),
                _ => None,
            });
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
    Ok(Some(PushOutcome { sync, notice }))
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
            "properties": ["from", "to", "cc", "bcc", "header:To:asRaw", "header:Cc:asRaw",
                           "header:Bcc:asRaw",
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
            bcc: draft_recipients(&email["bcc"], email["header:Bcc:asRaw"].as_str()),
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
/// Copies a push left are swept too (#296): a synced draft's, and those of
/// drafts discarded or sent since.
pub async fn push_pending(
    client: &JmapClient,
    cache: &CacheHandle,
    account_id: &str,
    drafts_mailbox_id: &str,
) -> Result<usize, JmapError> {
    for gone in cache.abandoned_draft_copies(account_id.to_owned()).await? {
        let unswept = cache.unswept_draft_copies(gone.clone()).await?;
        sweep::own_copies(client, cache, &gone, &unswept, None, None).await?;
    }
    let mut pushed = 0;
    for summary in cache.list_drafts(account_id.to_owned()).await? {
        push(client, cache, &summary.id, drafts_mailbox_id).await?;
        if !matches!(summary.sync, DraftSync::Synced { .. }) {
            pushed += 1;
        }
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
        "bcc": recipients(&d.bcc),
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

#[cfg(test)]
#[path = "sync_race_tests.rs"]
mod race_tests;
