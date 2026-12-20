//! Core's policy (#17) for Swift. The decisions are core's; this converts
//! the enums, and the refresh gate's times from Swift's monotonic seconds.

use std::time::{Duration, Instant};

use neverlight_mail_core::error::Recovery;
use neverlight_mail_core::policy::{
    self, Doing, Finish, MarkRead, REFRESH_STUCK_AFTER, ReadGuard, ReadTicket, RefreshDecision,
    RefreshGate, Response, RetryTicket, SyncRetry, Urgency,
};

use super::declarations::{
    FfiDoing, FfiFinish, FfiMarkRead, FfiRecovery, FfiRefreshDecision, FfiResponse, FfiRetry,
    FfiUrgency,
};

/// What a failure of kind `recovery` while `doing` calls for.
pub fn ffi_respond(recovery: FfiRecovery, doing: FfiDoing) -> FfiResponse {
    let recovery = match recovery {
        FfiRecovery::Reconnect => Recovery::Reconnect,
        FfiRecovery::RetryLater => Recovery::RetryLater,
        FfiRecovery::NeedsCredentials => Recovery::NeedsCredentials,
        FfiRecovery::Resync => Recovery::Resync,
        FfiRecovery::Permanent => Recovery::Permanent,
    };
    let doing = match doing {
        FfiDoing::Connect => Doing::Connect,
        FfiDoing::Sync => Doing::Sync,
        FfiDoing::Action => Doing::Action,
    };
    ffi_response(policy::respond(recovery, doing))
}

/// Core's response as Swift's.
pub(super) fn ffi_response(response: Response) -> FfiResponse {
    match response {
        Response::Reconnect => FfiResponse::Reconnect,
        Response::PromptCredentials => FfiResponse::PromptCredentials,
        Response::Resync => FfiResponse::Resync,
        Response::RetryLater => FfiResponse::RetryLater,
        Response::Report => FfiResponse::Report,
    }
}

fn core_mark_read(choice: FfiMarkRead) -> MarkRead {
    match choice {
        FfiMarkRead::Immediately => MarkRead::Immediately,
        FfiMarkRead::After2s => MarkRead::After2s,
        FfiMarkRead::After5s => MarkRead::After5s,
        FfiMarkRead::After10s => MarkRead::After10s,
        FfiMarkRead::Never => MarkRead::Never,
    }
}

fn ffi_mark_read(choice: MarkRead) -> FfiMarkRead {
    match choice {
        MarkRead::Immediately => FfiMarkRead::Immediately,
        MarkRead::After2s => FfiMarkRead::After2s,
        MarkRead::After5s => FfiMarkRead::After5s,
        MarkRead::After10s => FfiMarkRead::After10s,
        MarkRead::Never => FfiMarkRead::Never,
    }
}

/// How many mark-read choices there are (#325).
pub fn ffi_mark_read_count() -> u32 {
    MarkRead::ALL.len() as u32
}

/// The mark-read choice at `index`, in core's order; past the end, the last.
pub fn ffi_mark_read_at(index: u32) -> FfiMarkRead {
    let last = MarkRead::ALL.len() - 1;
    ffi_mark_read(MarkRead::ALL[(index as usize).min(last)])
}

pub fn ffi_mark_read_default() -> FfiMarkRead {
    ffi_mark_read(MarkRead::default())
}

pub fn ffi_mark_read_label(choice: FfiMarkRead) -> String {
    core_mark_read(choice).label().to_string()
}

pub fn ffi_mark_read_key(choice: FfiMarkRead) -> String {
    core_mark_read(choice).key().to_string()
}

pub fn ffi_mark_read_from_key(key: &str) -> FfiMarkRead {
    ffi_mark_read(MarkRead::from_key(key))
}

pub fn ffi_mark_read_delay_ms(choice: FfiMarkRead) -> Option<u64> {
    core_mark_read(choice).delay().map(|d| d.as_millis() as u64)
}

/// Without push, refresh this often.
pub fn ffi_poll_interval_secs() -> f64 {
    policy::POLL_INTERVAL.as_secs_f64()
}

/// While polling, try push again after this long.
pub fn ffi_push_reprobe_after_secs() -> f64 {
    policy::PUSH_REPROBE_AFTER.as_secs_f64()
}

/// Seconds to wait before reconnecting after `failures` consecutive failures.
pub fn ffi_reconnect_delay(failures: u32) -> u64 {
    policy::reconnect_delay(failures).as_secs()
}

/// Core's refresh gate for one Swift refresh lane.
pub struct FfiRefreshGate {
    gate: RefreshGate,
    /// Swift's seconds as Instants: the first time Swift passes, and the
    /// Instant it stands for.
    epoch: Option<(f64, Instant)>,
}

pub fn ffi_refresh_gate() -> FfiRefreshGate {
    FfiRefreshGate {
        gate: RefreshGate::new(),
        epoch: None,
    }
}

pub fn ffi_refresh_stuck_after_secs() -> f64 {
    REFRESH_STUCK_AFTER.as_secs_f64()
}

/// `now_secs` as an Instant, counted from `epoch` (earlier times clamp to it).
fn at(epoch: (f64, Instant), now_secs: f64) -> Instant {
    let (secs, instant) = epoch;
    instant + Duration::try_from_secs_f64(now_secs - secs).unwrap_or(Duration::ZERO)
}

impl FfiRefreshGate {
    fn instant(&mut self, now_secs: f64) -> Instant {
        at(
            *self.epoch.get_or_insert_with(|| (now_secs, Instant::now())),
            now_secs,
        )
    }

    pub fn request(&mut self, urgency: FfiUrgency, now_secs: f64) -> FfiRefreshDecision {
        let urgency = match urgency {
            FfiUrgency::Routine => Urgency::Routine,
            FfiUrgency::Forced => Urgency::Forced,
        };
        let now = self.instant(now_secs);
        match self.gate.request(urgency, now) {
            RefreshDecision::Start(ticket) => FfiRefreshDecision::Start {
                ticket: ticket.get(),
            },
            RefreshDecision::Queued => FfiRefreshDecision::Queued,
            RefreshDecision::Throttled { since_last } => FfiRefreshDecision::Throttled {
                since_last_ms: u64::try_from(since_last.as_millis()).unwrap_or(u64::MAX),
            },
            RefreshDecision::Restart { abandoned, ticket } => FfiRefreshDecision::Restart {
                abandoned: abandoned.get(),
                ticket: ticket.get(),
            },
        }
    }

    /// Only the running refresh's ticket ends it; any other is stale.
    pub fn finish(&mut self, ticket: u64) -> FfiFinish {
        let Some(running) = self.gate.running().filter(|t| t.get() == ticket) else {
            return FfiFinish::Stale;
        };
        match self.gate.finish(running) {
            Finish::Done => FfiFinish::Done,
            Finish::RunQueued => FfiFinish::RunQueued,
            Finish::Stale => FfiFinish::Stale,
        }
    }

    pub fn running(&self) -> Option<u64> {
        self.gate.running().map(|t| t.get())
    }

    pub fn is_queued(&self) -> bool {
        self.gate.is_queued()
    }

    pub fn is_stuck(&self, now_secs: f64) -> bool {
        self.epoch
            .is_some_and(|epoch| self.gate.is_stuck(at(epoch, now_secs)))
    }

    pub fn reset(&mut self) {
        self.gate.reset();
    }
}

/// Core's sync retries (#146) for one Swift account.
pub struct FfiSyncRetry {
    retry: SyncRetry,
    /// The last retry scheduled: only it can still be due.
    last: Option<RetryTicket>,
}

pub fn ffi_sync_retry() -> FfiSyncRetry {
    FfiSyncRetry {
        retry: SyncRetry::new(),
        last: None,
    }
}

impl FfiSyncRetry {
    /// A sync failed with RetryLater: wait `after_secs`, then ask `due`.
    pub fn failed(&mut self) -> FfiRetry {
        let retry = self.retry.failed();
        self.last = Some(retry.ticket);
        FfiRetry {
            after_secs: retry.after.as_secs_f64(),
            ticket: retry.ticket.get(),
        }
    }

    pub fn succeeded(&mut self) {
        self.retry.succeeded();
    }

    /// Whether the retry `ticket` stands for should still run.
    pub fn due(&self, ticket: u64) -> bool {
        self.last
            .filter(|t| t.get() == ticket)
            .is_some_and(|t| self.retry.due(t))
    }
}

/// One list read while the app changes it (#256): core's `ReadGuard`.
pub struct FfiReadGuard {
    guard: ReadGuard,
}

pub fn ffi_read_guard() -> FfiReadGuard {
    FfiReadGuard {
        guard: ReadGuard::new(),
    }
}

impl FfiReadGuard {
    /// A read is being sent: its ticket.
    pub fn reading(&self) -> u64 {
        self.guard.reading().get()
    }

    /// A change was applied to the list.
    pub fn changed(&mut self) {
        self.guard.changed();
    }

    /// Whether the read `ticket` stands for may replace the list.
    pub fn current(&self, ticket: u64) -> bool {
        self.guard.current(ReadTicket::from_number(ticket))
    }
}

#[cfg(test)]
#[path = "policy_tests.rs"]
mod tests;
