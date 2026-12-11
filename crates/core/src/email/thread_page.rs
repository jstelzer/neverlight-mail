//! Thread-list page fetch: one round trip returns every email of every thread
//! on the page (RFC 8621 §4.10 example pattern).
//!
//! Paging is by `receivedAt`, not by position or anchor:
//! - Positions shift when mail is archived or deleted between pages, so
//!   position paging skips messages.
//! - With `collapseThreads`, an anchor must be the thread's current
//!   representative email. A new reply to the oldest thread changes the
//!   representative and the anchor stops existing.
//!
//! `OlderThan(ts)` filters `before: ts + 1s`, so the threads at the boundary
//! second come back again (an idempotent upsert) instead of being skipped when a
//! page ends partway through a run of identical timestamps.

use serde_json::Value;

use super::query::{SUMMARY_PROPERTIES, parse_email_list, parse_rfc3339_timestamp};
use crate::client::{JmapClient, JmapError, JmapResponse};
use crate::models::{
    CoverageEnd, CoverageMark, FetchedThreadPage, MessageSummary, ThreadPageRequest,
};
use crate::types::State;

/// Fetch one page of threads in `mailbox_id`, newest first.
pub async fn fetch_thread_page(
    client: &JmapClient,
    mailbox_id: &str,
    request: ThreadPageRequest,
    limit: u32,
) -> Result<FetchedThreadPage, JmapError> {
    let mut filter = serde_json::json!({ "inMailbox": mailbox_id });
    if let ThreadPageRequest::OlderThan(ts) = request {
        filter["before"] = Value::String(format_utc_date(ts + 1));
    }

    let calls = vec![
        client.method(
            "Email/query",
            serde_json::json!({
                "filter": filter,
                "sort": [{ "property": "receivedAt", "isAscending": false }],
                "collapseThreads": true,
                "position": 0,
                "limit": limit,
            }),
            "q0",
        ),
        client.method(
            "Email/get",
            serde_json::json!({
                "#ids": JmapClient::result_ref("q0", "Email/query", "/ids"),
                "properties": ["threadId", "receivedAt"],
            }),
            "r0",
        ),
        client.method(
            "Thread/get",
            serde_json::json!({
                "#ids": JmapClient::result_ref("r0", "Email/get", "/list/*/threadId"),
            }),
            "t0",
        ),
        client.method(
            "Email/get",
            serde_json::json!({
                "#ids": JmapClient::result_ref("t0", "Thread/get", "/list/*/emailIds"),
                "properties": SUMMARY_PROPERTIES,
            }),
            "g0",
        ),
    ];

    let resp = client.call(calls).await?;
    parse_thread_page(&resp, mailbox_id, limit)
}

fn response<'a>(
    resp: &'a JmapResponse,
    call_id: &str,
    method: &str,
) -> Result<&'a Value, JmapError> {
    resp.method_responses
        .iter()
        .find(|mc| mc.2 == call_id)
        .map(|mc| &mc.1)
        .ok_or_else(|| JmapError::Protocol(format!("Missing {method} response")))
}

fn parse_thread_page(
    resp: &JmapResponse,
    mailbox_id: &str,
    limit: u32,
) -> Result<FetchedThreadPage, JmapError> {
    let query = response(resp, "q0", "Email/query")?;
    let representatives = response(resp, "r0", "Email/get (representatives)")?;
    let emails = response(resp, "g0", "Email/get (thread emails)")?;

    let thread_count = query
        .get("ids")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);

    let oldest = representatives
        .get("list")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let email_id = item.get("id")?.as_str()?.to_string();
            let received_at = parse_rfc3339_timestamp(item.get("receivedAt")?.as_str()?);
            Some(CoverageMark {
                email_id,
                received_at,
            })
        })
        .min_by_key(|mark| mark.received_at);

    let end = if thread_count < limit as usize {
        CoverageEnd::Reached
    } else {
        CoverageEnd::MoreOnServer
    };

    let messages = parse_email_list(emails, mailbox_id)?;
    let email_state = emails
        .get("state")
        .and_then(Value::as_str)
        .map(|s| State(s.to_string()));

    Ok(FetchedThreadPage {
        messages,
        thread_count,
        oldest,
        end,
        email_state,
    })
}

/// The email ids of each of `thread_ids` (`Thread/get`), all together,
/// `maxObjectsInGet` threads per request. An unknown thread adds none.
pub async fn thread_email_ids(
    client: &JmapClient,
    thread_ids: &[String],
) -> Result<Vec<String>, JmapError> {
    let mut email_ids = Vec::new();
    for chunk in thread_ids.chunks(client.limits().max_objects_in_get) {
        let call = client.method("Thread/get", serde_json::json!({ "ids": chunk }), "t0");
        let resp = client.call(vec![call]).await?;
        let list = response(&resp, "t0", "Thread/get")?
            .get("list")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for thread in &list {
            let ids = thread.get("emailIds").and_then(Value::as_array);
            email_ids.extend(
                ids.into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(String::from),
            );
        }
    }
    Ok(email_ids)
}

/// Fetch every email of one thread, in any mailbox (`Thread/get` ->
/// `Email/get`, one request). An unknown thread yields no emails.
///
/// `viewed_mailbox_id` is the context for emails that are in it; others keep
/// one of their own mailboxes. `account_id` is empty; the caller stamps it.
pub async fn fetch_thread_emails(
    client: &JmapClient,
    thread_id: &str,
    viewed_mailbox_id: &str,
) -> Result<Vec<MessageSummary>, JmapError> {
    let calls = vec![
        client.method(
            "Thread/get",
            serde_json::json!({ "ids": [thread_id] }),
            "t0",
        ),
        client.method(
            "Email/get",
            serde_json::json!({
                "#ids": JmapClient::result_ref("t0", "Thread/get", "/list/*/emailIds"),
                "properties": SUMMARY_PROPERTIES,
            }),
            "g0",
        ),
    ];
    let resp = client.call(calls).await?;
    parse_email_list(
        response(&resp, "g0", "Email/get (thread emails)")?,
        viewed_mailbox_id,
    )
}

/// Format unix seconds as an RFC 3339 UTC date (`2026-01-15T10:30:00Z`).
fn format_utc_date(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Days since 1970-01-01 to (year, month, day), proleptic Gregorian.
/// Howard Hinnant's `civil_from_days`.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::MethodCall;

    fn email(id: &str, thread: &str, mailbox: &str, received: &str) -> Value {
        serde_json::json!({
            "id": id,
            "threadId": thread,
            "mailboxIds": { mailbox: true },
            "keywords": {},
            "from": [{ "name": "", "email": format!("{id}@example.com") }],
            "subject": format!("subject {thread}"),
            "receivedAt": received,
        })
    }

    fn page_response(query_ids: &[&str], reps: Vec<Value>, emails: Vec<Value>) -> JmapResponse {
        JmapResponse {
            method_responses: vec![
                MethodCall(
                    "Email/query".into(),
                    serde_json::json!({ "ids": query_ids, "queryState": "q1" }),
                    "q0".into(),
                ),
                MethodCall(
                    "Email/get".into(),
                    serde_json::json!({ "list": reps, "state": "s1" }),
                    "r0".into(),
                ),
                MethodCall(
                    "Thread/get".into(),
                    serde_json::json!({ "list": [] }),
                    "t0".into(),
                ),
                MethodCall(
                    "Email/get".into(),
                    serde_json::json!({ "list": emails, "state": "s1" }),
                    "g0".into(),
                ),
            ],
            session_state: None,
        }
    }

    #[test]
    fn full_page_reports_more_and_oldest_representative() {
        let resp = page_response(
            &["e3", "e1"],
            vec![
                serde_json::json!({ "id": "e3", "threadId": "t2", "receivedAt": "2026-01-03T00:00:00Z" }),
                serde_json::json!({ "id": "e1", "threadId": "t1", "receivedAt": "2026-01-01T00:00:00Z" }),
            ],
            vec![
                email("e1", "t1", "inbox", "2026-01-01T00:00:00Z"),
                email("e2", "t1", "sent", "2026-01-02T00:00:00Z"),
                email("e3", "t2", "inbox", "2026-01-03T00:00:00Z"),
            ],
        );

        let page = parse_thread_page(&resp, "inbox", 2).expect("parse");
        assert_eq!(page.thread_count, 2);
        assert_eq!(page.end, CoverageEnd::MoreOnServer);
        let oldest = page.oldest.expect("oldest");
        assert_eq!(oldest.email_id, "e1");
        assert_eq!(
            oldest.received_at,
            parse_rfc3339_timestamp("2026-01-01T00:00:00Z")
        );
        assert_eq!(page.messages.len(), 3);
        assert_eq!(page.email_state, Some(State("s1".into())));

        // The Sent reply keeps its own mailbox as context.
        let sent = page
            .messages
            .iter()
            .find(|m| m.email_id == "e2")
            .expect("e2");
        assert_eq!(sent.context_mailbox_id, "sent");
    }

    #[test]
    fn short_page_reports_end() {
        let resp = page_response(
            &["e1"],
            vec![
                serde_json::json!({ "id": "e1", "threadId": "t1", "receivedAt": "2026-01-01T00:00:00Z" }),
            ],
            vec![email("e1", "t1", "inbox", "2026-01-01T00:00:00Z")],
        );
        let page = parse_thread_page(&resp, "inbox", 50).expect("parse");
        assert_eq!(page.end, CoverageEnd::Reached);
    }

    #[test]
    fn empty_mailbox_has_no_oldest_and_reaches_end() {
        let resp = page_response(&[], vec![], vec![]);
        let page = parse_thread_page(&resp, "inbox", 50).expect("parse");
        assert_eq!(page.thread_count, 0);
        assert!(page.oldest.is_none());
        assert_eq!(page.end, CoverageEnd::Reached);
        assert!(page.messages.is_empty());
    }

    #[test]
    fn missing_response_is_an_error() {
        let resp = JmapResponse {
            method_responses: vec![],
            session_state: None,
        };
        assert!(parse_thread_page(&resp, "inbox", 50).is_err());
    }

    #[test]
    fn utc_date_formats_known_values() {
        assert_eq!(format_utc_date(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_utc_date(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(format_utc_date(1_768_473_000), "2026-01-15T10:30:00Z");
    }

    #[test]
    fn utc_date_round_trips_through_parser() {
        for secs in [
            0,
            86_399,
            951_782_400,
            1_709_164_800, // 2024-02-29
            1_768_473_000,
            4_102_444_799, // 2099-12-31T23:59:59Z
        ] {
            assert_eq!(parse_rfc3339_timestamp(&format_utc_date(secs)), secs);
        }
    }
}
