#if os(macOS)
import AppKit
#else
import UIKit
import BackgroundTasks
#endif
import Foundation
import OSLog
import SwiftUI
import UserNotifications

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
    var messages: [MessageInfo] = []
    var selectedFolder: FolderInfo?
    var selectedMessage: MessageInfo?
    var messageBody: MessageBody?
    var isLoadingBody: Bool = false
    var searchQuery: String = ""
    var isSearching: Bool = false
    var mailboxPhase: MailboxPhase = .idle
    var status: String = "Ready"
    var isConnecting: Bool = false
    var actionErrorTitle: String = "Action Failed"
    var actionErrorMessage: String = ""
    var showActionError: Bool = false
    var actionRetry: MessageActionRetry?

    // Setup / token prompt state
    var needsSetup: Bool = false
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
    var setupUseOAuth: Bool = false
    var isOAuthInProgress: Bool = false
    var oauthSessionRef: AnyObject?
    var oauthContextRef: AnyObject?

    // Conversation state
    var conversation: [ConversationEntry] = []
    var activeConversationId: String?

    // Compose state
    var isComposing: Bool = false
    var composeTo: String = ""
    var composeSubject: String = ""
    var composeBody: String = ""
    var composeInReplyTo: String?
    var composeReferences: String?
    var composeAttachments: [ComposeAttachment] = []
    var isSending: Bool = false

    let store = MailStore()
    var autoReadTask: Task<Void, Never>?
    var refreshTimer: Task<Void, Never>?
    var statusTask: Task<Void, Never>?
    var mailboxMutationTasks: [UUID: Task<Void, Never>] = [:]
    var mailboxFlagTasks: [UUID: Task<Void, Never>] = [:]
    var reconnectTasks: [String: Task<Void, Never>] = [:]
    var operationSequence: UInt64 = 0
    var hasPerformedInitialConnect = false
    static let logger = Logger(subsystem: "com.neverlight.mail", category: "mailstate")
    var messageActionGate = MessageActionGate()
    var diagnosticsPersistTask: Task<Void, Never>?
    var refreshWatchdogTask: Task<Void, Never>?
    var refreshInFlightOpId: String?
    var refreshWatchdogObservedStartAt: Date = .distantPast
    var refreshStuckThresholdSeconds: Double = 8.0
    let pollingFallbackIntervalSeconds: Double = 20.0
    let pollingFallbackInboxIntervalSeconds: Double = 8.0
    let pollingIdleReprobeTicks: Int = 12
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

    /// All folders across all accounts, for move-to menus
    var allFolders: [FolderInfo] {
        accounts.flatMap { foldersByAccount[$0.id] ?? [] }
    }

    /// Folders for the currently selected account (based on selected folder)
    var currentAccountFolders: [FolderInfo] {
        guard let accountId = selectedFolder?.accountId else { return allFolders }
        return foldersByAccount[accountId] ?? []
    }

    var hasRetryableActionError: Bool {
        actionRetry != nil
    }

    // MARK: - Intent Request Handlers

    func requestFolderSelection(_ folder: FolderInfo) {
        let opId = beginOperation(
            "select-folder",
            ["folder": folder.name, "mailboxId": folder.mailboxId, "accountId": folder.accountId]
        )
        isSearching = false
        searchQuery = ""
        Task {
            await store.cancelSearchIntentTask()
            _ = await store.beginSearchGeneration()
            await store.scheduleLatestFolderIntent {
                await self.selectFolder(folder, opId: opId)
            }
        }
    }

    func requestMessageSelection(_ message: MessageInfo) {
        let opId = beginOperation(
            "select-message",
            ["id": message.id, "mailboxId": message.mailboxId]
        )
        Task {
            await store.scheduleLatestMessageIntent {
                await self.selectMessage(message, opId: opId)
            }
        }
    }

    func requestSearch(_ query: String) {
        let opId = beginOperation("search", ["query": query])
        Task {
            await store.cancelFolderIntentTask()
            await store.scheduleLatestSearchIntent {
                await self.performSearch(query, opId: opId)
            }
        }
    }

    func requestRefresh(force: Bool = false) {
        Task { _ = await enqueueRefresh(force: force) }
    }

    func requestRefreshAndWait(force: Bool = false) async {
        let baseline = (await store.refreshLaneSnapshot()).completionCount
        let decision = await enqueueRefresh(force: force)
        let required = RefreshAwaitPlanner.requiredCompletions(for: decision)
        guard required > 0 else { return }
        let target = baseline + required
        while true {
            if Task.isCancelled {
                return
            }
            let lane = await store.refreshLaneSnapshot()
            if lane.completionCount >= target {
                return
            }
            if !lane.isRefreshing, !lane.refreshPending, lane.completionCount > baseline {
                return
            }
            try? await Task.sleep(for: .milliseconds(20))
        }
    }

    @discardableResult
    func enqueueRefresh(force: Bool) async -> RefreshRequestDecision {
        let opId = beginOperation("refresh")
        let decision = await store.requestRefreshDecision(force: force, now: Date())
        await projectRefreshLaneDiagnostics(opId: opId)
        switch decision {
        case .queued:
            trace(opId, "queued-while-refreshing")
            return decision
        case let .throttled(elapsed):
            trace(opId, "throttled", ["elapsed": String(format: "%.2f", elapsed)])
            return decision
        case .startNow:
            break
        }
        await store.scheduleLatestRefreshIntent {
            await self.refresh(opId: opId)
        }
        return decision
    }

    func requestScenePhase(_ phase: ScenePhase) {
        Task {
            await store.scheduleLatestLifecycleIntent(.scenePhase) {
                await self.handleScenePhase(phase)
            }
        }
    }

    func requestReconnect() {
        Task {
            await store.scheduleLatestLifecycleIntent(.reconnect) {
                await self.reconnect()
            }
        }
    }

    func requestSubmitSetup() {
        Task {
            await store.scheduleLatestLifecycleIntent(.submitSetup) {
                await self.submitSetup()
            }
        }
    }

    func requestOAuthSetup() {
        Task {
            await store.scheduleLatestLifecycleIntent(.oauthSetup) {
                await self.submitOAuthSetup()
            }
        }
    }

    func requestSubmitToken() {
        Task {
            await store.scheduleLatestLifecycleIntent(.submitToken) {
                await self.submitToken()
            }
        }
    }

    func requestSendCompose() {
        Task {
            await store.scheduleLatestLifecycleIntent(.sendCompose) {
                await self.sendCompose()
            }
        }
    }

    func requestRefreshDiagnosticsSnapshot() {
        Task {
            await store.scheduleLatestLifecycleIntent(.refreshDiagnostics) {
                await self.refreshDiagnosticsSnapshot()
            }
        }
    }

    func requestDeleteMessage(_ message: MessageInfo) {
        switch MailboxIntentLanePlanner.lane(for: .delete) {
        case .mutation:
            enqueueMailboxMutation { await self.deleteMessage(message) }
        case .flag:
            enqueueMailboxFlag { await self.deleteMessage(message) }
        }
    }

    func requestMoveMessage(_ message: MessageInfo, to destination: FolderInfo) {
        switch MailboxIntentLanePlanner.lane(for: .move) {
        case .mutation:
            enqueueMailboxMutation { await self.moveMessage(message, to: destination) }
        case .flag:
            enqueueMailboxFlag { await self.moveMessage(message, to: destination) }
        }
    }

    func requestToggleRead(_ message: MessageInfo) {
        switch MailboxIntentLanePlanner.lane(for: .toggleRead) {
        case .mutation:
            enqueueMailboxMutation { await self.toggleRead(message) }
        case .flag:
            enqueueMailboxFlag { await self.toggleRead(message) }
        }
    }

    func requestToggleStar(_ message: MessageInfo) {
        switch MailboxIntentLanePlanner.lane(for: .toggleStar) {
        case .mutation:
            enqueueMailboxMutation { await self.toggleStar(message) }
        case .flag:
            enqueueMailboxFlag { await self.toggleStar(message) }
        }
    }
}
