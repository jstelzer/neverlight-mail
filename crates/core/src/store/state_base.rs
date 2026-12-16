//! Saves read against one of the cache's state tokens (#269, #271;
//! `tla/Sync.tla`, `tla/Mailboxes.tla`).
//!
//! Each save of server data is the answer to a request sent when the cache
//! had some state for that data's type (`Email`, `Mailbox`). If another
//! save moved that state before this one lands, its data may be older than
//! the cache's, and writing it would leave the state vouching for a change
//! the cache no longer holds: the next sync would start past it. So each is
//! written only if the state is still the one it was based on:
//!
//! - `Email`: a delta batch, a thread page, a conversation;
//! - `Mailbox`: a folder listing (full or delta) and a delta that found
//!   nothing.

use rusqlite::Connection;

use super::error::CacheError;
use super::folder_queries::do_get_state;

/// The cache's state for a type when a request was sent: `None` before any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StateBase(pub(crate) Option<String>);

/// What a save read against a [`StateBase`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Saved {
    Written,
    /// The state moved since the request: nothing was written.
    Stale,
}

/// Whether the cache's `resource` state is still `base`. Call it inside the
/// transaction that writes, so nothing moves it in between.
pub(super) fn still_at(
    conn: &Connection,
    account_id: &str,
    resource: &str,
    base: &StateBase,
) -> Result<bool, CacheError> {
    Ok(do_get_state(conn, account_id, resource)? == base.0)
}

#[cfg(test)]
impl StateBase {
    /// The account's `resource` state now: a save based on it is written.
    pub(crate) fn current(conn: &Connection, account_id: &str, resource: &str) -> Self {
        Self(do_get_state(conn, account_id, resource).expect("state"))
    }
}
