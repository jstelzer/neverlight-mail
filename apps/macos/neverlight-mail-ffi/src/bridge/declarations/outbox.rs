//! The outbox's bridge (#11): queue a draft, drain the queue, list it, and
//! retry or unqueue a message. Bridge code lives in `bridge/outbox.rs`.

use super::super::*;
use super::ffi::FfiError;

#[swift_bridge::bridge]
mod ffi_outbox {
    // Where an outbox message stands.
    enum FfiSendState {
        // Waiting until next_attempt_at; last_error is the latest failure.
        Queued,
        // An app is sending it now: no Edit or Discard.
        Sending,
        // Refused for good: error says why; Retry sends it again.
        Failed,
    }

    // One outbox message. Times are milliseconds since the epoch;
    // next_attempt_at is set while Queued.
    #[swift_bridge(swift_repr = "struct")]
    struct FfiOutboxItem {
        draft_id: String,
        to: String,
        subject: String,
        queued_at: i64,
        state: FfiSendState,
        attempts: u32,
        next_attempt_at: Option<i64>,
        error: Option<String>,
    }

    // What a drain did: how many went out and failed, and when to drain
    // next (None: nothing waiting).
    #[swift_bridge(swift_repr = "struct")]
    struct FfiDrained {
        sent: u32,
        failed: u32,
        next_attempt_at: Option<i64>,
    }

    // What taking a message out of the outbox found.
    enum FfiUnqueued {
        // A draft again, to edit.
        Done,
        // Being sent right now: it stays.
        Sending,
        // Not in the outbox.
        NotQueued,
    }

    #[swift_bridge(already_declared)]
    enum FfiError {}

    extern "Rust" {
        #[swift_bridge(already_declared)]
        type FfiJmapSession;

        // Queue a saved draft for sending (refused if a recipient isn't an
        // address), then drain. Queue and retry return the outbox after:
        // Result<(), FfiError> is the main bridge's, and a second bridge
        // declaring it again redefines its C type.
        async fn queue_draft(
            self: &FfiJmapSession,
            draft_id: String,
        ) -> Result<FfiOutboxList, FfiError>;
        // Send this account's due messages.
        async fn drain_outbox(self: &FfiJmapSession) -> Result<FfiDrained, FfiError>;
        async fn retry_outbox(
            self: &FfiJmapSession,
            draft_id: String,
        ) -> Result<FfiOutboxList, FfiError>;
        async fn unqueue_outbox(
            self: &FfiJmapSession,
            draft_id: String,
        ) -> Result<FfiUnqueued, FfiError>;
        async fn outbox(self: &FfiJmapSession) -> Result<FfiOutboxList, FfiError>;
    }

    extern "Rust" {
        type FfiOutboxList;

        fn outbox_count(&self) -> usize;
        fn outbox_at(&self, index: usize) -> Option<FfiOutboxItem>;
    }

    // For the Swift boundary tests (fixtures.rs, #33).
    extern "Rust" {
        fn ffi_fixture_outbox() -> FfiOutboxList;
        fn ffi_fixture_echo_drained(value: FfiDrained) -> FfiDrained;
        fn ffi_fixture_echo_unqueued(value: FfiUnqueued) -> FfiUnqueued;
    }
}

pub(in crate::bridge) use ffi_outbox::{FfiDrained, FfiOutboxItem, FfiSendState, FfiUnqueued};
