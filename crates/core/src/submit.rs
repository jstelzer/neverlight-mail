//! JMAP EmailSubmission (RFC 8621 §7).
//!
//! Replaces SMTP entirely — sending is a JSON POST.
//! Creates a draft email, then submits it for delivery in a single batched request.
//!
//! Creation references (RFC 8620 §5.3): When `Email/set` creates an object with
//! creation ID `"draft"`, subsequent methods in the same request can reference
//! it as `"#draft"`. The server resolves this to the actual server-assigned ID.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::address::Recipient;
use crate::client::{JmapClient, JmapError};
use crate::models::AttachmentData;

/// A sender identity from Identity/get.
///
/// Field mapping: JMAP uses camelCase (`mayDelete`), we use snake_case.
/// Parsing is manual rather than serde rename to keep the JSON handling
/// consistent with the rest of the codebase.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Identity {
    pub id: String,
    pub name: String,
    pub email: String,
    /// JMAP field: `mayDelete` (camelCase in JSON).
    pub may_delete: bool,
}

/// Fetch all identities for the account.
///
/// Identities represent sender addresses the user can send from.
pub async fn get_identities(client: &JmapClient) -> Result<Vec<Identity>, JmapError> {
    let call = client.method(
        "Identity/get",
        serde_json::json!({
            "properties": ["id", "name", "email", "mayDelete"],
        }),
        "i0",
    );

    let resp = client.call(vec![call]).await?;

    let list = resp
        .method_responses
        .iter()
        .find(|mc| mc.2 == "i0")
        .and_then(|mc| mc.1.get("list"))
        .and_then(|v| v.as_array())
        .ok_or_else(|| JmapError::RequestError("Missing list in Identity/get response".into()))?;

    Ok(parse_identities(list))
}

/// The identity to send with and the From address to put on the message.
///
/// A configured address picks its identity (`find_identity_for_address`) and
/// is the From address. With no address configured, the server's first
/// identity with a concrete address (not `*@domain`) supplies both.
/// `None` when neither gives an address.
pub fn resolve_sender<'a>(
    identities: &'a [Identity],
    configured: Option<&str>,
) -> Option<(&'a Identity, String)> {
    match configured.filter(|a| !a.is_empty()) {
        Some(address) => {
            find_identity_for_address(identities, address).map(|id| (id, address.to_string()))
        }
        None => identities
            .iter()
            .find(|id| !id.email.starts_with("*@") && id.email.contains('@'))
            .map(|id| (id, id.email.clone())),
    }
}

/// The identity that allows sending as `address`: an exact match, else a
/// `*@domain` identity for its domain. `None` if no identity covers it.
pub fn identity_permitting<'a>(identities: &'a [Identity], address: &str) -> Option<&'a Identity> {
    let address = address.trim().to_lowercase();
    if let Some(id) = identities
        .iter()
        .find(|id| id.email.to_lowercase() == address)
    {
        return Some(id);
    }
    let (_, domain) = address.rsplit_once('@')?;
    let wildcard = format!("*@{domain}");
    identities
        .iter()
        .find(|id| id.email.to_lowercase() == wildcard)
}

/// Find the best identity for a given sender address.
///
/// Matching order:
/// 1. Exact match (`mental@neverlight.com` == `mental@neverlight.com`)
/// 2. Wildcard domain match (`mental@neverlight.com` matches `*@neverlight.com`)
/// 3. Falls back to the first identity if nothing matches
///
/// Returns `None` only when the identity list is empty.
pub fn find_identity_for_address<'a>(
    identities: &'a [Identity],
    from_address: &str,
) -> Option<&'a Identity> {
    identity_permitting(identities, from_address).or_else(|| identities.first())
}

/// Addresses to offer as From, in order: the configured ones, then the
/// server's identities with a concrete address (not `*@domain`) that aren't
/// already listed. A `*@domain` identity also allows any typed address in
/// its domain (`identity_permitting`).
pub fn sender_choices(configured: &[String], identities: &[Identity]) -> Vec<String> {
    let mut choices: Vec<String> = Vec::new();
    let concrete = identities
        .iter()
        .map(|id| id.email.as_str())
        .filter(|e| !e.starts_with("*@") && e.contains('@'));
    for address in configured.iter().map(String::as_str).chain(concrete) {
        let address = address.trim();
        if address.is_empty() || choices.iter().any(|c| c.eq_ignore_ascii_case(address)) {
            continue;
        }
        choices.push(address.to_string());
    }
    choices
}

/// The address to reply from: the first of the original's recipients that
/// an identity allows sending as (exactly or by `*@domain`). `None` when the
/// list doesn't parse or no recipient is one of yours.
pub fn reply_sender(identities: &[Identity], recipients: &str) -> Option<String> {
    crate::address::parse_address_list(recipients)
        .ok()?
        .into_iter()
        .find(|r| identity_permitting(identities, &r.email).is_some())
        .map(|r| r.email)
}

/// An attachment whose blob has already been uploaded to the JMAP server.
pub struct UploadedAttachment {
    pub blob_id: String,
    pub filename: String,
    pub mime_type: String,
    pub size: usize,
}

/// Parameters for sending an email.
pub struct SendRequest<'a> {
    pub identity_id: &'a str,
    pub from: &'a str,
    pub to: &'a [Recipient],
    pub cc: &'a [Recipient],
    pub subject: &'a str,
    pub text_body: &'a str,
    pub html_body: Option<&'a str>,
    pub drafts_mailbox_id: &'a str,
    pub sent_mailbox_id: &'a str,
    /// RFC 5322 Message-ID of the parent message (for replies).
    pub in_reply_to: Option<&'a str>,
    /// Space-separated RFC 5322 Message-ID chain (for threading).
    pub references: Option<&'a str>,
    /// Pre-uploaded attachments (blob IDs resolved before calling send).
    pub attachments: &'a [UploadedAttachment],
}

/// A JMAP EmailAddress object: `email`, plus `name` when there is one.
fn address_json(r: &Recipient) -> Value {
    match &r.name {
        Some(name) => serde_json::json!({ "name": name, "email": r.email }),
        None => serde_json::json!({ "email": r.email }),
    }
}

/// Build the Email/set create object for a draft.
///
/// Separated from `send()` so the exact JSON payload is unit-testable
/// without a live server.
///
/// When attachments are present, builds a `multipart/mixed` structure:
/// the text body (and optional HTML body) as inline parts, followed by
/// attachment parts referencing pre-uploaded blob IDs (RFC 8621 §4.1.4).
fn build_draft_create(req: &SendRequest<'_>) -> Value {
    let to_addrs: Vec<Value> = req.to.iter().map(address_json).collect();
    let cc_addrs: Vec<Value> = req.cc.iter().map(address_json).collect();

    let mut email_create = serde_json::json!({
        "mailboxIds": { (req.drafts_mailbox_id): true },
        "from": [{ "email": req.from }],
        "to": to_addrs,
        "cc": cc_addrs,
        "subject": req.subject,
        "keywords": { "$draft": true },
        "bodyValues": {
            "text": { "value": req.text_body },
        },
        "textBody": [{ "partId": "text", "type": "text/plain" }],
    });

    // Only include htmlBody when HTML content is provided.
    // Omitting it entirely tells the server this is a plain-text-only message.
    if let Some(html) = req.html_body {
        email_create["bodyValues"]["html"] = serde_json::json!({ "value": html });
        email_create["htmlBody"] = serde_json::json!([{ "partId": "html", "type": "text/html" }]);
    }

    // Attachments: each references a pre-uploaded blobId (RFC 8621 §4.1.4).
    if !req.attachments.is_empty() {
        let att_parts: Vec<Value> = req
            .attachments
            .iter()
            .map(|att| {
                serde_json::json!({
                    "blobId": att.blob_id,
                    "type": att.mime_type,
                    "name": att.filename,
                    "disposition": "attachment",
                    "size": att.size,
                })
            })
            .collect();
        email_create["attachments"] = Value::Array(att_parts);
    }

    // Threading headers (RFC 8621 §4.1.4: inReplyTo and references are String[] arrays).
    if let Some(irt) = req.in_reply_to {
        email_create["inReplyTo"] = serde_json::json!([irt]);
    }
    if let Some(refs) = req.references {
        let ids: Vec<&str> = refs.split_whitespace().collect();
        email_create["references"] = serde_json::json!(ids);
    }

    email_create
}

/// Build the EmailSubmission/set create object.
///
/// Uses `"#draft"` as a creation reference (RFC 8620 §5.3) to reference the
/// email created by `Email/set { create: { "draft": ... } }` in the same request.
///
/// The `envelope` is intentionally omitted. Per RFC 8621 §7, the server derives
/// it from the email headers and the identity when not provided. This avoids
/// SMTP relay rejections for custom-domain addresses (e.g. Fastmail validating
/// `mailFrom` independently of the identity's allowed addresses).
fn build_submission_create(req: &SendRequest<'_>) -> Value {
    serde_json::json!({
        "identityId": req.identity_id,
        "emailId": "#draft",
    })
}

/// Build the onSuccessUpdateEmail patch for post-send cleanup.
///
/// Moves the email from Drafts to Sent, removes the $draft keyword,
/// and marks as $seen (app behavior choice — sent mail shows as read).
fn build_on_success_patch(req: &SendRequest<'_>) -> Value {
    let drafts_key = format!("mailboxIds/{}", req.drafts_mailbox_id);
    let sent_key = format!("mailboxIds/{}", req.sent_mailbox_id);

    serde_json::json!({
        (drafts_key): null,
        (sent_key): true,
        "keywords/$draft": null,
        "keywords/$seen": true,
    })
}

/// Upload attachments to the JMAP blob store, returning metadata with blob IDs.
pub async fn upload_attachments(
    client: &JmapClient,
    attachments: &[AttachmentData],
) -> Result<Vec<UploadedAttachment>, JmapError> {
    let mut uploaded = Vec::with_capacity(attachments.len());
    for att in attachments {
        let blob_id = client.upload_blob(&att.data, &att.mime_type).await?;
        log::debug!(
            "Uploaded attachment '{}' ({}, {} bytes) → blobId={}",
            att.filename,
            att.mime_type,
            att.data.len(),
            blob_id,
        );
        uploaded.push(UploadedAttachment {
            blob_id,
            filename: att.filename.clone(),
            mime_type: att.mime_type.clone(),
            size: att.data.len(),
        });
    }
    Ok(uploaded)
}

/// Send an email using a single batched request:
/// 1. `Email/set` create — creates the draft with body parts
/// 2. `EmailSubmission/set` — submits for delivery via creation reference `#draft`
/// 3. `onSuccessUpdateEmail` — moves from Drafts→Sent on success
pub async fn send(client: &JmapClient, req: &SendRequest<'_>) -> Result<String, JmapError> {
    log::info!(
        "submit::send: from={}, to={:?}, cc={:?}, identity={}, subject={}",
        req.from,
        req.to,
        req.cc,
        req.identity_id,
        req.subject,
    );
    log::debug!(
        "submit::send: drafts_mailbox={}, sent_mailbox={}",
        req.drafts_mailbox_id,
        req.sent_mailbox_id,
    );

    let email_create = build_draft_create(req);
    let submission_create = build_submission_create(req);
    let on_success_patch = build_on_success_patch(req);

    log::debug!("submit::send: draft payload: {}", email_create);
    log::debug!("submit::send: submission payload: {}", submission_create);

    let create_call = client.method(
        "Email/set",
        serde_json::json!({
            "create": { "draft": email_create },
        }),
        "c0",
    );

    let submit_call = client.method(
        "EmailSubmission/set",
        serde_json::json!({
            "create": { "send": submission_create },
            "onSuccessUpdateEmail": {
                "#send": on_success_patch,
            },
        }),
        "s0",
    );

    log::info!("submit::send: calling JMAP (Email/set + EmailSubmission/set)");
    let resp = client.call(vec![create_call, submit_call]).await?;
    log::debug!(
        "submit::send: got {} method responses",
        resp.method_responses.len(),
    );

    // Check for Email/set create errors
    let create_resp = resp.method_responses.iter().find(|mc| mc.2 == "c0");
    if let Some(cr) = create_resp {
        log::debug!("submit::send: Email/set response: {}", cr.1);
        if let Some(errors) = cr.1.get("notCreated").and_then(|v| v.as_object()) {
            if let Some(err) = errors.get("draft") {
                let err_type = err
                    .get("type")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown");
                let desc = err
                    .get("description")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                log::error!(
                    "submit::send: Email/set create failed: type={}, desc={}",
                    err_type,
                    desc,
                );
                return Err(JmapError::MethodError {
                    method: "Email/set create".into(),
                    error_type: err_type.into(),
                    description: desc.into(),
                });
            }
        }
    }

    // Check for EmailSubmission/set errors
    let submit_resp = resp.method_responses.iter().find(|mc| mc.2 == "s0");
    if let Some(sr) = submit_resp {
        log::debug!("submit::send: EmailSubmission/set response: {}", sr.1);
        if let Some(errors) = sr.1.get("notCreated").and_then(|v| v.as_object()) {
            if let Some(err) = errors.get("send") {
                let err_type = err
                    .get("type")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown");
                let desc = err
                    .get("description")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                log::error!(
                    "submit::send: EmailSubmission/set failed: type={}, desc={}",
                    err_type,
                    desc,
                );
                return Err(JmapError::MethodError {
                    method: "EmailSubmission/set".into(),
                    error_type: err_type.into(),
                    description: desc.into(),
                });
            }
        }
    }

    // Extract the created email ID
    let email_id = create_resp
        .and_then(|cr| cr.1.get("created"))
        .and_then(|v| v.get("draft"))
        .and_then(|v| v.get("id"))
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();

    log::info!("submit::send: success, email_id={}", email_id);
    Ok(email_id)
}

// ---------------------------------------------------------------------------
// Parsing helpers
// ---------------------------------------------------------------------------

fn parse_identities(list: &[Value]) -> Vec<Identity> {
    list.iter()
        .map(|item| Identity {
            id: item
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            name: item
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            email: item
                .get("email")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            may_delete: item
                .get("mayDelete")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_request() -> SendRequest<'static> {
        SendRequest {
            identity_id: "id-1",
            from: "alice@example.com",
            to: &[],
            cc: &[],
            subject: "Test",
            text_body: "Hello",
            html_body: None,
            drafts_mailbox_id: "mb-drafts",
            sent_mailbox_id: "mb-sent",
            in_reply_to: None,
            references: None,
            attachments: &[],
        }
    }

    // -- Identity parsing --

    #[test]
    fn parses_identity_list() {
        let list: Vec<Value> = serde_json::from_value(serde_json::json!([
            {
                "id": "id-1",
                "name": "Jason Stelzer",
                "email": "jason@example.com",
                "mayDelete": false
            },
            {
                "id": "id-2",
                "name": "Jay",
                "email": "jay@neverlight.com",
                "mayDelete": true
            }
        ]))
        .unwrap();

        let identities = parse_identities(&list);
        assert_eq!(identities.len(), 2);
        assert_eq!(identities[0].id, "id-1");
        assert_eq!(identities[0].email, "jason@example.com");
        assert!(!identities[0].may_delete);
        assert_eq!(identities[1].name, "Jay");
        assert!(identities[1].may_delete);
    }

    #[test]
    fn identity_handles_missing_fields() {
        let list: Vec<Value> = serde_json::from_value(serde_json::json!([
            { "id": "id-1" }
        ]))
        .unwrap();

        let identities = parse_identities(&list);
        assert_eq!(identities.len(), 1);
        assert_eq!(identities[0].id, "id-1");
        assert_eq!(identities[0].name, "");
        assert_eq!(identities[0].email, "");
    }

    // -- Draft payload: plain text only --

    #[test]
    fn draft_plain_text_only_omits_html_body() {
        let to = vec![Recipient::new("bob@example.com")];
        let req = SendRequest {
            to: &to,
            ..sample_request()
        };

        let draft = build_draft_create(&req);

        // textBody should reference "text" part
        assert_eq!(draft["textBody"][0]["partId"], "text");
        assert_eq!(draft["textBody"][0]["type"], "text/plain");

        // htmlBody should NOT be present
        assert!(
            draft.get("htmlBody").is_none(),
            "htmlBody should be omitted for plain-text-only"
        );

        // bodyValues should only have "text"
        assert!(draft["bodyValues"].get("text").is_some());
        assert!(draft["bodyValues"].get("html").is_none());
        assert_eq!(draft["bodyValues"]["text"]["value"], "Hello");
    }

    // -- Draft payload: text + html --

    #[test]
    fn draft_with_html_includes_html_body() {
        let to = vec![Recipient::new("bob@example.com")];
        let req = SendRequest {
            to: &to,
            html_body: Some("<p>Hello</p>"),
            ..sample_request()
        };

        let draft = build_draft_create(&req);

        // textBody present
        assert_eq!(draft["textBody"][0]["partId"], "text");

        // htmlBody present and references html part
        assert_eq!(draft["htmlBody"][0]["partId"], "html");
        assert_eq!(draft["htmlBody"][0]["type"], "text/html");

        // bodyValues has both
        assert_eq!(draft["bodyValues"]["text"]["value"], "Hello");
        assert_eq!(draft["bodyValues"]["html"]["value"], "<p>Hello</p>");
    }

    // -- Draft payload: multiple recipients --

    #[test]
    fn draft_multiple_recipients() {
        let to = vec![
            Recipient::new("bob@example.com"),
            Recipient::new("carol@example.com"),
        ];
        let cc = vec![Recipient::new("dave@example.com")];
        let req = SendRequest {
            to: &to,
            cc: &cc,
            ..sample_request()
        };

        let draft = build_draft_create(&req);

        let to_arr = draft["to"].as_array().unwrap();
        assert_eq!(to_arr.len(), 2);
        assert_eq!(to_arr[0]["email"], "bob@example.com");
        assert_eq!(to_arr[1]["email"], "carol@example.com");

        let cc_arr = draft["cc"].as_array().unwrap();
        assert_eq!(cc_arr.len(), 1);
        assert_eq!(cc_arr[0]["email"], "dave@example.com");
    }

    #[test]
    fn draft_recipient_names_are_sent_when_present() {
        let to = vec![Recipient {
            name: Some("Bob Example".into()),
            email: "bob@example.com".into(),
        }];
        let req = SendRequest {
            to: &to,
            ..sample_request()
        };
        let draft = build_draft_create(&req);
        assert_eq!(
            draft["to"][0],
            serde_json::json!({ "name": "Bob Example", "email": "bob@example.com" })
        );
    }

    // -- Submission payload --

    #[test]
    fn submission_references_draft_creation_id() {
        let to = vec![Recipient::new("bob@example.com")];
        let req = SendRequest {
            to: &to,
            ..sample_request()
        };

        let sub = build_submission_create(&req);

        // emailId uses creation reference (RFC 8620 §5.3)
        assert_eq!(sub["emailId"], "#draft");
        assert_eq!(sub["identityId"], "id-1");
        // envelope is intentionally omitted — server derives it from headers + identity
        assert!(sub.get("envelope").is_none());
    }

    // -- On-success patch --

    #[test]
    fn on_success_patch_moves_drafts_to_sent() {
        let req = sample_request();
        let patch = build_on_success_patch(&req);

        // Removes from drafts
        assert!(patch["mailboxIds/mb-drafts"].is_null());
        // Adds to sent
        assert_eq!(patch["mailboxIds/mb-sent"], true);
        // Removes draft keyword
        assert!(patch["keywords/$draft"].is_null());
        // Marks as seen (app behavior)
        assert_eq!(patch["keywords/$seen"], true);
    }

    // -- Draft payload: mailbox and metadata --

    #[test]
    fn draft_targets_correct_mailbox() {
        let to = vec![Recipient::new("bob@example.com")];
        let req = SendRequest {
            to: &to,
            ..sample_request()
        };

        let draft = build_draft_create(&req);

        assert_eq!(draft["mailboxIds"]["mb-drafts"], true);
        assert_eq!(draft["subject"], "Test");
        assert_eq!(draft["from"][0]["email"], "alice@example.com");
        assert_eq!(draft["keywords"]["$draft"], true);
    }

    // -- Draft payload: threading headers --

    #[test]
    fn draft_omits_threading_headers_when_none() {
        let to = vec![Recipient::new("bob@example.com")];
        let req = SendRequest {
            to: &to,
            ..sample_request()
        };
        let draft = build_draft_create(&req);
        assert!(draft.get("inReplyTo").is_none());
        assert!(draft.get("references").is_none());
    }

    #[test]
    fn draft_includes_in_reply_to() {
        let to = vec![Recipient::new("bob@example.com")];
        let req = SendRequest {
            to: &to,
            in_reply_to: Some("<parent@example.com>"),
            ..sample_request()
        };
        let draft = build_draft_create(&req);
        let irt = draft["inReplyTo"].as_array().unwrap();
        assert_eq!(irt.len(), 1);
        assert_eq!(irt[0], "<parent@example.com>");
    }

    #[test]
    fn draft_includes_references_chain() {
        let to = vec![Recipient::new("bob@example.com")];
        let req = SendRequest {
            to: &to,
            references: Some("<root@example.com> <parent@example.com>"),
            ..sample_request()
        };
        let draft = build_draft_create(&req);
        let refs = draft["references"].as_array().unwrap();
        assert_eq!(refs.len(), 2);
        assert_eq!(refs[0], "<root@example.com>");
        assert_eq!(refs[1], "<parent@example.com>");
    }

    // -- Identity matching --

    fn test_identities() -> Vec<Identity> {
        vec![
            Identity {
                id: "id-fm".into(),
                name: "Jason Stelzer".into(),
                email: "jstelzer@fastmail.com".into(),
                may_delete: false,
            },
            Identity {
                id: "id-nl".into(),
                name: "Jason Stelzer".into(),
                email: "*@neverlight.com".into(),
                may_delete: false,
            },
            Identity {
                id: "id-eb".into(),
                name: "Jason Stelzer".into(),
                email: "cynic@elitistbastard.com".into(),
                may_delete: true,
            },
        ]
    }

    #[test]
    fn identity_exact_match() {
        let ids = test_identities();
        let found = find_identity_for_address(&ids, "jstelzer@fastmail.com").unwrap();
        assert_eq!(found.id, "id-fm");
    }

    #[test]
    fn identity_exact_match_case_insensitive() {
        let ids = test_identities();
        let found = find_identity_for_address(&ids, "Jstelzer@Fastmail.COM").unwrap();
        assert_eq!(found.id, "id-fm");
    }

    #[test]
    fn identity_wildcard_domain_match() {
        let ids = test_identities();
        let found = find_identity_for_address(&ids, "mental@neverlight.com").unwrap();
        assert_eq!(found.id, "id-nl");
    }

    #[test]
    fn identity_wildcard_any_localpart() {
        let ids = test_identities();
        let found = find_identity_for_address(&ids, "anything@neverlight.com").unwrap();
        assert_eq!(found.id, "id-nl");
    }

    #[test]
    fn identity_wildcard_case_insensitive() {
        let ids = test_identities();
        let found = find_identity_for_address(&ids, "Mental@Neverlight.COM").unwrap();
        assert_eq!(found.id, "id-nl");
    }

    #[test]
    fn identity_fallback_to_first() {
        let ids = test_identities();
        let found = find_identity_for_address(&ids, "unknown@other.com").unwrap();
        assert_eq!(found.id, "id-fm");
    }

    #[test]
    fn identity_empty_list_returns_none() {
        assert!(find_identity_for_address(&[], "foo@bar.com").is_none());
    }

    #[test]
    fn only_a_matching_identity_permits_an_address() {
        let ids = test_identities();
        assert_eq!(
            identity_permitting(&ids, " Anyone@Neverlight.com ").map(|i| i.id.as_str()),
            Some("id-nl")
        );
        assert_eq!(
            identity_permitting(&ids, "cynic@elitistbastard.com").map(|i| i.id.as_str()),
            Some("id-eb")
        );
        assert!(identity_permitting(&ids, "someone@other.com").is_none());
        assert!(identity_permitting(&ids, "not-an-address").is_none());
    }

    #[test]
    fn sender_choices_list_configured_then_concrete_identities_once() {
        let ids = test_identities();
        let configured = vec![
            "mental@neverlight.com".to_string(),
            "JStelzer@fastmail.com".to_string(),
            " ".to_string(),
        ];
        assert_eq!(
            sender_choices(&configured, &ids),
            [
                "mental@neverlight.com",
                "JStelzer@fastmail.com",
                "cynic@elitistbastard.com"
            ]
        );
        assert_eq!(
            sender_choices(&[], &ids),
            ["jstelzer@fastmail.com", "cynic@elitistbastard.com"]
        );
    }

    #[test]
    fn reply_comes_from_the_recipient_address_that_is_yours() {
        let ids = test_identities();
        assert_eq!(
            reply_sender(
                &ids,
                "Friend <f@other.com>, \"Me, Really\" <random@neverlight.com>"
            )
            .as_deref(),
            Some("random@neverlight.com")
        );
        assert_eq!(reply_sender(&ids, "f@other.com"), None);
        assert_eq!(reply_sender(&ids, "not a list"), None);
    }

    #[test]
    fn sender_is_the_configured_address_with_its_identity() {
        let ids = test_identities();
        let (identity, from) = resolve_sender(&ids, Some("mental@neverlight.com")).unwrap();
        assert_eq!(identity.id, "id-nl");
        assert_eq!(from, "mental@neverlight.com");
    }

    #[test]
    fn sender_without_configuration_is_the_first_concrete_identity() {
        let mut ids = test_identities();
        ids.rotate_left(1); // wildcard first
        for configured in [None, Some("")] {
            let (identity, from) = resolve_sender(&ids, configured).unwrap();
            assert_eq!(identity.id, "id-eb");
            assert_eq!(from, "cynic@elitistbastard.com");
        }
    }

    #[test]
    fn no_sender_without_configuration_or_concrete_identity() {
        let wildcard_only = vec![test_identities().remove(1)];
        assert!(resolve_sender(&wildcard_only, None).is_none());
        assert!(resolve_sender(&[], None).is_none());
    }

    // -- Draft payload: attachments --

    #[test]
    fn draft_without_attachments_omits_attachments_field() {
        let to = vec![Recipient::new("bob@example.com")];
        let req = SendRequest {
            to: &to,
            ..sample_request()
        };
        let draft = build_draft_create(&req);
        assert!(
            draft.get("attachments").is_none(),
            "attachments should be omitted when empty"
        );
    }

    #[test]
    fn draft_with_one_attachment() {
        let to = vec![Recipient::new("bob@example.com")];
        let atts = vec![UploadedAttachment {
            blob_id: "B1234".into(),
            filename: "report.pdf".into(),
            mime_type: "application/pdf".into(),
            size: 42000,
        }];
        let req = SendRequest {
            to: &to,
            attachments: &atts,
            ..sample_request()
        };
        let draft = build_draft_create(&req);

        // textBody still present
        assert_eq!(draft["textBody"][0]["partId"], "text");

        // attachments array present with one entry
        let att_arr = draft["attachments"].as_array().unwrap();
        assert_eq!(att_arr.len(), 1);
        assert_eq!(att_arr[0]["blobId"], "B1234");
        assert_eq!(att_arr[0]["type"], "application/pdf");
        assert_eq!(att_arr[0]["name"], "report.pdf");
        assert_eq!(att_arr[0]["disposition"], "attachment");
        assert_eq!(att_arr[0]["size"], 42000);
    }

    #[test]
    fn draft_with_multiple_attachments() {
        let to = vec![Recipient::new("bob@example.com")];
        let atts = vec![
            UploadedAttachment {
                blob_id: "B1".into(),
                filename: "photo.jpg".into(),
                mime_type: "image/jpeg".into(),
                size: 150000,
            },
            UploadedAttachment {
                blob_id: "B2".into(),
                filename: "doc.pdf".into(),
                mime_type: "application/pdf".into(),
                size: 8000,
            },
        ];
        let req = SendRequest {
            to: &to,
            attachments: &atts,
            ..sample_request()
        };
        let draft = build_draft_create(&req);

        let att_arr = draft["attachments"].as_array().unwrap();
        assert_eq!(att_arr.len(), 2);
        assert_eq!(att_arr[0]["blobId"], "B1");
        assert_eq!(att_arr[0]["name"], "photo.jpg");
        assert_eq!(att_arr[1]["blobId"], "B2");
        assert_eq!(att_arr[1]["name"], "doc.pdf");
    }

    #[test]
    fn draft_with_attachments_and_html() {
        let to = vec![Recipient::new("bob@example.com")];
        let atts = vec![UploadedAttachment {
            blob_id: "B99".into(),
            filename: "data.csv".into(),
            mime_type: "text/csv".into(),
            size: 500,
        }];
        let req = SendRequest {
            to: &to,
            html_body: Some("<p>See attached</p>"),
            attachments: &atts,
            ..sample_request()
        };
        let draft = build_draft_create(&req);

        // Both text and html body parts
        assert_eq!(draft["textBody"][0]["partId"], "text");
        assert_eq!(draft["htmlBody"][0]["partId"], "html");

        // Attachments also present
        let att_arr = draft["attachments"].as_array().unwrap();
        assert_eq!(att_arr.len(), 1);
        assert_eq!(att_arr[0]["blobId"], "B99");
    }
}
