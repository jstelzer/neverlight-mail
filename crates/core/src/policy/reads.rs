//! A list read from the server while the app changes it (#256).
//!
//! A refresh reads a whole list (masked addresses, say) while the user can
//! change one of its entries. The read and the change race: if the read was
//! sent before the change landed, its answer can come back after, and
//! replacing the list with it undoes the change on screen and in the cache
//! until the next read. So the frontend keeps one `ReadGuard` per list: it
//! takes a ticket when it sends a read, marks every change it applies, and
//! applies the read's answer (and caches it) only if `current(ticket)`.
//! A stale answer is dropped: the list as changed is newer, and the next
//! read brings whatever else changed on the server.

/// One list's reads and changes.
#[derive(Debug, Default)]
pub struct ReadGuard {
    /// Bumped by every change applied; a read sent before one is stale.
    changes: u64,
}

/// A read sent, to be checked with [`ReadGuard::current`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadTicket(u64);

impl ReadTicket {
    /// For frontends that carry it as a number (FFI).
    pub fn get(self) -> u64 {
        self.0
    }

    /// Back from that number.
    pub fn from_number(number: u64) -> Self {
        Self(number)
    }
}

impl ReadGuard {
    pub fn new() -> Self {
        Self::default()
    }

    /// A read is being sent.
    pub fn reading(&self) -> ReadTicket {
        ReadTicket(self.changes)
    }

    /// A change was applied to the list.
    pub fn changed(&mut self) {
        self.changes += 1;
    }

    /// Whether the answer to the read `ticket` stands for may replace the
    /// list: no change was applied since it was sent.
    pub fn current(&self, ticket: ReadTicket) -> bool {
        ticket.0 == self.changes
    }
}

#[cfg(test)]
#[path = "reads_tests.rs"]
mod tests;
