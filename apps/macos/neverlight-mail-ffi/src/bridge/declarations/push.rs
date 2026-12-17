//! Push's bridge (#17, #253, #254): one wait over every account's push
//! that returns as soon as one has something, and what Swift handled.
//! Bridge code lives in `bridge/push.rs`.

use super::super::*;
use super::ffi::FfiError;

#[swift_bridge::bridge]
mod ffi_push {
    // What a wait found.
    enum FfiPushKind {
        // Types changed (comma-joined): refresh.
        Changed,
        // The server refused the stream: reconnect the account.
        Reconnect,
        // No push here: poll, and wait again later (the wait watches again).
        Poll,
        // Nothing before the wait's timeout.
        Nothing,
    }

    // One account's unhandled push, up to `count`. Hand it back to the
    // waiter (`seen`) once handled; until then the next wait reports it
    // again, with anything newer.
    #[swift_bridge(swift_repr = "struct")]
    struct FfiPushChange {
        kind: FfiPushKind,
        account_id: String,
        types: String,
        count: u64,
        message: String,
    }

    extern "Rust" {
        #[swift_bridge(already_declared)]
        type FfiJmapSession;
    }

    #[swift_bridge(already_declared)]
    enum FfiError {}

    extern "Rust" {
        type FfiPushWaiter;

        // A waiter with no accounts; add each session's with `watch`.
        fn ffi_push_waiter() -> FfiPushWaiter;
        // Wait on this session's push too (and start it if it isn't running).
        fn watch(&self, session: &FfiJmapSession);
        // The first account with something unhandled, or Nothing after five
        // quiet minutes.
        async fn wait(&self) -> Result<FfiPushChange, FfiError>;
        // That account's push is handled up to `count` (from this waiter's
        // change; a newer one stays).
        fn seen(&self, account_id: String, count: u64);
    }

    extern "Rust" {
        // For the Swift boundary tests (fixtures.rs, #33).
        fn ffi_fixture_push_change() -> FfiPushChange;
    }
}

pub(in crate::bridge) use ffi_push::{FfiPushChange, FfiPushKind};
