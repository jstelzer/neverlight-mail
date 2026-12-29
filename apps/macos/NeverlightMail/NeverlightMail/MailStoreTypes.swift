import Foundation

func storeErrorMessage(_ error: any Error) -> String {
    if let rs = error as? RustString {
        return rs.toString()
    }
    return error.localizedDescription
}

enum MailStoreError: LocalizedError, Sendable {
    case noSession
    case accountSessionMissing(String)
    case permanentDeleteUnsupported
    /// More than one account holds sorting rules (#339): these app account ids.
    case severalRuleHomes([String])

    var errorDescription: String? {
        switch self {
        case .noSession:
            return "No active mail session"
        case .accountSessionMissing(let accountId):
            return "No active mail session for account \(accountId)"
        case .permanentDeleteUnsupported:
            return "Already in Trash: permanent delete isn't supported yet"
        case .severalRuleHomes:
            return "More than one account holds sorting rules"
        }
    }
}

struct MailStoreConnectResult: Sendable {
    let accounts: [AccountInfo]
    let foldersByAccount: [String: [FolderInfo]]
    let selectedFolder: FolderInfo?
    let errors: [AccountConnectFailure]
}

/// One account that didn't connect: what to show, and the bridge's error
/// when it gave one (a rejected credential prompts from its case).
struct AccountConnectFailure: Sendable {
    let message: String
    let error: FfiError?
}

struct MailStoreAttachmentPayload: Sendable {
    let id: Int
    let filename: String
    let mimeType: String
    let dataSize: UInt64
    let isImage: Bool
    let data: Data
}

struct MailStoreBodyPayload: Sendable {
    let markdown: String
    let plain: String
    let attachments: [MailStoreAttachmentPayload]
}

struct MailStoreUnreadDelta: Sendable {
    let totalNew: UInt32
    let inboxNew: UInt32
    let totalInboxUnread: Int
}

/// One account's unhandled push (#17, #253, #254), from one wait over
/// every account's. Rust keeps reporting it until `handled()`, so a wait
/// whose task was cancelled loses nothing.
struct PushNews: @unchecked Sendable {
    enum Kind: Equatable, Sendable {
        /// Types changed (comma-joined): refresh.
        case changed(types: String)
        /// The server refused the stream: reconnect the account.
        case reconnect(message: String)
        /// No push here: poll, and wait again later.
        case poll(message: String)
    }

    let accountId: String
    let kind: Kind
    let count: UInt64
    /// The wait it came from: it marks it on that account's push, even if
    /// a reconnect replaced the session meanwhile.
    let waiter: FfiPushWaiter

    /// Acted on: Rust stops reporting it (anything newer stays).
    func handled() {
        waiter.seen(accountId, count)
    }
}

struct MailStoreRefreshLaneSnapshot: Sendable {
    /// The running refresh's ticket, if one is running.
    let runningTicket: UInt64?
    let refreshPending: Bool
    var isRefreshing: Bool { runningTicket != nil }
    let lastStartedAt: Date
    let completionCount: UInt64
}

struct MailboxTocSnapshot: Sendable {
    let accountId: String
    let mailboxId: String
    let messages: [MessageInfo]
    /// More threads follow the last row (load more continues after it).
    let hasMore: Bool
}

struct MailStoreFolderSelectionTicket: Sendable {
    let laneGeneration: UInt64
    let operationGeneration: UInt64
}

struct MailStoreMessageSelectionTicket: Sendable {
    let laneGeneration: UInt64
    let operationGeneration: UInt64
}

struct MailStoreSearchTicket: Sendable {
    let laneGeneration: UInt64
    let operationGeneration: UInt64
}

struct MailStoreOperationTicket: Sendable {
    let generation: UInt64
}

enum MailStoreLifecycleIntent: Sendable {
    case scenePhase
    case reconnect
    case submitSetup
    case oauthSetup
    case saveSetup
    case oauthReauth
    case submitToken
    case saveAccountSettings
    case removeAccount
    case sendCompose
    case refreshDiagnostics

    /// A sign-in in the browser, which the user is in the middle of.
    var isSignIn: Bool {
        self == .oauthSetup || self == .oauthReauth
    }
}

enum MailStoreMutationAction: String, Sendable {
    case move
    case delete
}

enum MailStoreMutationPostcondition: Sendable {
    case skippedNoSourceAccount
    case removed
    case stillPresent
    case checkFailed
}

struct MailStoreMutationResult: Sendable {
    let action: MailStoreMutationAction
    let sourceAccountId: String?
    let sourceMailboxId: String
    let destinationAccountId: String?
    let destinationMailboxId: String?
    let destinationFolderName: String?
    let postcondition: MailStoreMutationPostcondition
}

struct MailStoreFlagMutationResult: Sendable {
    let sourceAccountId: String?
    let mailboxId: String
    let updatedMessage: MessageInfo
}

struct MailStoreOptimisticDeleteContext: Sendable {
    let sourceAccountId: String?
    let sourceMailboxId: String
    let message: MessageInfo
    let unreadAdjusted: Bool
}

/// Where adding an account stands: signing in, waiting for the server, or
/// confirming the label and From addresses it suggested (core `setup`).
enum SetupStep {
    case signIn
    case signingIn
    case confirm(FfiVerifiedAccount)
}

/// How a new account signs in: the browser (OAuth) first, a token if the
/// server has no browser sign-in.
enum SignInMethod: Hashable {
    case browser
    case token
}
