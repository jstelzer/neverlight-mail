//! What a failure calls for, given what was being done.
//!
//! [`Recovery`] says what kind of failure it was; the right response also
//! depends on what failed. A server asking us to wait while connecting means
//! back off and reconnect; during a sync it means keep the connection and
//! try again shortly (`SyncRetry`); during an action it means say so (the action was
//! rolled back). Before #17 each frontend decided this its own way, and they
//! had drifted: one dropped the connection on any sync failure, another on
//! any fetch failure, and none stopped retrying a rejected credential.

use crate::engine::error::Recovery;

/// What was being done when it failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doing {
    /// Opening (or reopening) the account's session.
    Connect,
    /// Syncing: folders, the thread list, a conversation, search.
    Sync,
    /// A user action: flag, move, delete, send, save.
    Action,
}

/// What the frontend does about a failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Response {
    /// Drop the session (if any), count the failure, and reconnect after
    /// [`reconnect_delay`](super::reconnect_delay).
    Reconnect,
    /// The credential was rejected: stop retrying and ask for a new one.
    PromptCredentials,
    /// Local state is stale: refresh the account from the server.
    Resync,
    /// Keep the session and show the failure; try again after the
    /// account's [`SyncRetry`](super::SyncRetry) delay (#146), unless a
    /// refresh gets there first.
    RetryLater,
    /// Keep the session and show the failure; trying again won't help.
    Report,
}

/// The response to a failure of kind `recovery` while `doing`.
pub fn respond(recovery: Recovery, doing: Doing) -> Response {
    match (recovery, doing) {
        (Recovery::NeedsCredentials, _) => Response::PromptCredentials,
        (Recovery::Reconnect, _) => Response::Reconnect,
        // Connecting: there's no session to keep, so waiting is reconnecting
        // later; stale state can't arise before there is any.
        (Recovery::RetryLater | Recovery::Resync, Doing::Connect) => Response::Reconnect,
        (Recovery::RetryLater, Doing::Sync) => Response::RetryLater,
        // The action was rolled back; the user decides whether to repeat it.
        (Recovery::RetryLater, Doing::Action) => Response::Report,
        (Recovery::Resync, Doing::Sync | Doing::Action) => Response::Resync,
        // A session that can't be used (no mail capability, a malformed
        // session object) won't fix itself: stop, and say why.
        (Recovery::Permanent, _) => Response::Report,
    }
}

#[cfg(test)]
#[path = "failure_tests.rs"]
mod tests;
