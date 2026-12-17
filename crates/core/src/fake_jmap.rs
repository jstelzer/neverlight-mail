//! A fake JMAP API on 127.0.0.1, for the failures real servers won't produce
//! on demand (#16): a status, a dropped connection, a garbled body, or a
//! method error, at the moment a test chooses.
//!
//! It implements no JMAP. A test says what each method answers (`on`), and
//! which request fails and how (`fail`); every call is recorded. A method
//! with no answer gets `unknownMethod`, naming it, so a missing script shows
//! in the failure. A request can also be held (`hold`) until the test
//! releases it, then answered as scripted: a reply that comes late. Where
//! the exact shape of a server's failure matters, copy
//! what that server sent. The interop suites (Stalwart, Cyrus, James) cover
//! how real servers behave; this covers what the client does when one fails.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

use crate::engine::client::JmapClient;
use crate::engine::session::JmapSession;

/// How one request fails.
#[derive(Debug, Clone)]
pub(crate) enum Fault {
    /// An HTTP status with an empty JSON body; `Retry-After` in seconds.
    Status {
        status: u16,
        retry_after: Option<u32>,
    },
    /// The connection closes before any response.
    Drop,
    /// The method is answered as scripted (whatever it does, done), then
    /// the connection closes before the response: a lost reply.
    LostReply,
    /// `200 OK` with a body that isn't JSON (a proxy's error page).
    Garbled,
    /// `200 OK` with JSON that isn't a JMAP response.
    WrongShape,
    /// The method answers `["error", {"type": ...}]`, the request succeeds.
    Method(&'static str),
    /// A redirect (`status`, e.g. 302 or 307) to `to`, a full URL.
    Redirect { status: u16, to: String },
}

impl Fault {
    pub(crate) fn status(status: u16) -> Fault {
        Fault::Status {
            status,
            retry_after: None,
        }
    }
}

/// A method's answer: its result, or a method error (`{"type": ...}`).
type Answer = Box<dyn FnMut(&Value) -> Result<Value, Value> + Send>;

#[derive(Default)]
struct Script {
    answers: HashMap<String, Answer>,
    /// Faults by method, each used once, in order; `None` lets one through.
    faults: HashMap<String, VecDeque<Option<Fault>>>,
    /// Every method call received, with its arguments, in order.
    calls: Vec<(String, Value)>,
    /// Every HTTP request received, in order.
    requests: Vec<Seen>,
    /// Holds by method, each used once, in order.
    holds: HashMap<String, VecDeque<Hold>>,
}

/// An HTTP request as the fake saw it.
#[derive(Debug, Clone)]
pub(crate) struct Seen {
    pub method: String,
    pub path: String,
    /// Whether it carried an `Authorization` header.
    pub authorized: bool,
    pub body: Vec<u8>,
}

pub(crate) struct FakeJmap {
    base: String,
    script: Arc<Mutex<Script>>,
}

/// What one HTTP request gets back.
enum Reply {
    Json(u16, Option<u32>, Value),
    Raw(&'static str),
    Redirect(u16, String),
    Close,
}

impl FakeJmap {
    pub(crate) async fn start() -> FakeJmap {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("addr"));
        let script = Arc::new(Mutex::new(Script::default()));
        let served = script.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let script = served.clone();
                tokio::spawn(async move {
                    let mut stream = BufReader::new(stream);
                    let Some(seen) = read_request(&mut stream).await else {
                        return;
                    };
                    if let Some(hold) = take_hold(&script, &seen) {
                        hold.arrived.notify_one();
                        hold.release.notified().await;
                    }
                    let reply = respond(&script, seen);
                    let bytes = match reply {
                        Reply::Close => return,
                        Reply::Redirect(status, to) => format!(
                            "HTTP/1.1 {status} X\r\nLocation: {to}\r\n\
                             Content-Length: 0\r\nConnection: close\r\n\r\n"
                        ),
                        Reply::Raw(text) => http(200, None, "text/html", text),
                        Reply::Json(status, retry_after, value) => {
                            http(status, retry_after, "application/json", &value.to_string())
                        }
                    };
                    let _ = stream.get_mut().write_all(bytes.as_bytes()).await;
                });
            }
        });
        FakeJmap { base, script }
    }

    /// What `method` answers from now on, given its arguments.
    pub(crate) fn on(
        &self,
        method: &str,
        mut answer: impl FnMut(&Value) -> Value + Send + 'static,
    ) -> &Self {
        self.on_result(method, move |args| Ok(answer(args)))
    }

    /// [`on`](Self::on), for an answer that can be a method error: `Err`
    /// is the error's object, `{"type": "stateMismatch"}`.
    pub(crate) fn on_result(
        &self,
        method: &str,
        answer: impl FnMut(&Value) -> Result<Value, Value> + Send + 'static,
    ) -> &Self {
        self.lock().answers.insert(method.into(), Box::new(answer));
        self
    }

    /// The next request calling `method` fails with `fault`. Queued faults
    /// for one method apply to its next requests, one each, in order.
    pub(crate) fn fail(&self, method: &str, fault: Fault) -> &Self {
        self.queue(method, Some(fault))
    }

    /// The next request calling `method` is answered, before the faults
    /// queued after this: `pass(m).fail(m, f)` fails its second request.
    pub(crate) fn pass(&self, method: &str) -> &Self {
        self.queue(method, None)
    }

    fn queue(&self, method: &str, fault: Option<Fault>) -> &Self {
        self.lock()
            .faults
            .entry(method.into())
            .or_default()
            .push_back(fault);
        self
    }

    /// The method names called so far, in order.
    pub(crate) fn methods(&self) -> Vec<String> {
        self.lock().calls.iter().map(|(m, _)| m.clone()).collect()
    }

    /// The arguments of every call to `method` so far.
    pub(crate) fn args(&self, method: &str) -> Vec<Value> {
        self.lock()
            .calls
            .iter()
            .filter(|(m, _)| m == method)
            .map(|(_, a)| a.clone())
            .collect()
    }

    /// A client for this server (`JmapSession::for_test`, account `acct`).
    pub(crate) fn client(&self) -> JmapClient {
        crate::test_http::client(&self.base, JmapSession::for_test(&self.base))
    }

    /// Every HTTP request received so far.
    pub(crate) fn requests(&self) -> Vec<Seen> {
        self.lock().requests.clone()
    }

    /// `http://127.0.0.1:<port>`: another fake is another origin.
    pub(crate) fn base(&self) -> &str {
        &self.base
    }

    /// Hold the next request that calls `method` until `release` is
    /// called on what this returns; it's then answered as scripted.
    pub(crate) fn hold(&self, method: &str) -> Hold {
        let hold = Hold {
            arrived: Arc::default(),
            release: Arc::default(),
        };
        self.lock()
            .holds
            .entry(method.to_owned())
            .or_default()
            .push_back(hold.clone());
        hold
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Script> {
        self.script.lock().expect("script")
    }
}

/// A held request (`FakeJmap::hold`). It isn't recorded (`methods`,
/// `requests`) until it's released.
#[derive(Clone)]
pub(crate) struct Hold {
    arrived: Arc<tokio::sync::Notify>,
    release: Arc<tokio::sync::Notify>,
}

impl Hold {
    /// Wait until the request is here, held.
    pub(crate) async fn arrived(&self) {
        self.arrived.notified().await;
    }

    /// Let it be answered.
    pub(crate) fn release(&self) {
        self.release.notify_one();
    }
}

/// The hold for a request, if one of its method calls has one.
fn take_hold(script: &Mutex<Script>, seen: &Seen) -> Option<Hold> {
    let request: Value = serde_json::from_slice(&seen.body).ok()?;
    let mut script = script.lock().expect("script");
    let methods: Vec<String> = request["methodCalls"]
        .as_array()?
        .iter()
        .filter_map(|c| c[0].as_str().map(str::to_owned))
        .collect();
    methods
        .iter()
        .find_map(|m| script.holds.get_mut(m).and_then(VecDeque::pop_front))
}

/// Read a request's head and `Content-Length` body; `None` if it's cut off.
async fn read_request(stream: &mut BufReader<tokio::net::TcpStream>) -> Option<Seen> {
    let mut first = String::new();
    if stream.read_line(&mut first).await.ok()? == 0 {
        return None;
    }
    let mut parts = first.split_whitespace();
    let (method, path) = (parts.next()?.to_owned(), parts.next()?.to_owned());
    let (mut length, mut authorized) = (0, false);
    loop {
        let mut line = String::new();
        if stream.read_line(&mut line).await.ok()? == 0 {
            return None;
        }
        if line.trim().is_empty() {
            break;
        }
        let lower = line.to_ascii_lowercase();
        if let Some(v) = lower.strip_prefix("content-length:") {
            length = v.trim().parse().ok()?;
        }
        authorized |= lower.starts_with("authorization:");
    }
    let mut body = vec![0; length];
    stream.read_exact(&mut body).await.ok()?;
    Some(Seen {
        method,
        path,
        authorized,
        body,
    })
}

/// Answer one request: the first queued fault of any method it calls, else
/// each call's answer.
fn respond(script: &Mutex<Script>, seen: Seen) -> Reply {
    let mut script = script.lock().expect("script");
    let request: Value = serde_json::from_slice(&seen.body).unwrap_or(Value::Null);
    script.requests.push(seen);
    let calls: Vec<(String, Value, String)> = request["methodCalls"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| {
            let name = c[0].as_str().unwrap_or_default().to_owned();
            let id = c[2].as_str().unwrap_or_default().to_owned();
            (name, c[1].clone(), id)
        })
        .collect();
    script
        .calls
        .extend(calls.iter().map(|(m, a, _)| (m.clone(), a.clone())));

    let mut responses = Vec::new();
    for (method, args, id) in &calls {
        let fault = script
            .faults
            .get_mut(method)
            .and_then(VecDeque::pop_front)
            .flatten();
        match fault {
            Some(Fault::Status {
                status,
                retry_after,
            }) => return Reply::Json(status, retry_after, json!({})),
            Some(Fault::Drop) => return Reply::Close,
            Some(Fault::LostReply) => {
                if let Some(answer) = script.answers.get_mut(method) {
                    let _ = answer(args);
                }
                return Reply::Close;
            }
            Some(Fault::Garbled) => return Reply::Raw("<html>Bad Gateway</html>"),
            Some(Fault::Redirect { status, to }) => return Reply::Redirect(status, to),
            Some(Fault::WrongShape) => return Reply::Json(200, None, json!({ "ok": true })),
            Some(Fault::Method(kind)) => {
                responses.push(json!(["error", { "type": kind }, id]));
            }
            None => match script.answers.get_mut(method) {
                Some(answer) => match answer(args) {
                    Ok(result) => responses.push(json!([method, result, id])),
                    Err(error) => responses.push(json!(["error", error, id])),
                },
                None => responses.push(json!([
                    "error",
                    { "type": "unknownMethod", "description": format!("fake: no answer for {method}") },
                    id
                ])),
            },
        }
    }
    Reply::Json(
        200,
        None,
        json!({ "methodResponses": responses, "sessionState": "s1" }),
    )
}

fn http(status: u16, retry_after: Option<u32>, content_type: &str, body: &str) -> String {
    let retry = retry_after
        .map(|s| format!("Retry-After: {s}\r\n"))
        .unwrap_or_default();
    format!(
        "HTTP/1.1 {status} X\r\nContent-Type: {content_type}\r\n{retry}\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}
