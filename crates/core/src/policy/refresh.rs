//! One refresh lane's gate (#17): whether a refresh starts, waits its turn,
//! or is too soon; and when a running one counts as stuck.
//!
//! A frontend keeps one gate per lane and does the work itself. It asks
//! `request` before starting and calls `finish` with the ticket when the
//! refresh ends, however it ends. A watchdog is a forced request at
//! `stuck_at`: the gate abandons the stuck refresh and starts another, and
//! that refresh's late `finish` is `Stale`.

use std::time::{Duration, Instant};

/// A refresh that runs longer than this is stuck. Every API request fails
/// by itself after 60 s (the client's timeout), so a refresh that is only
/// slow ends well before this: the gate catches one whose end never arrives.
pub const REFRESH_STUCK_AFTER: Duration = Duration::from_secs(90);

/// Routine refreshes closer together than this are dropped.
pub(crate) const REFRESH_MIN_INTERVAL: Duration = Duration::from_millis(1500);

/// Why a refresh is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Urgency {
    /// A timer or a passing reason: throttled.
    Routine,
    /// The user, a push change, or a watchdog: never throttled.
    Forced,
}

/// One refresh run. `finish` takes it back, so a run the gate abandoned
/// can't end the one that replaced it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RefreshTicket(u64);

impl RefreshTicket {
    /// For frontends that carry it as a number (stale-result epochs, FFI).
    pub fn get(self) -> u64 {
        self.0
    }
}

/// What to do with a refresh request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshDecision {
    /// Start one now.
    Start(RefreshTicket),
    /// One is running; another runs when it finishes (`Finish::RunQueued`).
    Queued,
    /// Too soon after the last start; nothing to do.
    Throttled { since_last: Duration },
    /// The running one is stuck: drop it (its results are stale) and start
    /// this one.
    Restart {
        abandoned: RefreshTicket,
        ticket: RefreshTicket,
    },
}

/// What a finished refresh leaves to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finish {
    /// Nothing.
    Done,
    /// A request came in while it ran: refresh again (forced).
    RunQueued,
    /// Not the running refresh (abandoned, or already finished): ignore it.
    Stale,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lane {
    Idle,
    Running {
        ticket: RefreshTicket,
        started: Instant,
        queued: Queued,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Queued {
    No,
    Yes,
}

/// One refresh lane. See the module docs.
#[derive(Debug, Clone)]
pub struct RefreshGate {
    lane: Lane,
    last_started: Option<Instant>,
    next_ticket: u64,
}

impl Default for RefreshGate {
    fn default() -> Self {
        Self::new()
    }
}

impl RefreshGate {
    pub fn new() -> Self {
        Self {
            lane: Lane::Idle,
            last_started: None,
            next_ticket: 1,
        }
    }

    /// Ask to refresh at `now`.
    pub fn request(&mut self, urgency: Urgency, now: Instant) -> RefreshDecision {
        match self.lane {
            Lane::Running {
                ticket, started, ..
            } if now.saturating_duration_since(started) >= REFRESH_STUCK_AFTER => {
                RefreshDecision::Restart {
                    abandoned: ticket,
                    ticket: self.start(now),
                }
            }
            Lane::Running {
                ticket, started, ..
            } => {
                self.lane = Lane::Running {
                    ticket,
                    started,
                    queued: Queued::Yes,
                };
                RefreshDecision::Queued
            }
            Lane::Idle => {
                if urgency == Urgency::Routine
                    && let Some(last) = self.last_started
                {
                    let since_last = now.saturating_duration_since(last);
                    if since_last < REFRESH_MIN_INTERVAL {
                        return RefreshDecision::Throttled { since_last };
                    }
                }
                RefreshDecision::Start(self.start(now))
            }
        }
    }

    /// The refresh `ticket` ended, whether it worked or not.
    pub fn finish(&mut self, ticket: RefreshTicket) -> Finish {
        match self.lane {
            Lane::Running {
                ticket: running,
                queued,
                ..
            } if running == ticket => {
                self.lane = Lane::Idle;
                match queued {
                    Queued::No => Finish::Done,
                    Queued::Yes => Finish::RunQueued,
                }
            }
            Lane::Running { .. } | Lane::Idle => Finish::Stale,
        }
    }

    /// The running refresh, if any.
    pub fn running(&self) -> Option<RefreshTicket> {
        match self.lane {
            Lane::Running { ticket, .. } => Some(ticket),
            Lane::Idle => None,
        }
    }

    /// Whether a request is waiting for the running refresh.
    pub fn is_queued(&self) -> bool {
        matches!(
            self.lane,
            Lane::Running {
                queued: Queued::Yes,
                ..
            }
        )
    }

    /// When the running refresh becomes stuck: a watchdog requests (forced)
    /// then. `None` while idle.
    pub fn stuck_at(&self) -> Option<Instant> {
        match self.lane {
            Lane::Running { started, .. } => Some(started + REFRESH_STUCK_AFTER),
            Lane::Idle => None,
        }
    }

    /// Whether the running refresh is stuck at `now`.
    pub fn is_stuck(&self, now: Instant) -> bool {
        self.stuck_at().is_some_and(|at| now >= at)
    }

    /// Forget everything (accounts reloaded, app reset). A running
    /// refresh's `finish` is then `Stale`.
    pub fn reset(&mut self) {
        self.lane = Lane::Idle;
        self.last_started = None;
    }

    fn start(&mut self, now: Instant) -> RefreshTicket {
        let ticket = RefreshTicket(self.next_ticket);
        self.next_ticket = self.next_ticket.wrapping_add(1);
        self.lane = Lane::Running {
            ticket,
            started: now,
            queued: Queued::No,
        };
        self.last_started = Some(now);
        ticket
    }
}

#[cfg(test)]
#[path = "refresh_tests.rs"]
mod tests;
