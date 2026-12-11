//! A one-request HTTP server on 127.0.0.1, for tests of what the client does
//! with a server's bytes and timing: a push stream, a slow download, an
//! upload refused as too large.

use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

use crate::client::JmapClient;
use crate::session::JmapSession;

/// What the server does once it has read the request, in order. The
/// response's status line and headers are the caller's to send.
pub(crate) enum Step {
    Send(Vec<u8>),
    Wait(Duration),
}

impl Step {
    pub(crate) fn text(text: &str) -> Step {
        Step::Send(text.as_bytes().to_vec())
    }
}

/// Serve one request: read its head and any `Content-Length` body, run
/// `steps`, close. Returns the server's base URL (`http://127.0.0.1:<port>`).
pub(crate) async fn serve_once(steps: Vec<Step>) -> String {
    serve_once_recording(steps).await.0
}

/// [`serve_once`], also handing back the request's body once it's read.
pub(crate) async fn serve_once_recording(
    steps: Vec<Step>,
) -> (String, tokio::sync::oneshot::Receiver<Vec<u8>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    let (sent_body, received) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("accept");
        let mut stream = BufReader::new(stream);
        let mut length = 0;
        loop {
            let mut line = String::new();
            stream.read_line(&mut line).await.expect("read");
            if line.trim().is_empty() {
                break;
            }
            if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                length = v.trim().parse().expect("length");
            }
        }
        let mut body = vec![0; length];
        stream.read_exact(&mut body).await.expect("body");
        let _ = sent_body.send(body);
        let stream = stream.get_mut();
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
    (base, received)
}

/// A complete `200 OK` with a JSON body, as one step.
pub(crate) fn json_response(body: &serde_json::Value) -> Step {
    let body = body.to_string();
    Step::text(&format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    ))
}

/// A client whose session (`JmapSession::for_test`) points at `base`.
pub(crate) fn client(base: &str, session: JmapSession) -> JmapClient {
    JmapClient::new(format!("{base}/session"), &session, "Bearer t".into()).expect("client")
}
