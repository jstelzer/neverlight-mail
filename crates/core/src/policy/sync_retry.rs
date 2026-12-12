//! Retrying a sync that failed with `Response::RetryLater` (#146).
//!
//! Without push, the next poll retries it a minute later. With push, the
//! next refresh may be hours away on a quiet mailbox, leaving the failure
//! on screen and the cache stale. So the frontend keeps one `SyncRetry` per
//! account: a failure gives a delay and a ticket; when the delay passes it
//! asks `due(ticket)` and, if so, sends a `Routine` refresh through the
//! account's `RefreshGate`, which throttles and coalesces it like any
//! other. A refresh that came first (a push change, the user) makes it
//! moot: any sync since, good or bad, makes the ticket stale.
//!
//! `Report` failures are never retried: only `RetryLater` comes here.

use std::time::Duration;

use super::reconnect_delay;

/// One account's sync retries.
#[derive(Debug, Default)]
pub struct SyncRetry {
    /// Consecutive failures since the last sync that worked.
    failures: u32,
    /// Bumped by every failure and success; a ticket from before is stale.
    generation: u64,
}

/// A scheduled retry, to be checked with [`SyncRetry::due`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryTicket(u64);

impl RetryTicket {
    /// For frontends that carry it as a number (FFI).
    pub fn get(self) -> u64 {
        self.0
    }
}

/// What a failed sync schedules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retry {
    /// Wait this long, then ask `due(ticket)`.
    pub after: Duration,
    pub ticket: RetryTicket,
}

impl SyncRetry {
    pub fn new() -> Self {
        Self::default()
    }

    /// A sync failed with `Response::RetryLater`: when to try again. The
    /// wait backs off like a reconnect's (5 s, 15 s, 30 s, then a minute).
    pub fn failed(&mut self) -> Retry {
        self.failures = self.failures.saturating_add(1);
        self.generation += 1;
        Retry {
            after: reconnect_delay(self.failures),
            ticket: RetryTicket(self.generation),
        }
    }

    /// A sync worked: the backoff starts over, and a scheduled retry is moot.
    pub fn succeeded(&mut self) {
        self.failures = 0;
        self.generation += 1;
    }

    /// Whether the retry `ticket` stands for should still run: nothing has
    /// synced, or failed again, since it was scheduled.
    pub fn due(&self, ticket: RetryTicket) -> bool {
        ticket.0 == self.generation
    }

    /// Consecutive failures since the last sync that worked.
    pub fn failures(&self) -> u32 {
        self.failures
    }
}

#[cfg(test)]
#[path = "sync_retry_tests.rs"]
mod tests;
