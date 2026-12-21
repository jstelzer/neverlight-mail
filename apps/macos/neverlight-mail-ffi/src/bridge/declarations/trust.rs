//! Trusted senders' bridge (#215): core's `trust`. Swift keeps each
//! account's list as core's string (`encode`) in UserDefaults and passes it
//! in; core matches, edits and decides. Bridge code lives in `bridge/trust.rs`.

use super::super::*;

#[swift_bridge::bridge]
mod ffi_trust {
    enum FfiTrustLevel {
        NotTrusted,
        // The original, nothing reaching the network.
        Original,
        // The original and its remote content.
        OriginalAndRemote,
    }

    // What a fetched original from a trusted sender shows.
    enum FfiTrustDecision {
        // The list doesn't trust its sender.
        NotTrusted,
        ShowOriginal,
        ShowWithRemote,
        // The usual text; `why` for the banner.
        Ask { why: String },
    }

    extern "Rust" {
        // The level `list` gives a message from `from` (its display form).
        fn ffi_trust_level(list: String, from: String) -> FfiTrustLevel;
        // `list` with `address` at `level` (NotTrusted: removed).
        fn ffi_trust_set(list: String, address: String, level: FfiTrustLevel) -> String;
        // The trusted addresses, sorted.
        fn ffi_trust_addresses(list: String) -> Vec<String>;
        // The one address a From display names, lowercased; None for none or several.
        fn ffi_sender_of(from: String) -> Option<String>;
    }

    extern "Rust" {
        #[swift_bridge(already_declared)]
        type FfiOriginal;

        // Core's decision for this original against `list`.
        fn trust_decision(self: &FfiOriginal, list: String) -> FfiTrustDecision;
    }
}

pub(in crate::bridge) use ffi_trust::{FfiTrustDecision, FfiTrustLevel};
