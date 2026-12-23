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
//! - `Email`: a delta batch, a thread page, a conversation, and the removal
//!   of an email this client moved (#305, `tla/Moves.tla`);
//! - `Mailbox`: a folder listing (full or delta) and a delta that found
//!   nothing;
//! - `ContactCard`, per address book account (`check_book`, #295,
//!   `tla/Contacts.tla`): a full fetch or a page of changes.
//!
//! The check is a type (#279): [`check`] gives a [`Current`], borrowed from
//! the transaction it checked, and every write of server data or of a state
//! token takes one. A write that skips the check doesn't compile, and `just
//! check-architecture` refuses that SQL in the store outside a function
//! taking a `Current`. The only unchecked writes are the test-only saves.

use rusqlite::Transaction;

use super::error::{CacheError, sqlite};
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

/// Proof that the cache's `resource` state was still a save's base when
/// checked, in the transaction it borrows: writes made through it land
/// before anything can move that state.
pub(super) struct Current<'t> {
    tx: &'t Transaction<'t>,
    resource: &'t str,
}

impl<'t> Current<'t> {
    /// The checked transaction, to write in.
    pub(super) fn tx(&self) -> &'t Transaction<'t> {
        self.tx
    }

    /// No check: for the test-only saves that fill a cache directly.
    #[cfg(any(test, feature = "server-tests"))]
    pub(super) fn unchecked(tx: &'t Transaction<'t>, resource: &'t str) -> Self {
        Self { tx, resource }
    }
}

/// Inside the transaction that writes: a [`Current`] if the cache's
/// `resource` state is still `base`, else `None` (the save is stale).
pub(super) fn check<'t>(
    tx: &'t Transaction<'t>,
    account_id: &str,
    resource: &'t str,
    base: &StateBase,
) -> Result<Option<Current<'t>>, CacheError> {
    let at_base = do_get_state(tx, account_id, resource)? == base.0;
    Ok(at_base.then_some(Current { tx, resource }))
}

/// Inside the transaction that writes: a [`Current`] if address book
/// account `book`'s `ContactCard` state (`contact_books`, #295) is still
/// `base`, else `None` (the save is stale).
pub(super) fn check_book<'t>(
    tx: &'t Transaction<'t>,
    account_id: &str,
    book: &str,
    base: &StateBase,
) -> Result<Option<Current<'t>>, CacheError> {
    let at_base = super::contacts::do_state(tx, account_id, book)? == base.0;
    Ok(at_base.then_some(Current {
        tx,
        resource: "ContactCard",
    }))
}

/// Set the checked type's state.
pub(super) fn set_state(
    current: &Current<'_>,
    account_id: &str,
    state: &str,
) -> Result<(), CacheError> {
    current
        .tx
        .execute(
            "INSERT INTO sync_state (account_id, resource, state) VALUES (?1, ?2, ?3)
             ON CONFLICT(account_id, resource) DO UPDATE SET state = excluded.state",
            rusqlite::params![account_id, current.resource, state],
        )
        .map_err(sqlite("set_state error"))?;
    Ok(())
}

/// Set the checked type's state if it has none (a page's seed, #269).
pub(super) fn seed_state(
    current: &Current<'_>,
    account_id: &str,
    state: &str,
) -> Result<(), CacheError> {
    current
        .tx
        .execute(
            "INSERT OR IGNORE INTO sync_state (account_id, resource, state) VALUES (?1, ?2, ?3)",
            rusqlite::params![account_id, current.resource, state],
        )
        .map_err(sqlite("seed state error"))?;
    Ok(())
}

#[cfg(test)]
impl StateBase {
    /// The account's `resource` state now: a save based on it is written.
    pub(crate) fn current(conn: &rusqlite::Connection, account_id: &str, resource: &str) -> Self {
        Self(do_get_state(conn, account_id, resource).expect("state"))
    }
}
