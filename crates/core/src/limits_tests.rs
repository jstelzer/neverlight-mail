use super::*;

fn session() -> JmapSession {
    JmapSession {
        max_objects_in_get: 0,
        max_objects_in_set: 2,
        max_concurrent_requests: Some(4),
        ..JmapSession::for_test("http://x")
    }
}

#[test]
fn limits_come_from_the_session_and_a_zero_count_is_one() {
    let limits = ServerLimits::from_session(&session());
    assert_eq!(limits.max_objects_in_get, 1);
    assert_eq!(limits.max_objects_in_set, 2);
    assert_eq!(limits.max_calls_in_request, 16);
    assert_eq!(limits.max_concurrent_requests, Some(4));
    assert_eq!(limits.max_concurrent_upload, None);
}

#[test]
fn a_refresh_keeps_the_gates_unless_their_caps_change() {
    let limits = ServerLimits::from_session(&session());
    let gates = Gates::new(&limits);
    assert_eq!(gates.requests.available_permits(), 4);
    let held = gates.requests.clone().try_acquire_owned().expect("permit");

    // Same caps: in-flight calls still count.
    let same = gates.clone().carry(&limits);
    assert!(Arc::ptr_eq(&same.requests, &gates.requests));
    assert_eq!(same.requests.available_permits(), 3);

    let wider = ServerLimits {
        max_concurrent_requests: Some(8),
        ..limits
    };
    let fresh = gates.carry(&wider);
    assert_eq!(fresh.requests.available_permits(), 8);
    drop(held);
}

// -- the client keeping to them (#98) ----------------------------------------

mod requests {
    use serde_json::{Value, json};

    use crate::engine::client::JmapClient;
    use crate::engine::email;
    use crate::engine::error::{JmapError, Recovery, RequestErrorKind};
    use crate::engine::session::JmapSession;
    use crate::engine::store::CacheHandle;
    use crate::test_http::{self, Step};

    /// A response to whichever method `call_id` names, with `args`.
    fn answer(method: &str, args: Value, call_id: &str) -> Vec<Step> {
        vec![test_http::json_response(&json!({
            "methodResponses": [[method, args, call_id]],
            "sessionState": "s1",
        }))]
    }

    fn problem(problem: Value) -> Vec<Step> {
        let body = problem.to_string();
        vec![Step::text(&format!(
            "HTTP/1.1 400 Bad Request\r\nContent-Type: application/problem+json\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        ))]
    }

    async fn bodies(requests: &mut tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>) -> Vec<Value> {
        let mut out = Vec::new();
        while let Ok(body) = requests.try_recv() {
            out.push(serde_json::from_slice(&body).expect("json"));
        }
        out
    }

    fn client(base: &str, session: JmapSession) -> JmapClient {
        test_http::client(base, session)
    }

    #[tokio::test]
    async fn an_email_get_is_split_to_fit_max_objects_in_get() {
        let get = || answer("Email/get", json!({ "list": [] }), "g0");
        let (base, mut requests) = test_http::serve_each(vec![get(), get(), get()]).await;
        let session = JmapSession {
            max_objects_in_get: 2,
            ..JmapSession::for_test(&base)
        };
        let ids: Vec<String> = (1..=5).map(|n| format!("M{n}")).collect();

        email::get_summaries(&client(&base, session), &ids)
            .await
            .expect("get");

        let sent: Vec<usize> = bodies(&mut requests)
            .await
            .iter()
            .map(|r| r["methodCalls"][0][1]["ids"].as_array().expect("ids").len())
            .collect();
        assert_eq!(sent, [2, 2, 1]);
    }

    #[tokio::test]
    async fn an_email_set_is_split_to_fit_max_objects_in_set() {
        let set = || answer("Email/set", json!({}), "d0");
        let (base, mut requests) = test_http::serve_each(vec![set(), set()]).await;
        let session = JmapSession {
            max_objects_in_set: 2,
            ..JmapSession::for_test(&base)
        };
        let ids: Vec<String> = (1..=3).map(|n| format!("M{n}")).collect();

        email::destroy(&client(&base, session), &ids)
            .await
            .expect("destroy");

        let sent: Vec<Value> = bodies(&mut requests)
            .await
            .iter()
            .map(|r| r["methodCalls"][0][1]["destroy"].clone())
            .collect();
        assert_eq!(sent, [json!(["M1", "M2"]), json!(["M3"])]);
    }

    #[tokio::test]
    async fn email_changes_asks_for_at_most_one_email_get_of_changes() {
        let changes = answer(
            "Email/changes",
            json!({ "newState": "e2", "created": [], "updated": [], "destroyed": [],
                    "hasMoreChanges": false }),
            "ec0",
        );
        let (base, mut requests) = test_http::serve_each(vec![changes]).await;
        let session = JmapSession {
            max_objects_in_get: 7,
            ..JmapSession::for_test(&base)
        };
        let cache = CacheHandle::open_in_memory().expect("cache");
        cache
            .set_state("a".into(), "Email".into(), "e1".into())
            .await
            .expect("state");

        crate::engine::sync::sync_email_changes(&client(&base, session), &cache, "a")
            .await
            .expect("sync");

        let sent = bodies(&mut requests).await;
        assert_eq!(sent[0]["methodCalls"][0][1]["maxChanges"], 7);
    }

    /// Over `maxCallsInRequest` or `maxSizeRequest`: refused here, never
    /// sent (the client is offline, so sending would fail otherwise).
    #[tokio::test]
    async fn a_request_over_the_call_or_size_limit_is_refused_before_sending() {
        let few_calls = JmapSession {
            max_calls_in_request: 1,
            ..JmapSession::for_test("not a url")
        };
        let c = client("not a url", few_calls);
        let calls = vec![c.method("Mailbox/get", json!({}), "a"); 2];
        let err = c.call(calls).await.unwrap_err();
        assert!(
            matches!(&err, JmapError::Request { kind: RequestErrorKind::Limit(l), .. }
                if l == "maxCallsInRequest"),
            "{err:?}"
        );
        assert_eq!(
            err.to_string(),
            "The request is over the server's maxCallsInRequest: 2 method calls; \
             the server takes up to 1"
        );

        let small = JmapSession {
            max_size_request: Some(10),
            ..JmapSession::for_test("not a url")
        };
        let c = client("not a url", small);
        let err = c
            .call(vec![c.method("Mailbox/get", json!({}), "a")])
            .await
            .unwrap_err();
        assert!(
            matches!(&err, JmapError::Request { kind: RequestErrorKind::Limit(l), .. }
                if l == "maxSizeRequest"),
            "{err:?}"
        );
        assert_eq!(err.recovery(), Recovery::Permanent);
    }

    #[tokio::test]
    async fn the_servers_request_level_error_is_read_not_just_its_status() {
        let refused = problem(json!({
            "type": "urn:ietf:params:jmap:error:limit",
            "limit": "maxSizeRequest",
            "status": 400,
            "detail": "The request is larger than 10000000 bytes",
        }));
        let (base, _requests) = test_http::serve_each(vec![refused]).await;
        let c = client(&base, JmapSession::for_test(&base));
        let err = c
            .call(vec![c.method("Mailbox/get", json!({}), "a")])
            .await
            .unwrap_err();
        assert_eq!(
            err.to_string(),
            "The request is over the server's maxSizeRequest: \
             The request is larger than 10000000 bytes"
        );
        assert_eq!(err.recovery(), Recovery::Permanent);
    }

    /// `maxConcurrentRequests` is the one request-level refusal worth
    /// retrying: the client waits and sends again.
    #[tokio::test]
    async fn too_many_requests_in_flight_is_retried() {
        let busy = problem(json!({
            "type": "urn:ietf:params:jmap:error:limit",
            "limit": "maxConcurrentRequests",
            "status": 400,
        }));
        let ok = answer("Mailbox/get", json!({ "list": [] }), "a");
        let (base, mut requests) = test_http::serve_each(vec![busy, ok]).await;
        let c = client(&base, JmapSession::for_test(&base));

        c.call(vec![c.method("Mailbox/get", json!({}), "a")])
            .await
            .expect("the retry succeeds");
        assert_eq!(bodies(&mut requests).await.len(), 2);
    }
}
