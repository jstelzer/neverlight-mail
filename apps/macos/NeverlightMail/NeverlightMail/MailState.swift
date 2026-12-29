import Foundation
import OSLog
import SwiftUI
import UserNotifications
import WebKit

#if os(macOS)
import AppKit
#else
import UIKit
import BackgroundTasks
#endif

/// Extract the actual message from swift-bridge RustString errors
func errorMessage(_ error: any Error) -> String {
    if let rs = error as? RustString {
        return rs.toString()
    }
    return error.localizedDescription
}

enum MessageActionRetry: Sendable {
    case delete(MessageInfo)
    case move(MessageInfo, FolderInfo)
}

@MainActor
@Observable
final class MailState {
    var accounts: [AccountInfo] = []
    var foldersByAccount: [String: [FolderInfo]] = [:]
    /// Accounts removed in this run (`forgetAccount`).
    @ObservationIgnored var removedAccounts: Set<String> = []
    /// Deletes an account from the config and the cache; a test's own there.
    @ObservationIgnored var accountRemover: (String) async throws -> FfiRemoval = { try await ffi_remove_account($0) }
    /// The list: thread rows of the selected folder, or search hits.
    var messages: [MessageInfo] = [] {
        didSet { dropSelectedNotListed() }
    }
    /// More thread rows follow the last one (folder lists only).
    var hasMoreThreads: Bool = false
    var isLoadingMoreThreads: Bool = false
    var selectedFolder: FolderInfo?
    /// Folder IDs whose children the sidebar shows. Collapsed by default.
    var expandedFolders: Set<String> = []
    /// The sheet naming a folder, and the folder a delete asks about (#331).
    var folderSheet: FolderSheet?
    var folderToDelete: FolderInfo?
    /// Each account's outbox (#11), and the account whose outbox the list
    /// column shows (no folder is selected then).
    var outboxByAccount: [String: [OutboxItem]] = [:]
    var outboxAccount: String?
    /// Each account's auto-reply (#178), and the sheet editing one.
    var autoReplyByAccount: [String: AutoReplyStatus] = [:]
    var autoReplySheet: AutoReplySheet?
    /// The sorting rules (#339): what was found, the accounts rules can name,
    /// and a save under way.
    var sortingRules: SortingRulesStatus = .notChecked
    var ruleAccounts: [RuleAccount] = []
    var rulesSave: RulesSavePhase = .idle
    /// Each account's masked addresses (#177), and the sheet on one's.
    var maskedByAccount: [String: MaskedEmailStatus] = [:]
    var maskedEmailSheet: MaskedEmailSheet?
    /// Accounts whose session offers contacts (#179), the address book
    /// sheet, and what compose's To or Cc suggests.
    var contactsOffered: Set<String> = []
    var contactsSheet: ContactsSheet?
    /// A message's original HTML (#35), and the rule list it's shown with
    /// (compiled on first use).
    var originalSheet: OriginalSheet?
    /// A `mailto:` link waiting to open compose (#330).
    var pendingMailto: MailtoCompose?
    @ObservationIgnored var originalRuleList: WKContentRuleList?
    var composeSuggestions = ComposeSuggestions()
    @ObservationIgnored var contactsSyncing: Set<String> = []
    /// Each account's next outbox drain.
    @ObservationIgnored var outboxDrainTasks: [String: Task<Void, Never>] = [:]
    /// The column a compact (iPhone) split view shows; opening the outbox
    /// brings the list column forward.
    var compactColumn: NavigationSplitViewColumn = .sidebar
    /// The open conversation's row: none while several are selected.
    var selectedMessage: MessageInfo? {
        didSet {
            if let selectedMessage {
                selectedIds = [selectedMessage.id]
            } else if selectedIds.count == 1 {
                selectedIds = []
            }
        }
    }
    /// The list's selected rows (#333), changed through `select`.
    var selectedIds: Set<MessageInfo.ID> = []
    var isLoadingBody: Bool = false
    var searchQuery: String = ""
    /// The list shows a search (#222), until it's cleared.
    var isSearching: Bool = false
    var searchOrder: SearchOrder = .newest
    /// What each search row matched, by message id.
    var searchSnippets: [String: SearchSnippet] = [:]
    /// "Did you mean", when the cache found nothing.
    var searchSuggestion: String?
    /// A server has another page of the search.
    var searchHasMore: Bool = false
    /// What the search's rows cover, until a server answers (#233).
    var searchCoverage: String?
    @ObservationIgnored var currentSearch: FfiSearch?
    /// The account the search started in; its rows carry no account label.
    @ObservationIgnored var searchedFrom: String?
    @ObservationIgnored var searchAsked: SearchServers = .skip
    var mailboxPhase: MailboxPhase = .idle
    var status: String = "Ready"
    var isConnecting: Bool = false
    var actionErrorTitle: String = "Action Failed"
    var actionErrorMessage: String = ""
    var showActionError: Bool = false
    var actionRetry: MessageActionRetry?

    // Setup / token prompt state
    var needsSetup: Bool = false

    // Settings (Cmd+, on macOS, a sheet on iOS)
    var settingsAccounts: [AccountSettings] = []
    var settingsStatus: SettingsStatus = .idle
    var showSettings: Bool = false
    var settingsFollowUp: SettingsFollowUp = .none

    // Banners for new mail the app finds (#323): opt-in, settled at connect
    var bannerChoice: BannerChoice = BannerPreferences().choice ?? .off
    @ObservationIgnored let bannerPreferences = BannerPreferences()
    // When an opened conversation is marked read (#325): this device's own
    var markReadChoice: FfiMarkRead = MarkReadPreferences().choice
    @ObservationIgnored let markReadPreferences = MarkReadPreferences()
    // Trusted senders (#215): each account's list, this device's own, and
    // the open conversation's originals shown for them
    var trustLists: [String: String] = [:]
    @ObservationIgnored var trustPreferences = TrustPreferences()
    var inlineOriginals: [String: InlineOriginal] = [:]
    /// The first-run flow (#323), shown once after a connect that reached an account.
    var showingFirstRun = false
    /// Notification choices, one at a time in the order made (#323).
    @ObservationIgnored let notificationLane = NotificationChoiceLane()

    // Push through the APNs relay (#311): opt-in, from Settings
    var pushPhase: PushPhase = .off
    var pushAccounts: [String: PushAccountState] = [:]
    /// Each account's subscriptions as its server lists them (#366): the
    /// Notifications pane's "On the server".
    var serverSubscriptions: [String: ServerSubscriptions] = [:]
    @ObservationIgnored var pushPreferences = PushPreferences()
    @ObservationIgnored var pushRoutes = PushRouteStore.keychain
    /// Stores a token by username and server; a test's own there.
    @ObservationIgnored var tokenStorer: (_ username: String, _ url: String, _ token: String) throws -> Void = {
        _ = try ffi_store_token($0, $1, $2)
    }
    /// Destroys an account's subscription; a test's own there, else the store.
    @ObservationIgnored var pushUnsubscriber: ((_ accountId: String, _ deviceClientId: String) async throws -> Void)?
    /// Verification codes pushed before their subscription's id came back.
    @ObservationIgnored var pushEarlyCodes: [PushCode] = []
    /// The last push step asked for (`inPushLane`).
    @ObservationIgnored var pushLane: Task<Void, Never>?
    var needsToken: Bool = false
    var tokenPromptUsername: String = ""
    var tokenPromptJmapUrl: String = ""
    var tokenPromptAccountId: String = ""
    var tokenInput: String = ""

    // Setup form fields (JMAP)
    var setupJmapUrl: String = "https://api.fastmail.com/jmap/session"
    var setupUsername: String = ""
    var setupToken: String = ""
    var setupEmail: String = ""
    var setupLabel: String = ""
    var setupSignIn: SignInMethod = .browser
    /// Adding an account: sign in, then confirm what the server suggested (#128).
    var setupStep: SetupStep = .signIn
    var isOAuthInProgress: Bool = false
    /// The account the open browser sign-in is for; none for a new account's.
    var signingInAccountId: String?
    /// Accounts whose credential prompt waits for that sign-in to end (#394).
    var promptsAfterSignIn: Set<String> = []
    var oauthSessionRef: AnyObject?
    var oauthContextRef: AnyObject?

    /// Whether a sign-in opened the account's own mailbox, to ask.
    var mailboxQuestion: MailboxQuestion?

    // OAuth re-auth state
    var needsOAuthReauth: Bool = false
    var reauthAccountId: String = ""
    var reauthUsername: String = ""
    var reauthJmapUrl: String = ""

    // Conversation state
    var conversation: [ConversationEntry] = []
    var activeConversationId: String?

    // Compose state
    var isComposing: Bool = false
    var composeFrom: String = ""
    var composeTo: String = ""
    var composeCc: String = ""
    var composeBcc: String = ""
    var composeSubject: String = ""
    var composeBody: String = ""
    var composeInReplyTo: String?
    /// The message replied to or forwarded, marked when compose is sent.
    var composeRespondsTo: RespondsTo?
    var composeReferences: String?
    var composeAttachments: [ComposeAttachment] = []
    var isSending: Bool = false
    /// Compose's draft (#10): account, ID (from the first edit), pending save, last push.
    var composeAccountId: String?
    var composeDraftId: String?
    var draftSaveTask: Task<Void, Never>?
    var lastDraftPush: Date?

    let store = MailStore()
    var autoReadTask: Task<Void, Never>?
    var refreshTimer: Task<Void, Never>?
    var statusTask: Task<Void, Never>?
    var mailboxMutationTasks: [UUID: Task<Void, Never>] = [:]
    var mailboxFlagTasks: [UUID: Task<Void, Never>] = [:]
    var reconnectTasks: [String: Task<Void, Never>] = [:]
    /// Per account: core's retries of syncs that failed with RetryLater
    /// (#146), and the wait for the latest one.
    var syncRetries: [String: FfiSyncRetry] = [:]
    /// Each account's masked list reads and changes (#256): core's
    /// `ReadGuard`, so a read sent before a change doesn't undo it.
    var maskedReads: [String: FfiReadGuard] = [:]
    var syncRetryTasks: [String: Task<Void, Never>] = [:]
    var operationSequence: UInt64 = 0
    var hasPerformedInitialConnect = false
    static let logger = Logger(subsystem: "com.neverlight.mail", category: "mailstate")
    var messageActionGate = MessageActionGate()
    var diagnosticsPersistTask: Task<Void, Never>?
    var refreshWatchdogTask: Task<Void, Never>?
    var refreshInFlightOpId: String?
    /// The refresh the watchdog is watching.
    var refreshWatchdogObservedTicket: UInt64?
    /// When the watchdog checks: the gate's stuck time (tests shorten it;
    /// the gate still decides).
    var refreshWatchdogDelaySeconds: Double = ffi_refresh_stuck_after_secs()
    /// Without push: core's poll interval and push re-probe (#17).
    let pollingIntervalSeconds: Double = ffi_poll_interval_secs()
    let pollingIdleReprobeTicks: Int = Int(ffi_push_reprobe_after_secs() / ffi_poll_interval_secs())
    var idleAvailable: Bool = true

    var showDiagnosticsPanel: Bool = false
    var diagnosticsScenePhase: String = "unknown"
    var diagnosticsSessionCount: Int = 0
    var diagnosticsNotificationStatus: String = "unknown"
    var diagnosticsLastOperationId: String = "-"
    var diagnosticsIsRefreshing: Bool = false
    var diagnosticsRefreshPending: Bool = false
    var diagnosticsIdleAvailable: Bool = true
    var diagnosticsIdleWatcherRunning: Bool = false
    var diagnosticsRecentEvents: [String] = []
    var diagnosticsTocDriftCount: Int = 0
    var diagnosticsPostconditionFailureCount: Int = 0
    var diagnosticsActionRetryCount: Int = 0
    var diagnosticsRefreshStuckCount: Int = 0
    var diagnosticsRefreshStuck: Bool = false
    var diagnosticsLastRefreshDurationMs: Int = 0
    var diagnosticsBundleId: String = "-"
    var diagnosticsAppVersion: String = "-"
    var diagnosticsBuildNumber: String = "-"
    var diagnosticsSandboxed: String = "unknown"
    var diagnosticsAttachmentShareReady: String = "n/a"
    var diagnosticsAttachmentShareError: String = "-"
    var diagnosticsReconnectCount: Int = 0
    var diagnosticsBackfillActive: Int = 0
    var diagnosticsBackfillPaused: Bool = false
    var backfillTasks: [String: Task<Void, Never>] = [:]
    var diagnosticsLastRefreshAt: Date?
    var diagnosticsLastSyncAt: Date?
    var diagnosticsSendAttempts: Int = 0
    var diagnosticsSendSuccessCount: Int = 0
    var diagnosticsSendFailureCount: Int = 0
    var diagnosticsLastSendDurationMs: Int = 0
    var diagnosticsLastSendSuccessAt: Date?
    var diagnosticsLastSendFailureAt: Date?
    var diagnosticsLastSendError: String = "-"

    #if os(iOS)
    static let backgroundTaskIdentifier = "com.neverlight.mail.refresh"
    var showShareSheet: Bool = false
    var pendingShareItems: [Any] = []
    var pendingShareTempFiles: [URL] = []
    #endif

    init() {
        diagnosticsBundleId = Bundle.main.bundleIdentifier ?? "-"
        diagnosticsAppVersion = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "-"
        diagnosticsBuildNumber = Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? "-"
        #if os(macOS)
        diagnosticsSandboxed = ProcessInfo.processInfo.environment["APP_SANDBOX_CONTAINER_ID"] == nil ? "false" : "true"
        #else
        diagnosticsSandboxed = "true"
        diagnosticsAttachmentShareReady = "false"
        #endif
        diagnosticsRecentEvents = DiagnosticsPersistence.load(maxEvents: 40)
    }

    /// All folders across all accounts
    var allFolders: [FolderInfo] {
        accounts.flatMap { foldersByAccount[$0.id] ?? [] }
    }

    var hasRetryableActionError: Bool {
        actionRetry != nil
    }
}
