import Foundation

// Generated swift-bridge wrapper classes are pointer-backed FFI handles.
// We explicitly treat them as sendable across callback boundaries.
extension FfiJmapSession: @unchecked Sendable {}
// Its methods lock on the Rust side.
extension FfiPushWaiter: @unchecked Sendable {}
extension FfiFolderList: @unchecked Sendable {}
extension FfiMessageList: @unchecked Sendable {}
extension FfiThreadList: @unchecked Sendable {}
extension FfiBodyResult: @unchecked Sendable {}
extension FfiResumedDraft: @unchecked Sendable {}
extension FfiOutboxList: @unchecked Sendable {}
extension FfiSenders: @unchecked Sendable {}
extension FfiVacation: @unchecked Sendable {}
extension FfiMaskedList: @unchecked Sendable {}
extension FfiContactList: @unchecked Sendable {}
extension FfiSubscriptionList: @unchecked Sendable {}
extension FfiOriginal: @unchecked Sendable {}
extension FfiVerifiedAccount: @unchecked Sendable {}
extension FfiVerifiedReauth: @unchecked Sendable {}
extension FfiSearch: @unchecked Sendable {}
// Read only on the Rust side (#339).
extension FfiRules: @unchecked Sendable {}
// Made, filled and handed to one save by one task; never shared.
extension FfiRuleSetBuilder: @unchecked Sendable {}

// Transparent structs containing RustString (a class) need explicit Sendable
// so they can cross async boundaries in generated swift-bridge wrappers.
extension FfiOAuthStartResult: @unchecked Sendable {}
extension FfiTokenResult: @unchecked Sendable {}
extension FfiOAuthGrant: @unchecked Sendable {}
extension FfiOAuthCallback: @unchecked Sendable {}
extension FfiVacationForm: @unchecked Sendable {}
extension FfiFolderChange: @unchecked Sendable {}
extension FfiMaskedEmail: @unchecked Sendable {}
extension FfiMaskedPurpose: @unchecked Sendable {}
extension FfiPushChange: @unchecked Sendable {}
extension FfiContact: @unchecked Sendable {}
extension FfiDraft: @unchecked Sendable {}
extension FfiPushTarget: @unchecked Sendable {}
extension FfiSubscribed: @unchecked Sendable {}
extension FfiUnsubscribed: @unchecked Sendable {}
extension FfiPushAccess: @unchecked Sendable {}

// Shared enums are plain values, but the generated type doesn't declare it.
extension FfiBackfillStep: @unchecked Sendable {}
extension FfiIssuerParameter: @unchecked Sendable {}
extension FfiError: @unchecked Sendable {}
extension FfiSubscriptionState: @unchecked Sendable {}
extension FfiRecovery: @unchecked Sendable {}
extension FfiDoing: @unchecked Sendable {}
extension FfiResponse: @unchecked Sendable {}
extension FfiUrgency: @unchecked Sendable {}
extension FfiRefreshDecision: @unchecked Sendable {}
extension FfiFinish: @unchecked Sendable {}
extension FfiDiscarded: @unchecked Sendable {}
extension FfiOutboxItem: @unchecked Sendable {}
extension FfiDrained: @unchecked Sendable {}
extension FfiUnqueued: @unchecked Sendable {}
extension FfiAutoReply: @unchecked Sendable {}
extension FfiMaskedAccess: @unchecked Sendable {}
extension FfiRemoval: @unchecked Sendable {}
extension FfiMaskedState: @unchecked Sendable {}
extension FfiContactsSync: @unchecked Sendable {}
extension FfiSearchOrder: @unchecked Sendable {}
extension FfiMarkRead: @unchecked Sendable {}
extension FfiServerState: @unchecked Sendable {}

// Every bridge call throws FfiError. Its text is the description, so
// errorMessage() and localizedDescription show it; decide from the case.
extension FfiError: LocalizedError {
    public var errorDescription: String? {
        switch self {
        case .NeedsSetup:
            return "Account setup required"
        case .TokenNeeded(_, let username, _):
            return "Token required for \(username.toString())"
        case .OAuthReauth:
            return "Sign in again to continue"
        case .ConfirmMailbox(_, _, let question):
            return question.toString()
        case .Reconnect(let message), .RetryLater(let message), .Resync(let message),
            .Failed(let message), .NeedsCredentials(let message):
            return message.toString()
        }
    }
}

extension FfiError {
    /// What kind of failure this is, for core's policy (ffi_respond, #17).
    var recovery: FfiRecovery {
        switch self {
        case .NeedsSetup, .TokenNeeded, .OAuthReauth, .NeedsCredentials, .ConfirmMailbox:
            return .NeedsCredentials
        case .Reconnect:
            return .Reconnect
        case .RetryLater:
            return .RetryLater
        case .Resync:
            return .Resync
        case .Failed:
            return .Permanent
        }
    }
}
