//! Core's policy (#17) for Swift. The decisions are core's; this only
//! converts the enums.

use neverlight_mail_core::error::Recovery;
use neverlight_mail_core::policy::{self, Doing, Response};

use super::declarations::{FfiDoing, FfiRecovery, FfiResponse};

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
    match policy::respond(recovery, doing) {
        Response::Reconnect => FfiResponse::Reconnect,
        Response::PromptCredentials => FfiResponse::PromptCredentials,
        Response::Resync => FfiResponse::Resync,
        Response::RetryLater => FfiResponse::RetryLater,
        Response::Report => FfiResponse::Report,
    }
}

/// Seconds to wait before reconnecting after `failures` consecutive failures.
pub fn ffi_reconnect_delay(failures: u32) -> u64 {
    policy::reconnect_delay(failures).as_secs()
}
