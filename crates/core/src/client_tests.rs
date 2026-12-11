use super::*;

#[test]
fn jmap_request_serializes_correctly() {
    let req = JmapRequest {
        using: vec![CAP_CORE.to_string(), CAP_MAIL.to_string()],
        method_calls: vec![MethodCall(
            "Mailbox/get".to_string(),
            serde_json::json!({"accountId": "u1234"}),
            "0".to_string(),
        )],
    };
    let json = serde_json::to_value(&req).unwrap();
    assert_eq!(json["using"][0], "urn:ietf:params:jmap:core");
    assert_eq!(json["methodCalls"][0][0], "Mailbox/get");
    assert_eq!(json["methodCalls"][0][2], "0");
}

#[test]
fn jmap_response_deserializes() {
    let json = r#"{
        "methodResponses": [
            ["Mailbox/get", {"accountId": "u1234", "list": []}, "0"]
        ],
        "sessionState": "abc123"
    }"#;
    let resp: JmapResponse = serde_json::from_str(json).unwrap();
    assert_eq!(resp.method_responses.len(), 1);
    assert_eq!(resp.method_responses[0].0, "Mailbox/get");
    assert_eq!(resp.session_state.as_deref(), Some("abc123"));
}

#[test]
fn result_ref_format() {
    let r = JmapClient::result_ref("0", "Email/query", "/ids");
    assert_eq!(r["resultOf"], "0");
    assert_eq!(r["name"], "Email/query");
    assert_eq!(r["path"], "/ids");
}

#[test]
fn using_capabilities_omits_submission_when_unsupported() {
    let using = using_capabilities(false);
    assert_eq!(using, vec![CAP_CORE.to_string(), CAP_MAIL.to_string()]);
}

#[test]
fn using_capabilities_includes_submission_when_supported() {
    let using = using_capabilities(true);
    assert_eq!(
        using,
        vec![
            CAP_CORE.to_string(),
            CAP_MAIL.to_string(),
            CAP_SUBMISSION.to_string()
        ]
    );
}

mod session_state {
    use super::super::JmapClient;
    use crate::session::JmapSession;
    use serde_json::{Value, json};
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;

    /// What the fake server answers, changeable while a test runs.
    struct Script {
        /// `sessionState` in every API response.
        response_state: String,
        /// The Session object, or `None` to answer the session GET with 500.
        session: Option<Value>,
        /// Every request, as "METHOD /path".
        requests: Vec<String>,
    }

    /// A JMAP server on 127.0.0.1 that speaks just enough HTTP/1.1.
    struct Server {
        base: String,
        script: Arc<Mutex<Script>>,
    }

    impl Server {
        async fn start(response_state: &str, session: Option<Value>) -> Server {
            let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
            let base = format!("http://{}", listener.local_addr().expect("addr"));
            let script = Arc::new(Mutex::new(Script {
                response_state: response_state.into(),
                session,
                requests: Vec::new(),
            }));
            let served = script.clone();
            tokio::spawn(async move {
                loop {
                    let Ok((stream, _)) = listener.accept().await else {
                        return;
                    };
                    let script = served.clone();
                    tokio::spawn(async move {
                        let mut stream = BufReader::new(stream);
                        let mut request_line = String::new();
                        stream.read_line(&mut request_line).await.expect("read");
                        let mut length = 0;
                        loop {
                            let mut header = String::new();
                            stream.read_line(&mut header).await.expect("read");
                            if header.trim().is_empty() {
                                break;
                            }
                            let lower = header.to_ascii_lowercase();
                            if let Some(v) = lower.strip_prefix("content-length:") {
                                length = v.trim().parse().expect("length");
                            }
                        }
                        let mut body = vec![0; length];
                        stream.read_exact(&mut body).await.expect("body");

                        let mut parts = request_line.split_whitespace();
                        let method = parts.next().unwrap_or_default().to_owned();
                        let path = parts.next().unwrap_or_default().to_owned();
                        let (status, reply) = {
                            let mut script = script.lock().expect("script");
                            script.requests.push(format!("{method} {path}"));
                            match (method.as_str(), &script.session) {
                                ("GET", Some(session)) => (200, session.to_string()),
                                ("GET", None) => (500, "{}".to_owned()),
                                _ => (
                                    200,
                                    json!({
                                        "methodResponses": [["Core/echo", {}, "0"]],
                                        "sessionState": script.response_state,
                                    })
                                    .to_string(),
                                ),
                            }
                        };
                        let response = format!(
                            "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\n\
                             Content-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                            reply.len()
                        );
                        let _ = stream.get_mut().write_all(response.as_bytes()).await;
                    });
                }
            });
            Server { base, script }
        }

        /// A Session object whose URLs end in `suffix`.
        fn session(&self, state: &str, suffix: &str) -> Value {
            json!({
                "capabilities": {
                    "urn:ietf:params:jmap:core": {},
                    "urn:ietf:params:jmap:mail": {},
                },
                "accounts": {
                    "acct": {
                        "isPersonal": true,
                        "accountCapabilities": {"urn:ietf:params:jmap:mail": {}},
                    },
                },
                "username": "alice",
                "apiUrl": format!("{}/api{suffix}", self.base),
                "uploadUrl": format!("{}/upload{suffix}", self.base),
                "downloadUrl": format!("{}/download{suffix}", self.base),
                "eventSourceUrl": format!("{}/events{suffix}", self.base),
                "state": state,
            })
        }

        /// A client for this server's session `s1`, URLs ending in `1`.
        fn client(&self) -> JmapClient {
            let session = JmapSession::parse(&self.session("s1", "1")).expect("session");
            JmapClient::new(
                format!("{}/session", self.base),
                &session,
                "Bearer t".into(),
            )
            .expect("client")
        }

        fn requests(&self) -> Vec<String> {
            self.script.lock().expect("script").requests.clone()
        }

        fn session_fetches(&self) -> usize {
            self.requests()
                .iter()
                .filter(|r| *r == "GET /session")
                .count()
        }

        fn set(&self, change: impl FnOnce(&mut Script)) {
            change(&mut self.script.lock().expect("script"));
        }
    }

    async fn echo(client: &JmapClient) {
        client
            .call(vec![client.method("Core/echo", json!({}), "0")])
            .await
            .expect("call");
    }

    #[tokio::test]
    async fn an_unchanged_session_state_doesnt_fetch_the_session() {
        let server = Server::start("s1", None).await;
        let client = server.client();
        for _ in 0..3 {
            echo(&client).await;
        }
        assert_eq!(server.requests(), ["POST /api1"; 3]);
    }

    #[tokio::test]
    async fn a_changed_session_state_moves_every_clone_to_the_new_session() {
        let server = Server::start("s1", None).await;
        let client = server.client();
        let clone = client.clone();
        echo(&client).await;

        let moved = server.session("s2", "2");
        server.set(|s| {
            s.response_state = "s2".into();
            s.session = Some(moved);
        });
        echo(&client).await;
        assert_eq!(
            clone.event_source_url().as_deref(),
            Some(format!("{}/events2", server.base).as_str())
        );
        echo(&clone).await;
        assert_eq!(
            server.requests(),
            ["POST /api1", "POST /api1", "GET /session", "POST /api2"]
        );
    }

    #[tokio::test]
    async fn calls_that_see_the_change_together_fetch_the_session_once() {
        let server = Server::start("s2", None).await;
        let moved = server.session("s2", "2");
        server.set(|s| s.session = Some(moved));
        let client = server.client();
        tokio::join!(echo(&client), echo(&client), echo(&client), echo(&client));
        assert_eq!(server.session_fetches(), 1);
        echo(&client).await;
        assert_eq!(
            server.requests().last().map(String::as_str),
            Some("POST /api2")
        );
    }

    #[tokio::test]
    async fn a_session_that_disagrees_with_its_responses_is_fetched_once_per_change() {
        // The Session object says "x"; responses keep saying "s2".
        let server = Server::start("s2", None).await;
        let odd = server.session("x", "2");
        server.set(|s| s.session = Some(odd));
        let client = server.client();
        for _ in 0..3 {
            echo(&client).await;
        }
        assert_eq!(server.session_fetches(), 1);

        server.set(|s| s.response_state = "s3".into());
        echo(&client).await;
        assert_eq!(server.session_fetches(), 2);
    }

    #[tokio::test]
    async fn a_failed_fetch_keeps_the_old_session_until_the_state_changes_again() {
        let server = Server::start("s2", None).await;
        let client = server.client();
        for _ in 0..3 {
            echo(&client).await;
        }
        assert_eq!(server.session_fetches(), 1);
        assert_eq!(
            client.event_source_url().as_deref(),
            Some(format!("{}/events1", server.base).as_str())
        );
        assert_eq!(
            server.requests().last().map(String::as_str),
            Some("POST /api1")
        );
    }
}

mod transfers {
    use super::super::{API_TIMEOUT, JmapClient};
    use crate::session::JmapSession;
    use std::time::Duration;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;

    /// A blob download slower than the API calls' total timeout still
    /// completes: blob transfers have no total timeout (#100).
    #[tokio::test]
    async fn a_download_slower_than_the_api_timeout_completes() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("addr"));
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("accept");
            let mut stream = BufReader::new(stream);
            loop {
                let mut line = String::new();
                stream.read_line(&mut line).await.expect("read");
                if line.trim().is_empty() {
                    break;
                }
            }
            let stream = stream.get_mut();
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nab")
                .await;
            let _ = stream.flush().await;
            tokio::time::sleep(API_TIMEOUT + Duration::from_secs(1)).await;
            let _ = stream.write_all(b"cd").await;
        });
        let session = JmapSession {
            username: "alice".into(),
            api_url: format!("{base}/api"),
            upload_url: format!("{base}/upload"),
            download_url: format!("{base}/download/{{blobId}}"),
            event_source_url: None,
            account_id: "acct".into(),
            state: "s1".into(),
            max_objects_in_get: 500,
            max_objects_in_set: 500,
            max_calls_in_request: 16,
            supports_push: false,
            supports_submission: false,
        };
        let client = JmapClient::new(format!("{base}/session"), &session, "Bearer t".into())
            .expect("client");
        let bytes = client.download_blob("b1").await.expect("download");
        assert_eq!(bytes, b"abcd");
    }
}
