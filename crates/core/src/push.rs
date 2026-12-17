//! JMAP EventSource push notifications (RFC 8620 §7.3).
//!
//! SSE stream that replaces IMAP IDLE. The server sends state change events
//! when data changes, allowing the client to trigger delta sync only when needed.

use std::collections::HashMap;
use std::time::Duration;

use serde_json::Value;

use crate::engine::client::JmapClient;
use crate::engine::error::JmapError;
use crate::engine::policy::{self, PushEnded, PushResponse};

/// Why a push stream ended with an error.
#[derive(Debug, thiserror::Error)]
pub enum PushError {
    #[error("The server doesn't offer EventSource push")]
    Unsupported,
    #[error("EventSource: nothing for {0:?}, not even a ping")]
    Silent(Duration),
    #[error("EventSource: {0}")]
    Api(#[from] JmapError),
}

impl PushError {
    /// What kind of end this is, for `policy::push_ended`.
    pub fn ended(&self) -> PushEnded {
        match self {
            Self::Unsupported => PushEnded::Unavailable,
            Self::Silent(_) => PushEnded::Dropped,
            Self::Api(JmapError::Unauthorized { .. }) => PushEnded::Rejected,
            Self::Api(JmapError::Transport(e)) if !e.is_decode() => PushEnded::Dropped,
            Self::Api(JmapError::Status { status, .. }) if *status == 429 || *status >= 500 => {
                PushEnded::Dropped
            }
            Self::Api(_) => PushEnded::Unavailable,
        }
    }
}

/// Why `watch` returned: the frontend acts on it.
#[derive(Debug)]
pub enum PushStop {
    /// Reconnect the account; its new session watches again.
    Reconnect(PushError),
    /// No push here: poll (`policy::POLL_INTERVAL`), and watch again after
    /// `policy::PUSH_REPROBE_AFTER`.
    Poll(PushError),
}

impl PushStop {
    pub fn error(&self) -> &PushError {
        match self {
            Self::Reconnect(e) | Self::Poll(e) => e,
        }
    }
}

/// A state change event from the EventSource stream.
#[derive(Debug, Clone)]
pub struct StateChange {
    /// Map of type name → new state token.
    /// e.g. { "Email" → "s42", "Mailbox" → "s15" }
    pub changed: HashMap<String, String>,
    pub cause: ChangeCause,
}

/// Why `watch` reports a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeCause {
    /// The server pushed it: `changed` says what.
    Pushed,
    /// The stream opened: again after it ended (#257), or for the first
    /// time in a new watch (#297). What changed before it was open isn't
    /// pushed (RFC 8620 §7.3 sends missed changes only for a
    /// `Last-Event-ID`), and a new watch starts after the frontend's last
    /// sync, so anything may have: `changed` is empty, and the frontend
    /// refreshes everything.
    Opened,
}

impl StateChange {
    fn opened() -> Self {
        Self {
            changed: HashMap::new(),
            cause: ChangeCause::Opened,
        }
    }
}

/// What a stream says, as `listen_heard` reports it.
enum Heard {
    /// It's open: a `200` and its headers.
    Opened,
    Changed(StateChange),
}

/// Configuration for EventSource connection.
pub struct EventSourceConfig {
    /// JMAP types to listen for (e.g. ["Email", "Mailbox"]).
    pub types: Vec<String>,
    /// Whether the stream ends after its first state change.
    pub close_after: CloseAfter,
    /// Seconds between the server's pings when nothing else is sent
    /// (RFC 8620 §7.3). `listen` takes twice this without a byte as a dead
    /// stream. 0 asks for no pings, and nothing then notices a stream that
    /// died quietly, beyond TCP keepalive: avoid it.
    pub ping: u32,
}

/// The EventSource `closeafter` argument (RFC 8620 §7.3): the only two
/// values a server takes. A count (`closeafter=0`) was sent before #110;
/// Fastmail let it through, Stalwart and James answer 400.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseAfter {
    /// Keep the stream open (`no`).
    Never,
    /// End it after the first state change (`state`): `listen` returns.
    FirstState,
}

impl CloseAfter {
    fn as_arg(self) -> &'static str {
        match self {
            Self::Never => "no",
            Self::FirstState => "state",
        }
    }
}

impl EventSourceConfig {
    /// How long `listen` waits for the next byte before giving up on the
    /// stream: two ping intervals, so one late ping isn't fatal.
    fn idle_limit(&self) -> Option<Duration> {
        (self.ping > 0).then(|| Duration::from_secs(2 * u64::from(self.ping)))
    }
}

impl Default for EventSourceConfig {
    fn default() -> Self {
        Self {
            types: vec!["Email".into(), "Mailbox".into()],
            close_after: CloseAfter::Never,
            // Servers may not require more than 30 (RFC 8620 §7.3), so 30
            // is honoured as asked.
            ping: 30,
        }
    }
}

/// Build the EventSource URL with query parameters.
///
/// If the template contains `{types}`, `{closeafter}`, `{ping}` placeholders
/// (RFC 8620 §7.3), they are substituted. Otherwise query params are appended.
pub fn build_event_source_url(template: &str, config: &EventSourceConfig) -> String {
    let types_str = config.types.join(",");
    let close_after_str = config.close_after.as_arg();
    let ping_str = config.ping.to_string();

    if template.contains("{types}") {
        // Template-style URL — substitute placeholders
        template
            .replace("{types}", &types_str)
            .replace("{closeafter}", close_after_str)
            .replace("{ping}", &ping_str)
    } else {
        // Bare URL — append query parameters
        let sep = if template.contains('?') { "&" } else { "?" };
        format!("{template}{sep}types={types_str}&closeafter={close_after_str}&ping={ping_str}")
    }
}

/// Parse an SSE `state` event data payload into a StateChange.
///
/// The event data is JSON:
/// ```json
/// {
///   "changed": {
///     "u1234": {
///       "Email": "s42",
///       "Mailbox": "s15"
///     }
///   }
/// }
/// ```
pub(crate) fn parse_state_change(data: &str, account_id: &str) -> Option<StateChange> {
    let json: Value = serde_json::from_str(data).ok()?;
    let changed = json
        .get("changed")
        .and_then(|v| v.as_object())?
        .get(account_id)
        .and_then(|v| v.as_object())?;

    let mut map = HashMap::new();
    for (type_name, state) in changed {
        let Some(state_str) = state.as_str() else {
            continue;
        };
        map.insert(type_name.clone(), state_str.to_string());
    }

    if map.is_empty() {
        None
    } else {
        Some(StateChange {
            changed: map,
            cause: ChangeCause::Pushed,
        })
    }
}

/// A parsed SSE event block.
struct SseEvent {
    event_type: Option<String>,
    data: String,
}

/// Take the first complete SSE event (up to a blank line, CRLF or LF) off
/// the front of `buf` and decode it. `None` until one has fully arrived.
/// The buffer holds bytes, so a character split across two network reads
/// is decoded whole.
fn split_sse_event(buf: &mut Vec<u8>) -> Option<String> {
    let find = |needle: &[u8]| {
        buf.windows(needle.len())
            .position(|w| w == needle)
            .map(|pos| (pos, needle.len()))
    };
    let (pos, len) = match (find(b"\r\n\r\n"), find(b"\n\n")) {
        (Some(crlf), Some(lf)) => crlf.min(lf),
        (crlf, lf) => crlf.or(lf)?,
    };
    let block = String::from_utf8_lossy(&buf[..pos]).into_owned();
    buf.drain(..pos + len);
    Some(block)
}

/// Parse an SSE event block into its `event:` type and concatenated `data:` payload.
fn parse_sse_block(block: &str) -> SseEvent {
    let mut event_type = None;
    let mut data_parts: Vec<&str> = Vec::new();

    for line in block.lines() {
        // Strip trailing CR if present (mixed line endings)
        let line = line.strip_suffix('\r').unwrap_or(line);

        if let Some(value) = line.strip_prefix("event:") {
            event_type = Some(value.trim().to_string());
        } else if let Some(value) = line.strip_prefix("data:") {
            data_parts.push(value.trim());
        }
        // Ignore id:, retry:, comments (:), and unknown fields
    }

    SseEvent {
        event_type,
        // Per SSE spec, multiple data: lines are joined with newlines
        data: data_parts.join("\n"),
    }
}

/// Listen to the EventSource stream and call `on_change` for each state change.
///
/// This is a long-lived connection. Call from a spawned task.
/// Returns when the connection closes or an error occurs, including no byte
/// for `config`'s idle limit (two ping intervals): the stream is taken as
/// dead and the caller reconnects.
pub async fn listen(
    client: &JmapClient,
    config: &EventSourceConfig,
    mut on_change: impl FnMut(StateChange),
) -> Result<(), PushError> {
    listen_heard(client, config, |heard| {
        if let Heard::Changed(change) = heard {
            on_change(change);
        }
    })
    .await
}

/// [`listen`], also saying when the stream is open.
async fn listen_heard(
    client: &JmapClient,
    config: &EventSourceConfig,
    mut on_heard: impl FnMut(Heard),
) -> Result<(), PushError> {
    let Some(template) = client.event_source_url() else {
        return Err(PushError::Unsupported);
    };

    let url = build_event_source_url(&template, config);
    log::info!("Connecting EventSource: {}", url);

    let auth = client.auth_header().await;
    let mut resp = client
        .stream_http
        .get(&url)
        .header("Accept", "text/event-stream")
        .header("Authorization", &auth)
        .send()
        .await
        .map_err(JmapError::from)?;

    if !resp.status().is_success() {
        return Err(JmapError::from_status(resp.status(), None).into());
    }

    log::debug!("EventSource connected, streaming events");
    on_heard(Heard::Opened);

    // Stream SSE events as they arrive (long-lived connection).
    // reqwest::Response::chunk() reads the next chunk from the response body
    // without buffering the entire response.
    let mut buffer: Vec<u8> = Vec::new();
    let idle_limit = config.idle_limit();

    loop {
        let next = match idle_limit {
            Some(limit) => tokio::time::timeout(limit, resp.chunk())
                .await
                .map_err(|_| PushError::Silent(limit))?,
            None => resp.chunk().await,
        };
        let Some(chunk) = next.map_err(JmapError::from)? else {
            break;
        };
        buffer.extend_from_slice(&chunk);

        while let Some(block) = split_sse_event(&mut buffer) {
            let parsed = parse_sse_block(&block);

            // Only process "state" events (or events with no explicit type, per SSE spec default)
            if let Some(ref et) = parsed.event_type
                && et != "state"
            {
                continue;
            }

            if parsed.data.is_empty() {
                continue;
            }

            if let Some(change) = parse_state_change(&parsed.data, &client.account_id) {
                log::debug!("EventSource: state change received");
                on_heard(Heard::Changed(change));
                if config.close_after == CloseAfter::FirstState {
                    return Ok(());
                }
            }
        }
    }

    log::debug!("EventSource stream ended");
    Ok(())
}

/// Listen for as long as push works: open the stream again whenever it
/// ends (`policy::push_ended`: at once after a clean close, with backoff
/// after a drop), and return only when the frontend must act. All three
/// frontends run this, so they all treat a dropped stream the same way.
///
/// Each time the stream opens, `on_change` gets a `ChangeCause::Opened`
/// change: nothing replays what changed while it was down (#257), or
/// between the frontend's last sync and a new watch's first open (#297,
/// `tla/Refresh.tla`: at connect, after a reconnect, when polling tries
/// push again). It comes once the stream is open, so a change after the
/// frontend's refresh is still pushed.
pub async fn watch(
    client: &JmapClient,
    config: &EventSourceConfig,
    mut on_change: impl FnMut(StateChange),
) -> PushStop {
    let mut failures: u32 = 0;
    loop {
        let mut delivered = false;
        let result = listen_heard(client, config, |heard| match heard {
            Heard::Opened => on_change(StateChange::opened()),
            Heard::Changed(change) => {
                delivered = true;
                on_change(change);
            }
        })
        .await;
        // A stream that delivered a change was working: start counting again.
        if delivered {
            failures = 0;
        }
        let (ended, error) = match result {
            Ok(()) => (PushEnded::Closed, None),
            Err(e) => (e.ended(), Some(e)),
        };
        if ended == PushEnded::Closed {
            failures = 0;
        } else {
            failures = failures.saturating_add(1);
        }
        match (policy::push_ended(ended, failures), error) {
            (PushResponse::Relisten { after }, error) => {
                if let Some(e) = error {
                    log::warn!("Push dropped ({e}); listening again in {after:?}");
                }
                tokio::time::sleep(after).await;
            }
            (PushResponse::Reconnect, Some(e)) => return PushStop::Reconnect(e),
            (PushResponse::Poll, Some(e)) => return PushStop::Poll(e),
            // Only an error reconnects or polls; a clean close relistens.
            (PushResponse::Reconnect | PushResponse::Poll, None) => {
                tokio::time::sleep(policy::RELISTEN_AFTER_CLOSE).await;
            }
        }
    }
}

#[cfg(test)]
#[path = "push_tests.rs"]
mod tests;
