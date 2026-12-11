//! Email/query and Email/get for message list display.

use serde_json::Value;

use crate::client::{JmapClient, JmapError};
use crate::models::MessageSummary;
use crate::types::{Flags, State};

/// Default page size for Email/query.
pub const DEFAULT_PAGE_SIZE: u32 = 50;

/// Properties requested for list view (Email/get).
pub(super) const SUMMARY_PROPERTIES: &[&str] = &[
    "id",
    "threadId",
    "mailboxIds",
    "keywords",
    "from",
    "to",
    "cc",
    "replyTo",
    "subject",
    "receivedAt",
    "size",
    "hasAttachment",
    "preview",
    "messageId",
    "inReplyTo",
];

/// Result of an Email/query call.
pub struct QueryResult {
    pub ids: Vec<String>,
    /// Query state (from Email/query `queryState`). Used for Email/queryChanges.
    pub state: State,
    /// Object state (from Email/get `state`). Used for Email/changes.
    pub get_state: Option<State>,
    /// Count of all matches, as the server reported it. `None` when the
    /// server omits `total`: RFC 8620 §5.5 makes it required only with
    /// `calculateTotal`, and some servers (James) omit it anyway. Don't
    /// treat that as zero.
    pub total: Option<u32>,
    pub can_calculate_changes: bool,
}

/// Query emails in a mailbox, sorted by receivedAt descending.
///
/// Uses result references to batch query+get in a single HTTP request.
pub async fn query(
    client: &JmapClient,
    mailbox_id: &str,
    limit: u32,
    position: u32,
) -> Result<QueryResult, JmapError> {
    let call = client.method(
        "Email/query",
        serde_json::json!({
            "filter": { "inMailbox": mailbox_id },
            "sort": [{ "property": "receivedAt", "isAscending": false }],
            "limit": limit,
            "position": position,
            "calculateTotal": true,
        }),
        "q0",
    );

    let resp = client.call(vec![call]).await?;

    let result = resp
        .method_responses
        .iter()
        .find(|mc| mc.2 == "q0")
        .ok_or_else(|| JmapError::Protocol("Missing Email/query response".into()))?;

    parse_query_result(&result.1)
}

/// Query + get in a single batched request using result references.
///
/// Returns email summaries for display in the message list.
pub async fn query_and_get(
    client: &JmapClient,
    mailbox_id: &str,
    limit: u32,
    position: u32,
) -> Result<(Vec<MessageSummary>, QueryResult), JmapError> {
    let query_call = client.method(
        "Email/query",
        serde_json::json!({
            "filter": { "inMailbox": mailbox_id },
            "sort": [{ "property": "receivedAt", "isAscending": false }],
            "limit": limit,
            "position": position,
            "calculateTotal": true,
        }),
        "q0",
    );

    let get_call = client.method(
        "Email/get",
        serde_json::json!({
            "#ids": JmapClient::result_ref("q0", "Email/query", "/ids"),
            "properties": SUMMARY_PROPERTIES,
        }),
        "g0",
    );

    let resp = client.call(vec![query_call, get_call]).await?;

    let query_resp = resp
        .method_responses
        .iter()
        .find(|mc| mc.2 == "q0")
        .ok_or_else(|| JmapError::Protocol("Missing Email/query response".into()))?;
    let mut query_result = parse_query_result(&query_resp.1)?;

    let get_resp = resp
        .method_responses
        .iter()
        .find(|mc| mc.2 == "g0")
        .ok_or_else(|| JmapError::Protocol("Missing Email/get response".into()))?;
    let messages = parse_email_list(&get_resp.1, mailbox_id)?;

    // The Email/get state, for Email/changes (distinct from queryState).
    query_result.get_state = get_resp.1["state"].as_str().map(|s| State(s.to_string()));

    Ok((messages, query_result))
}

/// Fetch summaries for specific email IDs, `maxObjectsInGet` per request
/// (#98).
pub async fn get_summaries(
    client: &JmapClient,
    ids: &[String],
    mailbox_id: &str,
) -> Result<Vec<MessageSummary>, JmapError> {
    let mut summaries = Vec::with_capacity(ids.len());
    for chunk in ids.chunks(client.limits().max_objects_in_get) {
        let call = client.method(
            "Email/get",
            serde_json::json!({
                "ids": chunk,
                "properties": SUMMARY_PROPERTIES,
            }),
            "g0",
        );
        let resp = client.call(vec![call]).await?;
        let result = resp
            .method_responses
            .first()
            .ok_or_else(|| JmapError::Protocol("Empty response from Email/get".into()))?;
        summaries.extend(parse_email_list(&result.1, mailbox_id)?);
    }
    Ok(summaries)
}

// ---------------------------------------------------------------------------
// Parsing helpers
// ---------------------------------------------------------------------------

pub(super) fn parse_query_result(data: &Value) -> Result<QueryResult, JmapError> {
    let ids = data
        .get("ids")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();

    let state = data
        .get("queryState")
        .or_else(|| data.get("state"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let total = data.get("total").and_then(|v| v.as_u64()).map(|n| n as u32);

    let can_calculate_changes = data
        .get("canCalculateChanges")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    Ok(QueryResult {
        ids,
        state: State(state),
        get_state: None, // populated by query_and_get from Email/get response
        total,
        can_calculate_changes,
    })
}

pub(super) fn parse_email_list(
    data: &Value,
    fallback_mailbox_id: &str,
) -> Result<Vec<MessageSummary>, JmapError> {
    let list = data
        .get("list")
        .and_then(|v| v.as_array())
        .ok_or_else(|| JmapError::Protocol("Missing list in Email/get response".into()))?;

    let mut messages = Vec::with_capacity(list.len());
    for item in list {
        messages.push(parse_email_summary(item, fallback_mailbox_id));
    }
    Ok(messages)
}

fn parse_email_summary(item: &Value, fallback_mailbox_id: &str) -> MessageSummary {
    let email_id = item
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();

    let thread_id = item
        .get("threadId")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    // mailboxIds is { "mb-id": true, ... } — extract ALL keys
    let mailbox_ids: Vec<String> = item
        .get("mailboxIds")
        .and_then(|v| v.as_object())
        .map(|obj| obj.keys().cloned().collect())
        .unwrap_or_default();

    // context_mailbox_id: prefer the fallback (the mailbox the UI is viewing),
    // otherwise pick the first key. If the message moved out of the context
    // mailbox, context_mailbox_id will differ, signaling delta sync to act.
    let context_mailbox_id = if mailbox_ids.contains(&fallback_mailbox_id.to_string()) {
        fallback_mailbox_id.to_string()
    } else {
        mailbox_ids
            .first()
            .cloned()
            .unwrap_or_else(|| fallback_mailbox_id.to_string())
    };

    let keywords = item
        .get("keywords")
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));
    let flags = Flags::from_keywords(&keywords);

    let from = addresses(item, "from").next().unwrap_or_default();
    let to = addresses(item, "to").collect::<Vec<_>>().join(", ");
    let cc = addresses(item, "cc").collect::<Vec<_>>().join(", ");
    let reply_to = addresses(item, "replyTo").collect::<Vec<_>>().join(", ");

    let subject = item
        .get("subject")
        .and_then(|v| v.as_str())
        .unwrap_or("(no subject)")
        .to_string();

    let received_at = item
        .get("receivedAt")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();

    let timestamp = parse_rfc3339_timestamp(&received_at);

    let has_attachment = item
        .get("hasAttachment")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let message_id_arr = item.get("messageId").and_then(|v| v.as_array());
    let message_id = message_id_arr
        .and_then(|arr| arr.first())
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();

    let in_reply_to_arr = item.get("inReplyTo").and_then(|v| v.as_array());
    let in_reply_to = in_reply_to_arr
        .and_then(|arr| arr.first())
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    MessageSummary {
        account_id: String::new(), // filled by caller when caching
        email_id,
        subject,
        from,
        to,
        cc,
        date: received_at,
        timestamp,
        is_read: flags.seen,
        is_starred: flags.flagged,
        has_attachments: has_attachment,
        thread_id,
        mailbox_ids,
        context_mailbox_id,
        message_id,
        in_reply_to,
        reply_to: Some(reply_to).filter(|r| !r.is_empty()),
    }
}

/// The display forms of an address-list property (`from`, `to`, …).
fn addresses<'a>(item: &'a Value, key: &str) -> impl Iterator<Item = String> + use<'a> {
    let list = item.get(key).and_then(|v| v.as_array());
    list.into_iter().flatten().map(format_address)
}

/// Format a JMAP address object { name, email } to its display string,
/// which `address::parse_address_list` reads back.
fn format_address(addr: &Value) -> String {
    let name = addr.get("name").and_then(|v| v.as_str());
    let email = addr.get("email").and_then(|v| v.as_str()).unwrap_or("");
    crate::address::format_address(name, email)
}

/// Parse RFC 3339 timestamp to unix epoch seconds.
/// Falls back to 0 on parse failure.
pub(super) fn parse_rfc3339_timestamp(s: &str) -> i64 {
    // Simple parse: "2026-01-15T10:30:00Z" or with offset
    // We only need seconds precision for sorting.
    parse_rfc3339_simple(s).unwrap_or(0)
}

fn parse_rfc3339_simple(s: &str) -> Option<i64> {
    // RFC 3339 is always ASCII ("2026-01-15T10:30:00Z"). Reject non-ASCII
    // early to avoid panics from byte slicing on multi-byte strings.
    if !s.is_ascii() || s.len() < 19 {
        return None;
    }

    let year: i64 = s[0..4].parse().ok()?;
    let month: i64 = s[5..7].parse().ok()?;
    let day: i64 = s[8..10].parse().ok()?;
    let hour: i64 = s[11..13].parse().ok()?;
    let min: i64 = s[14..16].parse().ok()?;
    let sec: i64 = s[17..19].parse().ok()?;

    // Validate month range before indexing
    if !(1..=12).contains(&month) {
        return None;
    }

    // Approximate days from epoch (good enough for sorting)
    let days = (year - 1970) * 365 + (year - 1969) / 4 - (year - 1901) / 100 + (year - 1601) / 400;
    let month_days: [i64; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let leap = if month > 2 && (year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)) {
        1
    } else {
        0
    };
    let total_days = days + month_days[(month - 1) as usize] + day - 1 + leap;
    let utc_secs = total_days * 86400 + hour * 3600 + min * 60 + sec;

    // Parse timezone offset: Z, +HH:MM, or -HH:MM
    let tz_part = &s[19..];
    let offset_secs = parse_tz_offset(tz_part);

    Some(utc_secs - offset_secs)
}

/// Parse a timezone offset like "+02:00", "-05:30", or "Z" into seconds.
fn parse_tz_offset(s: &str) -> i64 {
    let s = s.trim();
    if s.is_empty() || s == "Z" || s == "z" {
        return 0;
    }
    if !s.is_ascii() || s.len() < 6 {
        return 0;
    }
    let sign: i64 = if s.starts_with('-') { -1 } else { 1 };
    let s = &s[1..]; // skip +/- (safe: verified ASCII above)
    let oh: i64 = s[0..2].parse().unwrap_or(0);
    let om: i64 = s[3..5].parse().unwrap_or(0);
    sign * (oh * 3600 + om * 60)
}

#[cfg(test)]
#[path = "query_tests.rs"]
mod tests;
