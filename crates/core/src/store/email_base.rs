//! Saves read against the cache's Email state (#269, `tla/Sync.tla`).
//!
//! A sync's batch, a thread page and a conversation are each the server's
//! answer to a request sent when the cache had some Email state. If another
//! save moved that state before this one lands, its emails may be older
//! than the cache's, and writing them would leave the state vouching for a
//! change the cache no longer holds: the next sync would start past it.
//! So each is written only if the state is still the one it was based on.

use rusqlite::Connection;

use super::error::CacheError;
use super::folder_queries::do_get_state;

/// The cache's Email state when a request was sent: `None` before any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EmailBase(pub(crate) Option<String>);

/// What a save read against an [`EmailBase`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Saved {
    Written,
    /// The Email state moved since the request: nothing was written.
    Stale,
}

/// Whether the cache's Email state is still `base`. Call it inside the
/// transaction that writes, so nothing moves it in between.
pub(super) fn still_at(
    conn: &Connection,
    account_id: &str,
    base: &EmailBase,
) -> Result<bool, CacheError> {
    Ok(do_get_state(conn, account_id, "Email")? == base.0)
}

#[cfg(test)]
impl EmailBase {
    /// The account's Email state now: a save based on it is written.
    pub(crate) fn current(conn: &Connection, account_id: &str) -> Self {
        Self(do_get_state(conn, account_id, "Email").expect("Email state"))
    }
}
