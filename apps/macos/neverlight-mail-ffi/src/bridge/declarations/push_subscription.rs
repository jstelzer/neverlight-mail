//! Push to the iOS app through the APNs relay (#311): core's
//! `push_subscription`. Bridge code lives in `bridge/push_subscription.rs`.

use super::super::*;
use super::ffi::FfiError;

#[swift_bridge::bridge]
mod ffi_push_subscription {
    // Where this install's pushes go: its own id (the same in every
    // subscription it makes), the relay's endpoint for the device, and the
    // install's Web Push public key and auth secret, base64url.
    #[swift_bridge(swift_repr = "struct")]
    struct FfiPushTarget {
        device_client_id: String,
        url: String,
        p256dh: String,
        auth: String,
    }

    enum FfiSubscriptionState {
        // The one last verified, kept.
        Verified,
        // New: its verification code comes as a push; nothing else is
        // pushed until it's sent back (push_verify).
        AwaitsVerification,
    }

    #[swift_bridge(swift_repr = "struct")]
    struct FfiSubscribed {
        id: String,
        state: FfiSubscriptionState,
    }

    #[swift_bridge(already_declared)]
    enum FfiError {}

    extern "Rust" {
        #[swift_bridge(already_declared)]
        type FfiJmapSession;

        // Keep the subscription `verified` names if it's this install's, at
        // this endpoint; otherwise replace this install's with a new one
        // (pushed for new mail only). A server without push fails.
        async fn push_subscribe(
            self: &FfiJmapSession,
            target: FfiPushTarget,
            verified: Option<String>,
        ) -> Result<FfiSubscribed, FfiError>;
        // Send back the code the server pushed for subscription `id`.
        async fn push_verify(
            self: &FfiJmapSession,
            id: String,
            code: String,
        ) -> Result<(), FfiError>;
        // Destroy this install's subscriptions; returns how many.
        async fn push_unsubscribe(
            self: &FfiJmapSession,
            device_client_id: String,
        ) -> Result<u32, FfiError>;
    }
}

pub(in crate::bridge) use ffi_push_subscription::{
    FfiPushTarget, FfiSubscribed, FfiSubscriptionState,
};
