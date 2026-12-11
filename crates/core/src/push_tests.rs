use super::*;

#[test]
fn builds_event_source_url() {
    let template =
        "https://api.fastmail.com/jmap/event/?types={types}&closeafter={closeafter}&ping={ping}";
    let config = EventSourceConfig {
        types: vec!["Email".into(), "Mailbox".into()],
        close_after: 300,
        ping: 60,
    };

    let url = build_event_source_url(template, &config);
    assert_eq!(
        url,
        "https://api.fastmail.com/jmap/event/?types=Email,Mailbox&closeafter=300&ping=60"
    );
}

#[test]
fn builds_url_with_defaults() {
    let template = "https://example.com/event/?types={types}&closeafter={closeafter}&ping={ping}";
    let config = EventSourceConfig::default();
    let url = build_event_source_url(template, &config);
    assert!(url.contains("types=Email,Mailbox"));
    assert!(url.contains("closeafter=0"));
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

// -- listen against a local EventSource server -------------------------------

mod stream {
    use super::super::{EventSourceConfig, listen};
    use crate::client::JmapClient;
    use crate::session::JmapSession;
    use std::time::{Duration, Instant};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;

    /// What the server does after the response headers, in order.
    pub(super) enum Step {
        Send(Vec<u8>),
        Wait(Duration),
    }

    /// `event: <name>` with `data` (one SSE event, LF line endings).
    pub(super) fn event(name: &str, data: &str) -> Step {
        Step::Send(format!("event: {name}\ndata: {data}\n\n").into_bytes())
    }

    /// Serve one EventSource response that runs `steps`, then closes.
    /// Returns a client whose session points at it.
    pub(super) async fn serve(steps: Vec<Step>) -> JmapClient {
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
            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
                        Cache-Control: no-cache\r\nConnection: close\r\n\r\n";
            if stream.write_all(head.as_bytes()).await.is_err() {
                return;
            }
            for step in steps {
                match step {
                    Step::Send(bytes) => {
                        if stream.write_all(&bytes).await.is_err() {
                            return;
                        }
                        let _ = stream.flush().await;
                    }
                    Step::Wait(d) => tokio::time::sleep(d).await,
                }
            }
        });
        let session = JmapSession {
            username: "alice".into(),
            api_url: format!("{base}/api"),
            upload_url: format!("{base}/upload"),
            download_url: format!("{base}/download"),
            event_source_url: Some(format!("{base}/events")),
            account_id: "acct".into(),
            state: "s1".into(),
            max_objects_in_get: 500,
            max_objects_in_set: 500,
            max_calls_in_request: 16,
            supports_push: true,
            supports_submission: false,
        };
        JmapClient::new(format!("{base}/session"), &session, "Bearer t".into()).expect("client")
    }

    pub(super) fn state(email: &str) -> String {
        format!(r#"{{"changed":{{"acct":{{"Email":"{email}"}}}}}}"#)
    }

    async fn listen_for(
        client: &JmapClient,
        ping: u32,
    ) -> (Result<(), String>, Vec<String>, Duration) {
        let config = EventSourceConfig {
            close_after: 1,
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
        let api = crate::client::API_TIMEOUT;
        let mut steps = Vec::new();
        for _ in 0..api.as_secs() + 2 {
            steps.push(Step::Wait(Duration::from_secs(1)));
            steps.push(event("ping", r#"{"interval":1}"#));
        }
        steps.push(event("state", &state("s2")));
        let client = serve(steps).await;

        let (result, emails, took) = listen_for(&client, 1).await;
        assert_eq!(result, Ok(()));
        assert_eq!(emails, ["s2"]);
        assert!(took > api, "{took:?}");
    }

    #[tokio::test]
    async fn a_silent_stream_is_given_up_after_two_ping_intervals() {
        let client = serve(vec![Step::Wait(Duration::from_secs(30))]).await;
        let (result, emails, took) = listen_for(&client, 1).await;
        let error = result.expect_err("a dead stream");
        assert!(error.contains("not even a ping"), "{error}");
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
        assert_eq!(result, Ok(()));
        assert_eq!(emails, ["s\u{e9}3"]);
    }
}
