//! Core's synchronous decisions for Swift: what a failure calls for and how
//! long to wait before reconnecting (#17, `bridge/policy.rs`), and what a
//! mailbox's rights refuse (#103, `bridge/types.rs`).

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

    extern "Rust" {
        fn ffi_respond(recovery: FfiRecovery, doing: FfiDoing) -> FfiResponse;
        // Seconds to wait after `failures` consecutive failures, counting
        // the one just seen.
        fn ffi_reconnect_delay(failures: u32) -> u64;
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

pub(in crate::bridge) use ffi_policy::{FfiDoing, FfiRecovery, FfiResponse};
