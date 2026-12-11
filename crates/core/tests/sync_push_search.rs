//! Integration tests: delta sync, EventSource push, server-side search, capabilities.

use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::{email, mailbox, push, sync};
use neverlight_mail_test_support::{connect_client, session_url, test_cache};
use serde_json::json;

/// A live EventSource stream delivers the change another request makes
/// (#110): the push path end to end, not just its URL.
#[tokio::test]
async fn push_delivers_a_change_made_elsewhere() {
    let (_session, client) = connect_client().await;
    let folders = mailbox::fetch_all(&client).await.expect("fetch_all");
    let inbox_id = mailbox::find_by_role(&folders, "inbox").expect("no inbox");
    let state_before = email_state(&client).await;

    let (changes, mut changed) = tokio::sync::mpsc::unbounded_channel();
    let listener = {
        let client = client.clone();
        tokio::spawn(async move {
            let config = push::EventSourceConfig::default();
            push::listen(&client, &config, |change| {
                let _ = changes.send(change);
            })
            .await
        })
    };
    // Let the stream open before the change it should report.
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;

    let resp = client
        .call(vec![client.method(
            "Email/set",
            json!({ "create": { "p": {
                "mailboxIds": { &inbox_id: true },
                "keywords": { "$seen": true },
                "from": [{ "email": "carol@neverlight.test" }],
                "subject": "[neverlight test] push",
                "bodyValues": { "b": { "value": "A change to push" } },
                "textBody": [{ "partId": "b", "type": "text/plain" }],
            }}}),
            "c",
        )])
        .await
        .expect("create");
    let email_id = resp.method_responses[0].1["created"]["p"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("not created: {}", resp.method_responses[0].1))
        .to_owned();

    // The first change whose Email state moved past the one before ours.
    // Cyrus's test image checks for changes every 60 s (jmap_pushpoll)
    // instead of hearing of them; Stalwart and James push at once.
    let pushed = tokio::time::timeout(std::time::Duration::from_secs(90), async {
        while let Some(change) = changed.recv().await {
            if change
                .changed
                .get("Email")
                .is_some_and(|state| *state != state_before)
            {
                return Some(change);
            }
        }
        None
    })
    .await;
    listener.abort();
    let ended = if listener.is_finished() {
        Some(listener.await)
    } else {
        None
    };
    email::destroy(&client, std::slice::from_ref(&email_id))
        .await
        .expect("destroy");
    let change = pushed
        .expect("no Email change pushed within 90 s")
        .unwrap_or_else(|| panic!("the stream ended first: {ended:?}"));
    eprintln!("Pushed: {:?}", change.changed);
}

/// The account's current Email state.
async fn email_state(client: &JmapClient) -> String {
    let resp = client
        .call(vec![client.method("Email/get", json!({ "ids": [] }), "s")])
        .await
        .expect("Email/get");
    resp.method_responses[0].1["state"]
        .as_str()
        .expect("state")
        .to_owned()
}

#[tokio::test]
async fn sync_mailboxes_full_then_delta() {
    let (_session, client) = connect_client().await;
    let cache = test_cache();

    let folders = sync::sync_mailboxes(&client, &cache, &client.account_id)
        .await
        .expect("first sync failed");

    assert!(!folders.is_empty(), "should have mailboxes");
    let has_inbox = folders.iter().any(|f| f.role.as_deref() == Some("inbox"));
    assert!(has_inbox, "should have inbox");

    let state = cache
        .get_state(client.account_id.clone(), "Mailbox".to_string())
        .await
        .expect("get_state")
        .expect("state should exist after first sync");
    assert!(!state.is_empty(), "state token should be non-empty");
    eprintln!("Mailbox state after full sync: {state}");

    let folders2 = sync::sync_mailboxes(&client, &cache, &client.account_id)
        .await
        .expect("delta sync failed");

    assert_eq!(
        folders.len(),
        folders2.len(),
        "delta sync should return same folder count"
    );

    let state2 = cache
        .get_state(client.account_id.clone(), "Mailbox".to_string())
        .await
        .expect("get_state")
        .expect("state should still exist");
    eprintln!("Mailbox state after delta sync: {state2}");
}

#[tokio::test]
async fn session_provides_event_source_url() {
    let (_session, client) = connect_client().await;

    assert!(
        client.event_source_url().is_some(),
        "the server should provide an eventSourceUrl"
    );

    let template = client.event_source_url().unwrap();
    eprintln!("EventSource template: {template}");

    let config = push::EventSourceConfig::default();
    let url = push::build_event_source_url(&template, &config);

    assert!(!url.is_empty(), "URL should be non-empty");
    assert!(!url.contains("{types}"), "template vars should be replaced");
    assert!(
        !url.contains("{closeafter}"),
        "template vars should be replaced"
    );
    assert!(!url.contains("{ping}"), "template vars should be replaced");
    eprintln!("Built EventSource URL: {url}");
}

#[tokio::test]
async fn server_advertises_push_and_submission() {
    let token = std::env::var("NEVERLIGHT_MAIL_JMAP_TOKEN").unwrap();
    let user = std::env::var("NEVERLIGHT_MAIL_USER").unwrap();

    let http = neverlight_mail_oauth::http_client_builder()
        .build()
        .expect("HTTP client");
    let req = http.get(session_url());
    let req = if token.starts_with("fmu1-") {
        req.bearer_auth(&token)
    } else {
        req.basic_auth(&user, Some(&token))
    };

    let resp = req.send().await.expect("session fetch failed");
    assert!(resp.status().is_success(), "HTTP {}", resp.status());

    let session: serde_json::Value = resp.json().await.expect("invalid JSON");

    let capabilities = session
        .get("capabilities")
        .and_then(|v| v.as_object())
        .expect("missing capabilities");

    let has_websocket = capabilities.contains_key("urn:ietf:params:jmap:websocket");
    let has_event_source = session
        .get("eventSourceUrl")
        .and_then(|v| v.as_str())
        .is_some();
    assert!(
        has_websocket || has_event_source,
        "the server should advertise push via websocket ({has_websocket}) or eventSourceUrl ({has_event_source})"
    );

    assert!(
        capabilities.contains_key("urn:ietf:params:jmap:submission"),
        "the server should advertise urn:ietf:params:jmap:submission"
    );

    let (_session_parsed, client) = connect_client().await;
    assert!(
        client.event_source_url().is_some(),
        "JmapClient should have event_source_url"
    );

    eprintln!("Session capabilities ({}):", session_url());
    for key in capabilities.keys() {
        eprintln!("  {key}");
    }
    if has_event_source {
        eprintln!(
            "eventSourceUrl: {}",
            session["eventSourceUrl"].as_str().unwrap()
        );
    }
}

/// Full-text search finds a message by a word in its body. The test makes
/// its own message, so it doesn't depend on any account's mail, and waits
/// for the index: Fastmail's has taken from a second to over 30 to find a
/// new message, so the wait is up to 2 minutes.
#[tokio::test]
async fn search_by_text() {
    let (_session, client) = connect_client().await;
    let folders = mailbox::fetch_all(&client).await.expect("fetch_all");
    let inbox_id = mailbox::find_by_role(&folders, "inbox").expect("no inbox");
    // Letters only: a search index may split a word at digits.
    let word: String = (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos()
        % 10_000_000_000)
        .to_string()
        .bytes()
        .map(|d| char::from(b'a' + d - b'0'))
        .collect();
    let word = format!("nls{word}");
    let resp = client
        .call(vec![client.method(
            "Email/set",
            json!({ "create": { "s": {
                "mailboxIds": { &inbox_id: true },
                "keywords": { "$seen": true },
                "from": [{ "email": "carol@neverlight.test" }],
                "subject": "[neverlight test] search",
                "bodyValues": { "b": { "value": format!("Find me by {word}.") } },
                "textBody": [{ "partId": "b", "type": "text/plain" }],
            }}}),
            "c",
        )])
        .await
        .expect("create");
    let email_id = resp.method_responses[0].1["created"]["s"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("not created: {}", resp.method_responses[0].1))
        .to_owned();

    let filter = email::SearchFilter {
        text: Some(word.clone()),
        ..Default::default()
    };
    let mut found = None;
    for _ in 0..120 {
        let (messages, query_result) = email::search(&client, &filter, 10)
            .await
            .expect("search failed");
        if !messages.is_empty() {
            found = Some((messages, query_result));
            break;
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
    email::destroy(&client, std::slice::from_ref(&email_id))
        .await
        .expect("destroy");

    let (messages, query_result) = found.unwrap_or_else(|| panic!("nothing found for {word}"));
    assert_eq!(query_result.ids, std::slice::from_ref(&email_id));
    assert_eq!(messages[0].email_id, email_id);
    if let Some(total) = query_result.total {
        assert_eq!(total, 1, "only our message has {word}");
    }
}

#[tokio::test]
async fn search_with_mailbox_filter() {
    let (_session, client) = connect_client().await;

    let folders = mailbox::fetch_all(&client).await.expect("fetch_all");
    let inbox_id = mailbox::find_by_role(&folders, "inbox").expect("no inbox");

    let filter = email::SearchFilter {
        in_mailbox: Some(inbox_id.clone()),
        text: Some("test".into()),
        ..Default::default()
    };

    let (messages, query_result) = email::search(&client, &filter, 5)
        .await
        .expect("search failed");

    eprintln!(
        "Search 'test' in inbox: {} total, {} returned",
        query_result
            .total
            .map_or("unknown".to_string(), |n| n.to_string()),
        messages.len()
    );
}

/// A reply to a thread whose earlier email the cache never saw: delta sync
/// brings the rest of the thread, so the row counts both without the
/// conversation being opened (#13).
#[tokio::test]
async fn a_reply_to_an_uncached_thread_counts_the_whole_thread() {
    let (_session, client) = connect_client().await;
    let cache = test_cache();
    let account = client.account_id.clone();
    sync::sync_mailboxes(&client, &cache, &account)
        .await
        .expect("mailboxes");
    let folders = mailbox::fetch_all(&client).await.expect("fetch_all");
    let inbox_id = mailbox::find_by_role(&folders, "inbox").expect("no inbox");
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let subject = format!("[neverlight test] thread {nonce}");
    let first_id = format!("first-{nonce}@neverlight.test");
    let create = |key: &str, extra: serde_json::Value| {
        let mut email = json!({
            "mailboxIds": { &inbox_id: true },
            "keywords": { "$seen": true },
            "from": [{ "email": "carol@neverlight.test" }],
            "subject": &subject,
            "bodyValues": { "b": { "value": "In a thread" } },
            "textBody": [{ "partId": "b", "type": "text/plain" }],
        });
        email
            .as_object_mut()
            .expect("object")
            .extend(extra.as_object().expect("object").clone());
        client.method("Email/set", json!({ "create": { key: email } }), "c")
    };
    let created = |resp: &neverlight_mail_core::client::JmapResponse, key: &str| {
        let made = &resp.method_responses[0].1["created"][key];
        let id = made["id"].as_str();
        let id = id.unwrap_or_else(|| panic!("not created: {}", resp.method_responses[0].1));
        (id.to_owned(), made["threadId"].as_str().map(String::from))
    };

    // The first email, before the cache's state: it never syncs.
    let resp = client
        .call(vec![create("f", json!({ "messageId": [&first_id] }))])
        .await
        .expect("first");
    let (first, _) = created(&resp, "f");
    cache
        .set_state(account.clone(), "Email".into(), email_state(&client).await)
        .await
        .expect("state");

    // The reply arrives after it.
    let reply = json!({
        "header:In-Reply-To:asMessageIds": [&first_id],
        "header:References:asMessageIds": [&first_id],
    });
    let resp = client.call(vec![create("r", reply)]).await.expect("reply");
    let (second, _) = created(&resp, "r");
    let ids = [first.clone(), second.clone()];
    let got = client
        .call(vec![client.method(
            "Email/get",
            json!({ "ids": &ids, "properties": ["threadId"] }),
            "g",
        )])
        .await
        .expect("threads");
    let threads: Vec<String> = got.method_responses[0].1["list"]
        .as_array()
        .expect("list")
        .iter()
        .filter_map(|e| e["threadId"].as_str().map(String::from))
        .collect();

    let synced = sync::sync_email_changes(&client, &cache, &account).await;
    let row = match threads.as_slice() {
        [a, b] if a == b => cache
            .load_thread_row(account.clone(), inbox_id.clone(), a.clone())
            .await
            .expect("row"),
        _ => None,
    };
    // One at a time: on James's memory build, one Email/set destroying a
    // whole thread of more than one email leaves every later Email/query
    // empty (docs/interop.md).
    for id in [&second, &first] {
        email::destroy(&client, std::slice::from_ref(id))
            .await
            .expect("destroy");
    }

    assert_eq!(threads.len(), 2, "{}", got.method_responses[0].1);
    assert_eq!(threads[0], threads[1], "the server didn't thread the reply");
    synced.expect("sync");
    let row = row.expect("the thread has a row in the inbox");
    assert_eq!(row.message_count, 2, "{row:?}");
}
