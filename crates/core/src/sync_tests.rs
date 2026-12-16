use super::*;

#[test]
fn parses_changes_response() {
    let data = serde_json::json!({
        "accountId": "u1234",
        "oldState": "s1",
        "newState": "s2",
        "created": ["M100", "M101"],
        "updated": ["M050"],
        "destroyed": ["M001"],
        "hasMoreChanges": false
    });

    let result = parse_changes_response(&data).unwrap();
    assert_eq!(result.new_state.0, "s2");
    assert_eq!(result.created, vec!["M100", "M101"]);
    assert_eq!(result.updated, vec!["M050"]);
    assert_eq!(result.destroyed, vec!["M001"]);
    assert!(!result.has_more_changes);
}

#[test]
fn parses_empty_changes() {
    let data = serde_json::json!({
        "oldState": "s1",
        "newState": "s1",
        "created": [],
        "updated": [],
        "destroyed": [],
        "hasMoreChanges": false
    });

    let result = parse_changes_response(&data).unwrap();
    assert!(result.created.is_empty());
    assert!(result.updated.is_empty());
    assert!(result.destroyed.is_empty());
}

#[test]
fn parses_changes_with_more() {
    let data = serde_json::json!({
        "newState": "s3",
        "created": ["M200"],
        "updated": [],
        "destroyed": [],
        "hasMoreChanges": true
    });

    let result = parse_changes_response(&data).unwrap();
    assert!(result.has_more_changes);
    assert_eq!(result.created.len(), 1);
}

/// The first folder sync asks for myRights and caches them (#103): it
/// had a property list of its own that left them out, so every folder
/// allowed everything until a delta sync.
#[tokio::test]
async fn a_full_mailbox_sync_asks_for_and_keeps_the_rights() {
    use crate::engine::rights::Right;
    use crate::engine::session::JmapSession;
    use crate::test_http;

    let response = serde_json::json!({
        "methodResponses": [["Mailbox/get", {
            "state": "m1",
            "list": [{
                "id": "team", "name": "Team",
                "myRights": { "maySetSeen": false, "mayAddItems": false },
            }],
        }, "m0"]],
        "sessionState": "s1",
    });
    let (base, mut requests) =
        test_http::serve_once_recording(vec![test_http::json_response(&response)]).await;
    let client = test_http::client(&base, JmapSession::for_test(&base));
    let cache = CacheHandle::open_in_memory().expect("cache");

    let folders = sync_mailboxes(&client, &cache, "a").await.expect("sync");

    let request: Value =
        serde_json::from_slice(&requests.recv().await.expect("request")).expect("json");
    let properties = &request["methodCalls"][0][1]["properties"];
    assert!(
        properties
            .as_array()
            .is_some_and(|p| p.contains(&"myRights".into())),
        "{properties}"
    );
    assert!(!folders[0].rights.may(Right::SetSeen));
    let cached = cache.load_folders("a".into()).await.expect("load");
    assert!(!cached[0].rights.may(Right::AddItems));
}

#[test]
fn handles_missing_fields() {
    let data = serde_json::json!({ "newState": "s1" });
    let result = parse_changes_response(&data).unwrap();
    assert!(result.created.is_empty());
    assert!(result.updated.is_empty());
    assert!(result.destroyed.is_empty());
}

// -- a reply to an uncached thread (#13) ------------------------------------

mod new_threads {
    use serde_json::{Value, json};

    use crate::engine::session::JmapSession;
    use crate::engine::store::CacheHandle;
    use crate::test_http::{self, Step};

    fn answer(method: &str, args: Value, call_id: &str) -> Vec<Step> {
        vec![test_http::json_response(&json!({
            "methodResponses": [[method, args, call_id]],
            "sessionState": "s1",
        }))]
    }

    fn changes(new_state: &str, created: &[&str]) -> Vec<Step> {
        answer(
            "Email/changes",
            json!({ "newState": new_state, "created": created, "updated": [],
                    "destroyed": [], "hasMoreChanges": false }),
            "ec0",
        )
    }

    fn emails(ids: &[&str]) -> Vec<Step> {
        let list: Vec<Value> = ids
            .iter()
            .enumerate()
            .map(|(n, id)| {
                json!({
                    "id": id, "threadId": "T", "mailboxIds": { "inbox": true },
                    "keywords": { "$seen": true },
                    "from": [{ "email": "carol@example.com" }],
                    "subject": "Re: an old thread",
                    "receivedAt": format!("2026-01-1{n}T10:00:00Z"),
                    "size": 100, "hasAttachment": false, "preview": "",
                })
            })
            .collect();
        answer("Email/get", json!({ "list": list }), "g0")
    }

    fn thread(ids: &[&str]) -> Vec<Step> {
        answer(
            "Thread/get",
            json!({ "list": [{ "id": "T", "emailIds": ids }] }),
            "t0",
        )
    }

    #[tokio::test]
    async fn a_reply_brings_the_rest_of_an_uncached_thread() {
        let (base, mut requests) = test_http::serve_each(vec![
            // A reply (M2) to a thread whose first email (M1) isn't cached.
            changes("e2", &["M2"]),
            emails(&["M2"]),
            thread(&["M1", "M2"]),
            emails(&["M1"]),
            // Another reply: the thread is now cached, so nothing more.
            changes("e3", &["M3"]),
            emails(&["M3"]),
            thread(&["M1", "M2", "M3"]),
        ])
        .await;
        let client = test_http::client(&base, JmapSession::for_test(&base));
        let cache = CacheHandle::open_in_memory().expect("cache");
        let inbox = crate::engine::models::Folder {
            name: "Inbox".into(),
            path: "Inbox".into(),
            unread_count: 0,
            total_count: 0,
            mailbox_id: "inbox".into(),
            role: Some("inbox".into()),
            sort_order: 0,
            parent_id: None,
            rights: crate::engine::rights::MailboxRights::ALL,
        };
        cache
            .save_folders("a".into(), vec![inbox])
            .await
            .expect("folders");
        cache
            .set_state("a".into(), "Email".into(), "e1".into())
            .await
            .expect("state");
        let count = || async {
            cache
                .load_thread_row("a".into(), "inbox".into(), "T".into())
                .await
                .expect("row")
                .expect("a row")
                .message_count
        };

        super::super::sync_email_changes(&client, &cache, "a")
            .await
            .expect("first sync");
        assert_eq!(count().await, 2, "the reply and the email it answers");

        super::super::sync_email_changes(&client, &cache, "a")
            .await
            .expect("second sync");
        assert_eq!(count().await, 3);

        let mut sent = Vec::new();
        while let Ok(body) = requests.try_recv() {
            let request: Value = serde_json::from_slice(&body).expect("json");
            let call = &request["methodCalls"][0];
            sent.push(format!(
                "{} {}",
                call[0].as_str().unwrap_or(""),
                call[1]["ids"]
            ));
        }
        assert_eq!(
            sent,
            [
                "Email/changes null",
                r#"Email/get ["M2"]"#,
                r#"Thread/get ["T"]"#,
                r#"Email/get ["M1"]"#,
                "Email/changes null",
                r#"Email/get ["M3"]"#,
                r#"Thread/get ["T"]"#,
            ]
        );
    }
}

/// A parent renamed (#271): Mailbox/changes reports only the parent, but
/// every subfolder's path changes with it. The delta keeps the whole
/// listing it fetched to build paths, so the child's path follows.
#[tokio::test]
async fn a_renamed_parent_takes_its_subfolders_paths_with_it() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use crate::fake_jmap::FakeJmap;

    let fake = FakeJmap::start().await;
    let listed = Arc::new(AtomicUsize::new(0));
    fake.on("Mailbox/get", move |_| {
        let (state, parent) = match listed.fetch_add(1, Ordering::SeqCst) {
            0 => ("m1", "Old"),
            _ => ("m2", "New"),
        };
        serde_json::json!({ "state": state, "list": [
            { "id": "p", "name": parent, "role": null, "parentId": null, "sortOrder": 0,
              "totalEmails": 0, "unreadEmails": 0, "myRights": {} },
            { "id": "c", "name": "Child", "role": null, "parentId": "p", "sortOrder": 0,
              "totalEmails": 0, "unreadEmails": 0, "myRights": {} },
        ] })
    });
    fake.on("Mailbox/changes", |_| {
        serde_json::json!({ "oldState": "m1", "newState": "m2", "created": [],
            "updated": ["p"], "destroyed": [], "hasMoreChanges": false })
    });
    let cache = CacheHandle::open_in_memory().expect("cache");
    sync_mailboxes(&fake.client(), &cache, "a")
        .await
        .expect("full");

    sync_mailboxes(&fake.client(), &cache, "a")
        .await
        .expect("delta");

    let cached = cache.load_folders("a".into()).await.expect("load");
    let mut paths: Vec<&str> = cached.iter().map(|f| f.path.as_str()).collect();
    paths.sort();
    assert_eq!(paths, ["New", "New/Child"]);
}
