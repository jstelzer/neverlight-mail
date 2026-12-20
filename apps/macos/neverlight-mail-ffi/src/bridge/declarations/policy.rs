//! Core's synchronous decisions for Swift: what a failure calls for, how
//! long to wait before reconnecting, and the refresh gate (#17,
//! `bridge/policy.rs`); and what a mailbox's rights refuse (#103,
//! `bridge/types.rs`).

use super::super::*;

#[swift_bridge::bridge]
mod ffi_policy {
    // What kind of failure it was: core's Recovery. Swift reads it off the
    // FfiError case (FfiError.recovery).
    enum FfiRecovery {
        Reconnect,
        RetryLater,
        NeedsCredentials,
        Resync,
        Permanent,
    }

    // What was being done when it failed.
    enum FfiDoing {
        Connect,
        Sync,
        Action,
    }

    // What to do about it.
    enum FfiResponse {
        // Drop the session, count the failure, reconnect after the delay.
        Reconnect,
        // Stop retrying; ask for a new credential.
        PromptCredentials,
        // Refresh the account from the server.
        Resync,
        // Keep the session; the next refresh tries again.
        RetryLater,
        // Keep the session; show it.
        Report,
    }

    // Why a refresh is asked for: Routine is throttled, Forced never.
    enum FfiUrgency {
        Routine,
        Forced,
    }

    // What to do with a refresh request (core's RefreshDecision).
    enum FfiRefreshDecision {
        Start { ticket: u64 },
        // One is running; another runs when it finishes.
        Queued,
        Throttled { since_last_ms: u64 },
        // The running one is stuck: drop its results and run this one.
        Restart { abandoned: u64, ticket: u64 },
    }

    // What a finished refresh leaves to do.
    enum FfiFinish {
        Done,
        // Refresh again (forced): a request came in while it ran.
        RunQueued,
        // Not the running refresh: ignore it.
        Stale,
    }

    // One refresh lane. Times are monotonic seconds (systemUptime).
    extern "Rust" {
        type FfiRefreshGate;

        fn ffi_refresh_gate() -> FfiRefreshGate;
        // How long a refresh runs before it's stuck.
        fn ffi_refresh_stuck_after_secs() -> f64;
        fn request(&mut self, urgency: FfiUrgency, now_secs: f64) -> FfiRefreshDecision;
        fn finish(&mut self, ticket: u64) -> FfiFinish;
        fn running(&self) -> Option<u64>;
        fn is_queued(&self) -> bool;
        fn is_stuck(&self, now_secs: f64) -> bool;
        fn reset(&mut self);
    }

    // A failed sync's retry (core SyncRetry, #146): wait after_secs, then
    // ask due(ticket).
    #[swift_bridge(swift_repr = "struct")]
    struct FfiRetry {
        after_secs: f64,
        ticket: u64,
    }
    // One account's sync retries.
    extern "Rust" {
        type FfiSyncRetry;
        fn ffi_sync_retry() -> FfiSyncRetry;
        fn failed(&mut self) -> FfiRetry;
        fn succeeded(&mut self);
        fn due(&self, ticket: u64) -> bool;
    }
    extern "Rust" {
        // One list read while the app changes it (#256), core's ReadGuard:
        // a ticket when a read is sent, each change applied marked, and the
        // read's answer applied only if current.
        type FfiReadGuard;
        fn ffi_read_guard() -> FfiReadGuard;
        fn reading(&self) -> u64;
        fn changed(&mut self);
        fn current(&self, ticket: u64) -> bool;
    }
    extern "Rust" {
        fn ffi_respond(recovery: FfiRecovery, doing: FfiDoing) -> FfiResponse;
        // Seconds to wait after `failures` consecutive failures, counting
        // the one just seen.
        fn ffi_reconnect_delay(failures: u32) -> u64;
        // Without push: refresh this often (routine), and try push again
        // after this long.
        fn ffi_poll_interval_secs() -> f64;
        fn ffi_push_reprobe_after_secs() -> f64;
    }

    // When an opened conversation is marked read (#325, core MarkRead). The
    // choice is the app's own (UserDefaults, by its key); the choices, the
    // default, the labels and the delays are core's.
    enum FfiMarkRead {
        Immediately,
        After2s,
        After5s,
        After10s,
        Never,
    }
    extern "Rust" {
        // Every choice in order: index 0 to ffi_mark_read_count() - 1.
        fn ffi_mark_read_count() -> u32;
        fn ffi_mark_read_at(index: u32) -> FfiMarkRead;
        fn ffi_mark_read_default() -> FfiMarkRead;
        fn ffi_mark_read_label(choice: FfiMarkRead) -> String;
        // What's stored; an unknown key reads as the default.
        fn ffi_mark_read_key(choice: FfiMarkRead) -> String;
        fn ffi_mark_read_from_key(key: &str) -> FfiMarkRead;
        // How long to wait in milliseconds; none for Never.
        fn ffi_mark_read_delay_ms(choice: FfiMarkRead) -> Option<u64>;
    }

    extern "Rust" {
        fn ffi_all_rights() -> u16;
        fn ffi_flag_refusal(rights: u16, mailbox: String, flag: String) -> Option<String>;
        fn ffi_move_refusal(
            from_rights: u16,
            from_mailbox: String,
            to_rights: u16,
            to_mailbox: String,
        ) -> Option<String>;
    }
}

pub(in crate::bridge) use ffi_policy::{
    FfiDoing, FfiFinish, FfiMarkRead, FfiRecovery, FfiRefreshDecision, FfiResponse, FfiRetry,
    FfiUrgency,
};
