//! Flag operations, moves, deletes, and search.

use serde_json::Value;

use crate::engine::client::{JmapClient, JmapError};
use crate::engine::models::MessageSummary;
use crate::engine::types::FlagOp;

use super::junk::{JunkTraining, move_patch};
use super::query::{QueryResult, SUMMARY_PROPERTIES, parse_email_list, parse_query_result};

// ---------------------------------------------------------------------------
// Flag operations (Email/set keyword patches)
// ---------------------------------------------------------------------------

/// Apply a flag operation to an email.
///
/// Uses JMAP keyword patches: `keywords/$seen: true` or `keywords/$seen: null`.
/// Setting to `null` removes the keyword (JMAP convention for patch-delete).
pub async fn set_flag(client: &JmapClient, email_id: &str, op: &FlagOp) -> Result<(), JmapError> {
    let patch = flag_op_to_patch(op);
    let call = client.method(
        "Email/set",
        serde_json::json!({
            "update": {
                email_id: patch,
            },
        }),
        "f0",
    );

    let resp = client.call(vec![call]).await?;
    check_set_errors(&resp, "f0")
}

/// One `Email/set` per `maxObjectsInSet` of `items`, in order (#98). Stops
/// at the first failure; the chunks before it stay applied, so a large
/// change isn't all-or-nothing.
async fn set_in_chunks<T>(
    client: &JmapClient,
    items: &[T],
    call_id: &str,
    args: impl Fn(&[T]) -> Value,
) -> Result<(), JmapError> {
    for chunk in items.chunks(client.limits().max_objects_in_set) {
        let call = client.method("Email/set", args(chunk), call_id);
        let resp = client.call(vec![call]).await?;
        check_set_errors(&resp, call_id)?;
    }
    Ok(())
}

/// Apply flag operations to multiple emails, `maxObjectsInSet` at a time.
pub async fn set_flags_batch(
    client: &JmapClient,
    ops: &[(String, FlagOp)],
) -> Result<(), JmapError> {
    set_in_chunks(client, ops, "fb0", |chunk| {
        let update: serde_json::Map<String, Value> = chunk
            .iter()
            .map(|(email_id, op)| (email_id.clone(), flag_op_to_patch(op)))
            .collect();
        serde_json::json!({ "update": update })
    })
    .await
}

/// Convert a FlagOp to a JMAP keyword patch object.
fn flag_op_to_patch(op: &FlagOp) -> Value {
    match op {
        FlagOp::SetSeen(true) => serde_json::json!({ "keywords/$seen": true }),
        FlagOp::SetSeen(false) => serde_json::json!({ "keywords/$seen": null }),
        FlagOp::SetFlagged(true) => serde_json::json!({ "keywords/$flagged": true }),
        FlagOp::SetFlagged(false) => serde_json::json!({ "keywords/$flagged": null }),
    }
}

// ---------------------------------------------------------------------------
// Move + Delete (Email/set mailboxIds + destroy)
// ---------------------------------------------------------------------------

/// Move an email from one mailbox to another.
///
/// Patches `mailboxIds` to remove the source and add the destination.
pub async fn move_to(
    client: &JmapClient,
    email_id: &str,
    from_mailbox: &str,
    to_mailbox: &str,
) -> Result<(), JmapError> {
    let patch = move_patch(from_mailbox, to_mailbox, JunkTraining::Leave);

    let call = client.method(
        "Email/set",
        serde_json::json!({
            "update": { email_id: patch },
        }),
        "mv0",
    );

    let resp = client.call(vec![call]).await?;
    check_set_errors(&resp, "mv0")
}

/// Move several emails from one mailbox to another, `maxObjectsInSet` at a
/// time, with the spam training the move implies (#104).
pub async fn move_batch(
    client: &JmapClient,
    email_ids: &[String],
    from_mailbox: &str,
    to_mailbox: &str,
    junk: JunkTraining,
) -> Result<(), JmapError> {
    let patch = move_patch(from_mailbox, to_mailbox, junk);
    set_in_chunks(client, email_ids, "mvb0", |chunk| {
        let update: serde_json::Map<String, Value> =
            chunk.iter().map(|id| (id.clone(), patch.clone())).collect();
        serde_json::json!({ "update": update })
    })
    .await
}

/// Move an email to the trash mailbox.
pub async fn trash(
    client: &JmapClient,
    email_id: &str,
    current_mailbox: &str,
    trash_mailbox: &str,
) -> Result<(), JmapError> {
    move_to(client, email_id, current_mailbox, trash_mailbox).await
}

/// Permanently destroy emails (cannot be undone), `maxObjectsInSet` at a
/// time.
pub async fn destroy(client: &JmapClient, email_ids: &[String]) -> Result<(), JmapError> {
    set_in_chunks(
        client,
        email_ids,
        "d0",
        |chunk| serde_json::json!({ "destroy": chunk }),
    )
    .await
}

// ---------------------------------------------------------------------------
// Search
// ---------------------------------------------------------------------------

/// Search filter for Email/query (RFC 8621 §4.4.1).
///
/// Fields are ANDed together. Only non-None fields are included in the filter.
#[derive(Debug, Default)]
pub struct SearchFilter {
    /// Full-text search across subject, body, from, to, etc.
    pub text: Option<String>,
    /// Search in subject only.
    pub subject: Option<String>,
    /// Search in from addresses.
    pub from: Option<String>,
    /// Search in to addresses.
    pub to: Option<String>,
    /// Restrict to a specific mailbox.
    pub in_mailbox: Option<String>,
    /// Only emails with attachments.
    pub has_attachment: Option<bool>,
    /// Emails received after this date (RFC 3339).
    pub after: Option<String>,
    /// Emails received before this date (RFC 3339).
    pub before: Option<String>,
}

impl SearchFilter {
    fn to_json(&self) -> Value {
        let mut filter = serde_json::Map::new();
        if let Some(ref text) = self.text {
            filter.insert("text".into(), Value::String(text.clone()));
        }
        if let Some(ref subject) = self.subject {
            filter.insert("subject".into(), Value::String(subject.clone()));
        }
        if let Some(ref from) = self.from {
            filter.insert("from".into(), Value::String(from.clone()));
        }
        if let Some(ref to) = self.to {
            filter.insert("to".into(), Value::String(to.clone()));
        }
        if let Some(ref mailbox_id) = self.in_mailbox {
            filter.insert("inMailbox".into(), Value::String(mailbox_id.clone()));
        }
        if let Some(has) = self.has_attachment {
            filter.insert("hasAttachment".into(), Value::Bool(has));
        }
        if let Some(ref after) = self.after {
            filter.insert("after".into(), Value::String(after.clone()));
        }
        if let Some(ref before) = self.before {
            filter.insert("before".into(), Value::String(before.clone()));
        }
        Value::Object(filter)
    }
}

/// Server-side search: Email/query with filters, then Email/get for results.
///
/// Returns matched messages with full summary data. Uses result references
/// to batch query+get in a single HTTP request.
pub async fn search(
    client: &JmapClient,
    filter: &SearchFilter,
    limit: u32,
) -> Result<(Vec<MessageSummary>, QueryResult), JmapError> {
    let query_call = client.method(
        "Email/query",
        serde_json::json!({
            "filter": filter.to_json(),
            "sort": [{ "property": "receivedAt", "isAscending": false }],
            "limit": limit,
            "calculateTotal": true,
        }),
        "sq0",
    );

    let get_call = client.method(
        "Email/get",
        serde_json::json!({
            "#ids": JmapClient::result_ref("sq0", "Email/query", "/ids"),
            "properties": SUMMARY_PROPERTIES,
        }),
        "sg0",
    );

    let resp = client.call(vec![query_call, get_call]).await?;

    let query_resp = resp
        .method_responses
        .iter()
        .find(|mc| mc.2 == "sq0")
        .ok_or_else(|| JmapError::Protocol("Missing search query response".into()))?;
    let query_result = parse_query_result(&query_resp.1)?;

    let get_resp = resp
        .method_responses
        .iter()
        .find(|mc| mc.2 == "sg0")
        .ok_or_else(|| JmapError::Protocol("Missing search get response".into()))?;
    let messages = parse_email_list(&get_resp.1)?;

    Ok((messages, query_result))
}

/// The `Email/set` response to `call_id`: an error for the first email
/// it didn't update, create or destroy.
pub(crate) fn check_set_errors(
    resp: &crate::engine::client::JmapResponse,
    call_id: &str,
) -> Result<(), JmapError> {
    let set_resp = crate::engine::error::response(resp, call_id, "Email/set")?;
    crate::engine::error::check_set(set_resp, "Email/set")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flag_op_seen_true_patch() {
        let patch = flag_op_to_patch(&FlagOp::SetSeen(true));
        assert_eq!(patch["keywords/$seen"], true);
    }

    #[test]
    fn flag_op_seen_false_patch() {
        let patch = flag_op_to_patch(&FlagOp::SetSeen(false));
        assert!(patch["keywords/$seen"].is_null());
    }

    #[test]
    fn flag_op_flagged_true_patch() {
        let patch = flag_op_to_patch(&FlagOp::SetFlagged(true));
        assert_eq!(patch["keywords/$flagged"], true);
    }

    #[test]
    fn flag_op_flagged_false_patch() {
        let patch = flag_op_to_patch(&FlagOp::SetFlagged(false));
        assert!(patch["keywords/$flagged"].is_null());
    }

    #[test]
    fn check_set_errors_passes_on_success() {
        let resp = crate::engine::client::JmapResponse {
            method_responses: vec![crate::engine::client::MethodCall(
                "Email/set".into(),
                serde_json::json!({
                    "updated": { "M001": null },
                    "notUpdated": {}
                }),
                "f0".into(),
            )],
            session_state: None,
        };
        assert!(check_set_errors(&resp, "f0").is_ok());
    }

    #[test]
    fn check_set_errors_returns_not_found() {
        let resp = crate::engine::client::JmapResponse {
            method_responses: vec![crate::engine::client::MethodCall(
                "Email/set".into(),
                serde_json::json!({
                    "updated": {},
                    "notUpdated": {
                        "M001": {
                            "type": "notFound",
                            "description": "Email not found"
                        }
                    }
                }),
                "f0".into(),
            )],
            session_state: None,
        };
        let err = check_set_errors(&resp, "f0").unwrap_err();
        assert!(
            matches!(
                err,
                JmapError::SetFailed { ref id, kind: crate::engine::error::SetErrorKind::NotFound, .. }
                    if id == "M001"
            ),
            "should return a NotFound set failure"
        );
    }

    #[test]
    fn check_set_errors_returns_the_set_error_kind() {
        let resp = crate::engine::client::JmapResponse {
            method_responses: vec![crate::engine::client::MethodCall(
                "Email/set".into(),
                serde_json::json!({
                    "updated": {},
                    "notUpdated": {
                        "M001": {
                            "type": "forbidden",
                            "description": "Not allowed"
                        }
                    }
                }),
                "f0".into(),
            )],
            session_state: None,
        };
        let err = check_set_errors(&resp, "f0").unwrap_err();
        assert!(matches!(
            err,
            JmapError::SetFailed {
                kind: crate::engine::error::SetErrorKind::Forbidden,
                ..
            }
        ));
    }

    #[test]
    fn search_filter_text_only() {
        let filter = SearchFilter {
            text: Some("invoice".into()),
            ..Default::default()
        };
        let json = filter.to_json();
        assert_eq!(json["text"], "invoice");
        assert!(json.get("from").is_none());
        assert!(json.get("inMailbox").is_none());
    }

    #[test]
    fn search_filter_combined() {
        let filter = SearchFilter {
            from: Some("alice@example.com".into()),
            subject: Some("quarterly report".into()),
            has_attachment: Some(true),
            in_mailbox: Some("mb-inbox".into()),
            ..Default::default()
        };
        let json = filter.to_json();
        assert_eq!(json["from"], "alice@example.com");
        assert_eq!(json["subject"], "quarterly report");
        assert_eq!(json["hasAttachment"], true);
        assert_eq!(json["inMailbox"], "mb-inbox");
        assert!(json.get("text").is_none());
    }

    #[test]
    fn search_filter_date_range() {
        let filter = SearchFilter {
            after: Some("2026-01-01T00:00:00Z".into()),
            before: Some("2026-02-01T00:00:00Z".into()),
            ..Default::default()
        };
        let json = filter.to_json();
        assert_eq!(json["after"], "2026-01-01T00:00:00Z");
        assert_eq!(json["before"], "2026-02-01T00:00:00Z");
    }

    #[test]
    fn search_filter_empty() {
        let filter = SearchFilter::default();
        let json = filter.to_json();
        let obj = json.as_object().unwrap();
        assert!(obj.is_empty(), "default filter should produce empty object");
    }
}
