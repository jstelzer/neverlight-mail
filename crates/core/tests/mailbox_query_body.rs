//! Integration tests: session discovery, mailbox listing, email query, body fetch.

use neverlight_mail_core::{email, mailbox};
use neverlight_mail_test_support::{connect_client, skip_if_no_env};

#[tokio::test]
async fn session_connects_and_discovers_capabilities() {
    skip_if_no_env!();
    let (session, _client) = connect_client().await;

    assert!(
        !session.account_id.is_empty(),
        "account_id should be non-empty"
    );
    assert!(!session.api_url.is_empty(), "api_url should be non-empty");
    assert!(
        session.max_objects_in_get > 0,
        "max_objects_in_get should be > 0"
    );
    eprintln!(
        "Connected: account_id={}, max_get={}, max_set={}, max_calls={}",
        session.account_id,
        session.max_objects_in_get,
        session.max_objects_in_set,
        session.max_calls_in_request
    );
}

/// The request limits (#98), printed: the three servers differ. The client
/// keeps to whatever they are, so only their shape is asserted.
#[tokio::test]
async fn session_reports_its_request_limits() {
    skip_if_no_env!();
    let (session, client) = connect_client().await;
    let limits = client.limits();
    eprintln!(
        "Request limits: maxObjectsInGet={} maxObjectsInSet={} maxCallsInRequest={} \
         maxSizeRequest={:?} maxConcurrentRequests={:?} maxConcurrentUpload={:?}",
        session.max_objects_in_get,
        session.max_objects_in_set,
        session.max_calls_in_request,
        session.max_size_request,
        session.max_concurrent_requests,
        session.max_concurrent_upload
    );
    assert!(limits.max_objects_in_get >= 1 && limits.max_objects_in_set >= 1);
    assert!(limits.max_calls_in_request >= 1);
}

/// The attachment limits (#99). `maxSizeUpload` is required (RFC 8620 §2);
/// `maxSizeAttachmentsPerEmail` (RFC 8621 §1.3.1) is printed, as each test
/// server's value is worth knowing.
#[tokio::test]
async fn session_reports_its_attachment_limits() {
    skip_if_no_env!();
    let (session, client) = connect_client().await;

    eprintln!(
        "Attachment limits: maxSizeUpload={:?}, maxSizeAttachmentsPerEmail={:?}",
        session.max_size_upload, session.max_size_attachments_per_email
    );
    assert!(
        session.max_size_upload.is_some_and(|n| n > 0),
        "the server should advertise maxSizeUpload"
    );
    assert_eq!(client.attachment_limits().per_file, session.max_size_upload);
}

/// Every response's `sessionState` should match the Session object's `state`
/// while nothing changes (RFC 8620 §3.4). The client copes if a server's
/// don't (one session fetch per change), but this records which servers agree.
#[tokio::test]
async fn responses_report_the_session_state() {
    skip_if_no_env!();
    let (session, client) = connect_client().await;

    let response = client
        .call(vec![client.method(
            "Mailbox/get",
            serde_json::json!({"ids": []}),
            "0",
        )])
        .await
        .expect("Mailbox/get");
    assert_eq!(
        response.session_state.as_deref(),
        Some(session.state.as_str())
    );
}

#[tokio::test]
async fn fetches_mailboxes_with_inbox() {
    skip_if_no_env!();
    let (_session, client) = connect_client().await;

    let folders = mailbox::fetch_all(&client).await.expect("fetch_all failed");

    assert!(!folders.is_empty(), "should have at least one mailbox");

    let inbox = mailbox::find_by_role(&folders, "inbox");
    assert!(inbox.is_some(), "should have an inbox");

    assert_eq!(
        folders[0].role.as_deref(),
        Some("inbox"),
        "inbox should be first after sorting"
    );
    // The user's own inbox allows everything the apps do there (#103): the
    // server's myRights parse, and none of it is refused.
    use neverlight_mail_core::rights::Right;
    for right in [
        Right::ReadItems,
        Right::AddItems,
        Right::RemoveItems,
        Right::SetSeen,
        Right::SetKeywords,
    ] {
        assert!(folders[0].rights.may(right), "the inbox refuses {right:?}");
    }

    eprintln!("Mailboxes ({}):", folders.len());
    for f in &folders {
        eprintln!(
            "  {} [{}] role={:?} unread={} total={}",
            f.path, f.mailbox_id, f.role, f.unread_count, f.total_count
        );
    }
}

#[tokio::test]
async fn queries_inbox_messages() {
    skip_if_no_env!();
    let (_session, client) = connect_client().await;

    let folders = mailbox::fetch_all(&client).await.expect("fetch_all");
    let inbox_id = mailbox::find_by_role(&folders, "inbox").expect("no inbox found");

    let (messages, query_result) = email::query_and_get(&client, &inbox_id, 10, 0)
        .await
        .expect("query_and_get failed");

    assert!(
        !query_result.ids.is_empty(),
        "inbox query should return ids"
    );
    assert!(!messages.is_empty(), "should return at least one message");
    if let Some(total) = query_result.total {
        assert!(
            total as usize >= messages.len(),
            "total {total} should cover the {} messages returned",
            messages.len()
        );
    }

    let first = &messages[0];
    assert!(!first.email_id.is_empty(), "email_id should be non-empty");

    eprintln!(
        "Inbox: {} total, {} returned",
        query_result
            .total
            .map_or("unknown".to_string(), |n| n.to_string()),
        messages.len()
    );
    for m in &messages {
        let read = if m.is_read { " " } else { "●" };
        let star = if m.is_starred { "★" } else { " " };
        eprintln!("  {read}{star} {} — {} ({})", m.from, m.subject, m.date);
    }
}

#[tokio::test]
async fn fetches_message_body() {
    skip_if_no_env!();
    let (_session, client) = connect_client().await;

    let folders = mailbox::fetch_all(&client).await.expect("fetch_all");
    let inbox_id = mailbox::find_by_role(&folders, "inbox").expect("no inbox found");

    let (messages, _) = email::query_and_get(&client, &inbox_id, 1, 0)
        .await
        .expect("query_and_get");

    let Some(msg) = messages.first() else {
        eprintln!("SKIP: inbox is empty");
        return;
    };

    let (markdown, plain, attachments) = email::get_body(&client, &msg.email_id)
        .await
        .expect("get_body failed");

    assert!(
        !markdown.is_empty() || !plain.is_empty(),
        "body should have some content"
    );

    eprintln!("Body for '{}' ({}):", msg.subject, msg.email_id);
    eprintln!("  Markdown: {} chars", markdown.len());
    eprintln!("  Plain: {} chars", plain.len());
    eprintln!("  Attachments: {}", attachments.len());
}
