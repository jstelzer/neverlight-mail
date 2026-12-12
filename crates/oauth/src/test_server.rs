//! An HTTP server on 127.0.0.1 for tests: answers each request with the
//! next of its responses (the last one repeats) and records what it got.

use std::sync::{Arc, Mutex};

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

use crate::types::OAuthMetadata;

/// A request as the server saw it: "METHOD /path", and the body.
pub(crate) type Seen = (String, String);

pub(crate) struct TestServer {
    pub base: String,
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl TestServer {
    /// `responses` are whole HTTP responses, status line to body; `{base}`
    /// in one becomes this server's `http://127.0.0.1:<port>`.
    pub(crate) async fn start(responses: Vec<String>) -> TestServer {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("addr"));
        let responses: Vec<String> = responses
            .iter()
            .map(|r| with_length(&r.replace("{base}", &base)))
            .collect();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let record = seen.clone();
        tokio::spawn(async move {
            let mut n = 0;
            while let Ok((stream, _)) = listener.accept().await {
                let response = responses[n.min(responses.len() - 1)].clone();
                n += 1;
                let mut stream = BufReader::new(stream);
                let mut first = String::new();
                if stream.read_line(&mut first).await.is_err() {
                    continue;
                }
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    if stream.read_line(&mut line).await.unwrap_or(0) == 0 || line.trim().is_empty()
                    {
                        break;
                    }
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = v.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0; length];
                let _ = stream.read_exact(&mut body).await;
                let request = first
                    .split_whitespace()
                    .take(2)
                    .collect::<Vec<_>>()
                    .join(" ");
                record
                    .lock()
                    .expect("seen")
                    .push((request, String::from_utf8_lossy(&body).into_owned()));
                let _ = stream.get_mut().write_all(response.as_bytes()).await;
            }
        });
        TestServer { base, seen }
    }

    pub(crate) fn seen(&self) -> Vec<Seen> {
        self.seen.lock().expect("seen").clone()
    }
}

/// `response` with its `Content-Length` set to its body's, as it is after
/// `{base}` is filled in.
fn with_length(response: &str) -> String {
    let Some((head, body)) = response.split_once("\r\n\r\n") else {
        return response.to_string();
    };
    let head: Vec<String> = head
        .split("\r\n")
        .map(|line| {
            if line.to_ascii_lowercase().starts_with("content-length:") {
                format!("Content-Length: {}", body.len())
            } else {
                line.to_string()
            }
        })
        .collect();
    format!("{}\r\n\r\n{body}", head.join("\r\n"))
}

/// A `200 OK` with a JSON body.
pub(crate) fn json(body: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    )
}

/// A redirect to `to`.
pub(crate) fn redirect(status: u16, to: &str) -> String {
    format!(
        "HTTP/1.1 {status} X\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    )
}

/// Metadata for an authorization server at `base` that follows the mail
/// profile (-08 §3.2), with `protected_resources` naming `base` itself.
pub(crate) fn conforming_metadata(base: &str) -> OAuthMetadata {
    OAuthMetadata {
        issuer: base.into(),
        authorization_endpoint: format!("{base}/authorize"),
        token_endpoint: format!("{base}/token"),
        registration_endpoint: format!("{base}/register"),
        scopes_supported: vec!["urn:ietf:params:oauth:scope:mail".into()],
        response_types_supported: vec!["code".into()],
        grant_types_supported: vec!["authorization_code".into(), "refresh_token".into()],
        token_endpoint_auth_methods_supported: vec!["none".into()],
        code_challenge_methods_supported: vec!["S256".into()],
        revocation_endpoint: None,
        authorization_response_iss_parameter_supported: true,
        protected_resources: Some(vec![base.into()]),
    }
}
