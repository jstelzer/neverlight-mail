use super::*;

fn sample_query_response() -> Value {
    serde_json::json!({
        "accountId": "u1234",
        "ids": ["M001", "M002", "M003"],
        "queryState": "qs-abc",
        "total": 42,
        "position": 0,
        "canCalculateChanges": true
    })
}

fn sample_email_get_response() -> Value {
    serde_json::json!({
        "accountId": "u1234",
        "state": "s-xyz",
        "list": [
            {
                "id": "M001",
                "threadId": "T001",
                "mailboxIds": { "mb-inbox": true },
                "keywords": { "$seen": true, "$flagged": true },
                "from": [{ "name": "Alice", "email": "alice@example.com" }],
                "to": [{ "name": "Bob", "email": "bob@example.com" },
                       { "email": "carol@example.com" }],
                "cc": [{ "name": "Dan", "email": "dan@example.com" }],
                "replyTo": [{ "email": "list@example.com" }],
                "subject": "Hello from Alice",
                "receivedAt": "2026-01-15T10:30:00Z",
                "size": 4096,
                "hasAttachment": false,
                "preview": "Hey Bob, just wanted to...",
                "messageId": ["msg001@example.com"],
                "inReplyTo": null
            },
            {
                "id": "M002",
                "threadId": "T002",
                "mailboxIds": { "mb-inbox": true },
                "keywords": {},
                "from": [{ "name": "", "email": "noreply@service.com" }],
                "to": [{ "email": "bob@example.com" }],
                "subject": "Your receipt",
                "receivedAt": "2026-01-14T08:00:00Z",
                "size": 2048,
                "hasAttachment": true,
                "preview": "Thank you for your purchase...",
                "messageId": ["msg002@service.com"],
                "inReplyTo": ["msg001@example.com"]
            }
        ],
        "notFound": []
    })
}

#[test]
fn parses_query_result() {
    let data = sample_query_response();
    let result = parse_query_result(&data).unwrap();

    assert_eq!(result.ids, vec!["M001", "M002", "M003"]);
    assert_eq!(result.state.0, "qs-abc");
    assert_eq!(result.total, Some(42));
    assert!(result.can_calculate_changes);
}

#[test]
fn a_missing_total_is_unknown_not_zero() {
    // James omits `total` even with calculateTotal (RFC 8620 §5.5).
    let mut data = sample_query_response();
    data.as_object_mut().unwrap().remove("total");
    let result = parse_query_result(&data).unwrap();

    assert_eq!(result.total, None);
    assert_eq!(result.ids.len(), 3);
}

#[test]
fn parses_email_summaries() {
    let data = sample_email_get_response();
    let messages = parse_email_list(&data).unwrap();

    assert_eq!(messages.len(), 2);

    let m1 = &messages[0];
    assert_eq!(m1.email_id, "M001");
    assert_eq!(m1.thread_id.as_deref(), Some("T001"));
    assert_eq!(m1.subject, "Hello from Alice");
    assert_eq!(m1.from, "Alice <alice@example.com>");
    assert_eq!(m1.to, "Bob <bob@example.com>, carol@example.com");
    assert_eq!(m1.cc, "Dan <dan@example.com>");
    assert_eq!(m1.reply_to.as_deref(), Some("list@example.com"));
    assert!(m1.is_read);
    assert!(m1.is_starred);
    assert!(!m1.has_attachments);
    assert_eq!(m1.message_id, "msg001@example.com");
    assert!(m1.in_reply_to.is_none());

    let m2 = &messages[1];
    assert_eq!(m2.email_id, "M002");
    assert!(!m2.is_read);
    assert!(!m2.is_starred);
    assert!(m2.has_attachments);
    assert_eq!(m2.from, "noreply@service.com");
    assert_eq!(m2.in_reply_to.as_deref(), Some("msg001@example.com"));
    assert_eq!((m2.cc.as_str(), m2.reply_to.as_deref()), ("", None));
}

#[test]
fn format_address_with_name() {
    let addr = serde_json::json!({"name": "Alice", "email": "alice@example.com"});
    assert_eq!(format_address(&addr), "Alice <alice@example.com>");
}

#[test]
fn format_address_without_name() {
    let addr = serde_json::json!({"name": "", "email": "noreply@example.com"});
    assert_eq!(format_address(&addr), "noreply@example.com");
}

#[test]
fn format_address_quotes_a_name_with_a_comma() {
    let addr = serde_json::json!({"name": "Blizzard Entertainment, Inc", "email": "n@b.com"});
    assert_eq!(
        format_address(&addr),
        "\"Blizzard Entertainment, Inc\" <n@b.com>"
    );
}

#[test]
fn format_address_name_only() {
    let addr = serde_json::json!({"name": "Alice"});
    assert_eq!(format_address(&addr), "Alice <>");
}

#[test]
fn rfc3339_timestamp_parsing() {
    let ts = parse_rfc3339_timestamp("2026-01-15T10:30:00Z");
    assert!(ts > 0);
    assert!(ts > 1_700_000_000); // after 2023
    assert!(ts < 1_900_000_000); // before 2030
}

#[test]
fn rfc3339_with_timezone_offset() {
    let utc = parse_rfc3339_timestamp("2026-01-15T10:30:00Z");
    let plus2 = parse_rfc3339_timestamp("2026-01-15T12:30:00+02:00");
    let minus5 = parse_rfc3339_timestamp("2026-01-15T05:30:00-05:00");
    assert_eq!(utc, plus2);
    assert_eq!(utc, minus5);
}

#[test]
fn rfc3339_invalid_returns_zero() {
    assert_eq!(parse_rfc3339_timestamp(""), 0);
    assert_eq!(parse_rfc3339_timestamp("not-a-date"), 0);
}

#[test]
fn rfc3339_multibyte_utf8_does_not_panic() {
    // 19+ bytes but not ASCII — must not panic on byte slicing
    assert_eq!(parse_rfc3339_timestamp("日本語テスト文字列ですよ"), 0);
    assert_eq!(parse_rfc3339_timestamp("2026-01-15T10:30:00Ü"), 0);
    assert_eq!(parse_rfc3339_timestamp("2026—01—15T10:30:00Z"), 0); // em-dashes
}

#[test]
fn rfc3339_invalid_month_returns_zero() {
    assert_eq!(parse_rfc3339_timestamp("2026-00-15T10:30:00Z"), 0);
    assert_eq!(parse_rfc3339_timestamp("2026-13-15T10:30:00Z"), 0);
    assert_eq!(parse_rfc3339_timestamp("2026-99-15T10:30:00Z"), 0);
}

#[test]
fn tz_offset_multibyte_does_not_panic() {
    assert_eq!(parse_tz_offset("+日本:00"), 0);
    assert_eq!(parse_tz_offset("Ü"), 0);
}

#[test]
fn result_ref_format_for_batching() {
    let r = JmapClient::result_ref("q0", "Email/query", "/ids");
    assert_eq!(r["resultOf"], "q0");
    assert_eq!(r["name"], "Email/query");
    assert_eq!(r["path"], "/ids");
}

#[test]
fn handles_missing_fields_gracefully() {
    let data = serde_json::json!({
        "list": [{
            "id": "M999"
        }]
    });
    let messages = parse_email_list(&data).unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].email_id, "M999");
    assert_eq!(messages[0].subject, "(no subject)");
    assert!(messages[0].mailbox_ids.is_empty());
    assert_eq!(messages[0].shown_in("mb-inbox"), "");
    assert!(!messages[0].is_read);
}

#[test]
fn shown_in_the_viewed_mailbox_when_the_email_is_in_it() {
    // In both inbox and sent: it shows in whichever is viewed.
    let data = serde_json::json!({
        "list": [{
            "id": "M100",
            "mailboxIds": { "mb-sent": true, "mb-inbox": true }
        }]
    });
    let messages = parse_email_list(&data).unwrap();
    assert_eq!(messages[0].shown_in("mb-inbox"), "mb-inbox");
    assert_eq!(messages[0].shown_in("mb-sent"), "mb-sent");
}

#[test]
fn shown_in_its_own_mailbox_when_not_in_the_viewed_one() {
    // Moved to trash, no longer in inbox: it shows where it is.
    let data = serde_json::json!({
        "list": [{
            "id": "M100",
            "mailboxIds": { "mb-trash": true }
        }]
    });
    let messages = parse_email_list(&data).unwrap();
    assert_eq!(messages[0].shown_in("mb-inbox"), "mb-trash");
}
