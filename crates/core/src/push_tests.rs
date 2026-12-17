use super::*;

#[test]
fn builds_event_source_url() {
    let template =
        "https://api.fastmail.com/jmap/event/?types={types}&closeafter={closeafter}&ping={ping}";
    let config = EventSourceConfig {
        types: vec!["Email".into(), "Mailbox".into()],
        close_after: CloseAfter::FirstState,
        ping: 60,
    };

    let url = build_event_source_url(template, &config);
    assert_eq!(
        url,
        "https://api.fastmail.com/jmap/event/?types=Email,Mailbox&closeafter=state&ping=60"
    );
}

#[test]
fn builds_url_with_defaults() {
    let template = "https://example.com/event/?types={types}&closeafter={closeafter}&ping={ping}";
    let config = EventSourceConfig::default();
    let url = build_event_source_url(template, &config);
    assert!(url.contains("types=Email,Mailbox"));
    // Only "state" and "no" are valid (RFC 8620 §7.3); a count is refused.
    assert!(url.contains("closeafter=no"));
}

#[test]
fn parses_state_change_event() {
    let data = r#"{"changed":{"u1234":{"Email":"s42","Mailbox":"s15"}}}"#;
    let change = parse_state_change(data, "u1234").unwrap();

    assert_eq!(change.changed.get("Email").unwrap(), "s42");
    assert_eq!(change.changed.get("Mailbox").unwrap(), "s15");
}

#[test]
fn parses_single_type_change() {
    let data = r#"{"changed":{"u1234":{"Email":"s99"}}}"#;
    let change = parse_state_change(data, "u1234").unwrap();

    assert_eq!(change.changed.len(), 1);
    assert_eq!(change.changed.get("Email").unwrap(), "s99");
}

#[test]
fn ignores_other_accounts() {
    let data = r#"{"changed":{"u9999":{"Email":"s42"}}}"#;
    let result = parse_state_change(data, "u1234");
    assert!(result.is_none());
}

#[test]
fn handles_invalid_json() {
    assert!(parse_state_change("not json", "u1234").is_none());
    assert!(parse_state_change("{}", "u1234").is_none());
    assert!(parse_state_change(r#"{"changed":{}}"#, "u1234").is_none());
}

// -- SSE block parsing ---------------------------------------------------

#[test]
fn splits_lf_events() {
    let mut buf = b"data: hello\n\ndata: world\n\n".to_vec();
    assert_eq!(split_sse_event(&mut buf).as_deref(), Some("data: hello"));
    assert_eq!(buf, b"data: world\n\n");
}

#[test]
fn splits_crlf_events() {
    let mut buf = b"data: hello\r\n\r\ndata: world\r\n\r\n".to_vec();
    assert_eq!(split_sse_event(&mut buf).as_deref(), Some("data: hello"));
    assert_eq!(buf, b"data: world\r\n\r\n");
}

#[test]
fn splits_at_the_first_boundary_whatever_its_line_ending() {
    let mut buf = b"data: lf\n\ndata: crlf\r\n\r\n".to_vec();
    assert_eq!(split_sse_event(&mut buf).as_deref(), Some("data: lf"));
    assert_eq!(split_sse_event(&mut buf).as_deref(), Some("data: crlf"));
    assert!(buf.is_empty());
}

#[test]
fn no_split_on_incomplete() {
    assert!(split_sse_event(&mut b"data: partial\n".to_vec()).is_none());
    assert!(split_sse_event(&mut b"data: partial".to_vec()).is_none());
}

#[test]
fn a_character_split_across_reads_decodes_whole() {
    let event = "data: caf\u{e9}\n\n".as_bytes();
    let cut = event
        .iter()
        .position(|&b| b == 0xc3)
        .expect("first byte of é")
        + 1;
    let mut buf = event[..cut].to_vec();
    assert!(split_sse_event(&mut buf).is_none());
    buf.extend_from_slice(&event[cut..]);
    assert_eq!(
        split_sse_event(&mut buf).as_deref(),
        Some("data: caf\u{e9}")
    );
}

#[test]
fn pings_by_default_and_waits_two_intervals() {
    let config = EventSourceConfig::default();
    assert_eq!(config.ping, 30);
    assert_eq!(
        config.idle_limit(),
        Some(std::time::Duration::from_secs(60))
    );
    let no_pings = EventSourceConfig {
        ping: 0,
        ..Default::default()
    };
    assert_eq!(no_pings.idle_limit(), None);
}

#[test]
fn parses_sse_block_with_event_type() {
    let block = "event: state\ndata: {\"foo\":1}";
    let parsed = parse_sse_block(block);
    assert_eq!(parsed.event_type.as_deref(), Some("state"));
    assert_eq!(parsed.data, r#"{"foo":1}"#);
}

#[test]
fn parses_sse_block_no_event_type() {
    let block = "data: {\"foo\":1}";
    let parsed = parse_sse_block(block);
    assert!(parsed.event_type.is_none());
    assert_eq!(parsed.data, r#"{"foo":1}"#);
}

#[test]
fn parses_multiline_data() {
    let block = "data: line1\ndata: line2\ndata: line3";
    let parsed = parse_sse_block(block);
    assert_eq!(parsed.data, "line1\nline2\nline3");
}

#[test]
fn handles_crlf_lines_in_block() {
    let block = "event: state\r\ndata: payload";
    let parsed = parse_sse_block(block);
    assert_eq!(parsed.event_type.as_deref(), Some("state"));
    assert_eq!(parsed.data, "payload");
}

#[test]
fn ignores_non_state_event_types() {
    // Verifies the parse_sse_block captures the event type correctly
    // so the caller can filter on it
    let block = "event: ping\ndata: {}";
    let parsed = parse_sse_block(block);
    assert_eq!(parsed.event_type.as_deref(), Some("ping"));
}

// -- what kind of end an error is (policy::push_ended) ------------------------

#[test]
fn push_errors_say_how_the_stream_ended() {
    use super::PushError;
    use crate::engine::error::JmapError;
    use crate::engine::policy::PushEnded;
    let status = |status| {
        PushError::Api(JmapError::Status {
            status,
            retry_after: None,
        })
        .ended()
    };
    assert_eq!(PushError::Unsupported.ended(), PushEnded::Unavailable);
    assert_eq!(
        PushError::Silent(std::time::Duration::from_secs(60)).ended(),
        PushEnded::Dropped
    );
    assert_eq!(
        PushError::Api(JmapError::Unauthorized { status: 401 }).ended(),
        PushEnded::Rejected
    );
    assert_eq!(status(503), PushEnded::Dropped);
    assert_eq!(status(429), PushEnded::Dropped);
    assert_eq!(status(404), PushEnded::Unavailable);
    assert_eq!(status(400), PushEnded::Unavailable);
}

// -- listen against a local EventSource server -------------------------------

mod stream {
    use super::super::{CloseAfter, EventSourceConfig, listen};
    use crate::engine::client::JmapClient;
    use crate::engine::session::JmapSession;
    use crate::test_http::{self, Step};
    use std::time::{Duration, Instant};

    /// `event: <name>` with `data` (one SSE event, LF line endings).
    fn event(name: &str, data: &str) -> Step {
        Step::text(&format!("event: {name}\ndata: {data}\n\n"))
    }

    /// Serve one EventSource response that runs `steps`, then closes.
    /// Returns a client whose session points at it.
    async fn serve(steps: Vec<Step>) -> JmapClient {
        let head = Step::text(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
             Cache-Control: no-cache\r\nConnection: close\r\n\r\n",
        );
        let base = test_http::serve_once(std::iter::once(head).chain(steps).collect()).await;
        test_http::client(&base, JmapSession::for_test(&base))
    }

    fn state(email: &str) -> String {
        format!(r#"{{"changed":{{"acct":{{"Email":"{email}"}}}}}}"#)
    }

    async fn listen_for(
        client: &JmapClient,
        ping: u32,
    ) -> (Result<(), super::super::PushError>, Vec<String>, Duration) {
        let config = EventSourceConfig {
            close_after: CloseAfter::FirstState,
            ping,
            ..Default::default()
        };
        let started = Instant::now();
        let mut emails = Vec::new();
        let result = listen(client, &config, |c| {
            emails.extend(c.changed.get("Email").cloned());
        })
        .await;
        (result, emails, started.elapsed())
    }

    #[tokio::test]
    async fn a_pinging_stream_outlives_the_api_timeout() {
        // Pings every second until past the API calls' total timeout, then
        // a change. Before #100 the stream died at that timeout.
        let api = crate::engine::client::API_TIMEOUT;
        let mut steps = Vec::new();
        for _ in 0..api.as_secs() + 2 {
            steps.push(Step::Wait(Duration::from_secs(1)));
            steps.push(event("ping", r#"{"interval":1}"#));
        }
        steps.push(event("state", &state("s2")));
        let client = serve(steps).await;

        let (result, emails, took) = listen_for(&client, 1).await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(emails, ["s2"]);
        assert!(took > api, "{took:?}");
    }

    #[tokio::test]
    async fn a_silent_stream_is_given_up_after_two_ping_intervals() {
        let client = serve(vec![Step::Wait(Duration::from_secs(30))]).await;
        let (result, emails, took) = listen_for(&client, 1).await;
        let error = result.expect_err("a dead stream");
        assert!(
            matches!(error, super::super::PushError::Silent(_)),
            "{error}"
        );
        assert_eq!(error.ended(), crate::engine::policy::PushEnded::Dropped);
        assert!(emails.is_empty());
        assert!(
            took >= Duration::from_secs(2) && took < Duration::from_secs(5),
            "{took:?}"
        );
    }

    #[tokio::test]
    async fn a_change_split_mid_character_arrives_whole() {
        let bytes = format!("event: state\ndata: {}\n\n", state("s\u{e9}3")).into_bytes();
        let cut = bytes.iter().position(|&b| b == 0xc3).expect("é") + 1;
        let client = serve(vec![
            Step::Send(bytes[..cut].to_vec()),
            Step::Wait(Duration::from_millis(200)),
            Step::Send(bytes[cut..].to_vec()),
        ])
        .await;
        let (result, emails, _) = listen_for(&client, 30).await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(emails, ["s\u{e9}3"]);
    }

    #[tokio::test]
    async fn watch_stops_to_poll_when_the_server_has_no_push() {
        let mut session = JmapSession::for_test("http://127.0.0.1:9");
        session.event_source_url = None;
        let client = test_http::client("http://127.0.0.1:9", session);
        let stop = super::super::watch(&client, &EventSourceConfig::default(), |_| {}).await;
        assert!(
            matches!(
                stop,
                super::super::PushStop::Poll(super::super::PushError::Unsupported)
            ),
            "{stop:?}"
        );
    }

    #[tokio::test]
    async fn watch_stops_to_reconnect_when_the_stream_is_refused() {
        let base = test_http::serve_once(vec![Step::text(
            "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )])
        .await;
        let client = test_http::client(&base, JmapSession::for_test(&base));
        let stop = super::super::watch(&client, &EventSourceConfig::default(), |_| {}).await;
        assert!(
            matches!(stop, super::super::PushStop::Reconnect(_)),
            "{stop:?}"
        );
    }

    /// #257: changes made while the stream was down aren't replayed (RFC
    /// 8620 §7.3 asks for nothing on a new connection without
    /// Last-Event-ID), so a reopened stream must still tell the frontend.
    #[tokio::test]
    async fn a_reopened_stream_tells_the_frontend_to_look() {
        let head = || {
            Step::text(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
                 Cache-Control: no-cache\r\nConnection: close\r\n\r\n",
            )
        };
        // A change, then the stream closes; reopened, nothing is pushed.
        let (base, _) = test_http::serve_each(vec![
            vec![head(), event("state", &state("s1"))],
            vec![head(), Step::Wait(Duration::from_secs(30))],
        ])
        .await;
        let client = test_http::client(&base, JmapSession::for_test(&base));

        let (told, mut heard) = tokio::sync::mpsc::unbounded_channel();
        let watching = tokio::spawn(async move {
            super::super::watch(&client, &EventSourceConfig::default(), |change| {
                let _ = told.send(change);
            })
            .await
        });
        let mut changes = Vec::new();
        let _ = tokio::time::timeout(Duration::from_secs(5), async {
            while let Some(change) = heard.recv().await {
                changes.push(change);
                if changes.len() == 3 {
                    break;
                }
            }
        })
        .await;
        watching.abort();

        // Opened (#297), the change, opened again.
        assert_eq!(
            changes.len(),
            3,
            "the reopened stream said nothing: {changes:?}"
        );
        assert_eq!(
            changes[1].changed.get("Email").map(String::as_str),
            Some("s1")
        );
        assert_eq!(changes[1].cause, super::super::ChangeCause::Pushed);
        assert_eq!(changes[2].cause, super::super::ChangeCause::Opened);
        assert!(changes[2].changed.is_empty());
    }

    /// #297 (tla/Refresh.tla): a new watch (at connect, after a reconnect,
    /// or when polling tries push again) starts after the frontend's last
    /// sync; a change made before its stream opens isn't pushed either. So
    /// its first open tells the frontend to look too.
    #[tokio::test]
    async fn a_new_watch_tells_the_frontend_to_look_once_open() {
        let head = Step::text(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
             Cache-Control: no-cache\r\nConnection: close\r\n\r\n",
        );
        let (base, _) =
            test_http::serve_each(vec![vec![head, Step::Wait(Duration::from_secs(30))]]).await;
        let client = test_http::client(&base, JmapSession::for_test(&base));

        let (told, mut heard) = tokio::sync::mpsc::unbounded_channel();
        let watching = tokio::spawn(async move {
            super::super::watch(&client, &EventSourceConfig::default(), |change| {
                let _ = told.send(change);
            })
            .await
        });
        let first = tokio::time::timeout(Duration::from_secs(5), heard.recv()).await;
        watching.abort();

        let Ok(Some(change)) = first else {
            panic!("the new stream opened and said nothing");
        };
        assert_eq!(change.cause, super::super::ChangeCause::Opened);
        assert!(change.changed.is_empty());
    }
}
