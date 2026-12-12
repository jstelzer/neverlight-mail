//! What to do when a push stream ends (#17), and how to poll without one.
//!
//! `push::watch` follows this: it listens again by itself and returns only
//! when the frontend must act (reconnect, or poll).

use std::time::Duration;

use super::reconnect_delay;

/// Without push, refresh this often (routine refreshes, so throttled).
pub const POLL_INTERVAL: Duration = Duration::from_secs(60);

/// While polling, try push again after this long.
pub const PUSH_REPROBE_AFTER: Duration = Duration::from_secs(15 * 60);

/// After the server closes a stream cleanly, wait this long to reopen it,
/// so a server that closes at once isn't asked in a tight loop.
pub(crate) const RELISTEN_AFTER_CLOSE: Duration = Duration::from_secs(1);

/// How a push stream ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushEnded {
    /// The server closed it.
    Closed,
    /// The connection dropped, went silent, or the server was busy (5xx,
    /// 429): the session is likely still good.
    Dropped,
    /// 401 / 403: the credential may have changed.
    Rejected,
    /// No push on this server, or a stream that can't work (404, a reply
    /// that isn't a stream).
    Unavailable,
}

/// What to do about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PushResponse {
    /// Keep the session; open the stream again after `after`.
    Relisten { after: Duration },
    /// Reconnect the account (which asks for a credential if it's
    /// rejected); its new session listens again.
    Reconnect,
    /// Stop listening; refresh every `POLL_INTERVAL`, and try push again
    /// after `PUSH_REPROBE_AFTER`.
    Poll,
}

/// What a push stream ending calls for. `failures` counts the stream's
/// consecutive failures, this one included; a clean close resets it.
pub(crate) fn push_ended(ended: PushEnded, failures: u32) -> PushResponse {
    match ended {
        PushEnded::Closed => PushResponse::Relisten {
            after: RELISTEN_AFTER_CLOSE,
        },
        PushEnded::Dropped => PushResponse::Relisten {
            after: reconnect_delay(failures),
        },
        PushEnded::Rejected => PushResponse::Reconnect,
        PushEnded::Unavailable => PushResponse::Poll,
    }
}

#[cfg(test)]
#[path = "push_tests.rs"]
mod tests;
