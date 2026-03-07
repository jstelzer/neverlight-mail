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
private func errorMessage(_ error: any Error) -> String {
    if let rs = error as? RustString {
        return rs.toString()
    }
    return error.localizedDescription
}

private enum MessageActionRetry: Sendable {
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
    private var actionRetry: MessageActionRetry?

    // Setup / password prompt state
    var needsSetup: Bool = false
    var needsPassword: Bool = false
    var passwordPromptUsername: String = ""
    var passwordPromptServer: String = ""
    var passwordPromptAccountId: String = ""
    var passwordInput: String = ""

    // Setup form fields
    var setupServer: String = ""
    var setupPort: String = "993"
    var setupUsername: String = ""
    var setupPassword: String = ""
    var setupEmail: String = ""
    var setupStarttls: Bool = false
    var setupLabel: String = ""
    var setupSmtpServer: String = ""
    var setupSmtpPort: String = "587"
    var setupSmtpUsername: String = ""
    var setupSmtpPassword: String = ""
    var setupSmtpStarttls: Bool = true

    private let store = MailStore()
    private var autoReadTask: Task<Void, Never>?
    private var refreshTimer: Task<Void, Never>?
    private var statusTask: Task<Void, Never>?
    private var mailboxMutationTasks: [UUID: Task<Void, Never>] = [:]
    private var mailboxFlagTasks: [UUID: Task<Void, Never>] = [:]
    private var reconnectTasks: [String: Task<Void, Never>] = [:]
    private var operationSequence: UInt64 = 0
    private var hasPerformedInitialConnect = false
    private static let logger = Logger(subsystem: "com.neverlight.mail", category: "mailstate")
    private var messageActionGate = MessageActionGate()
    private var diagnosticsPersistTask: Task<Void, Never>?
    private var refreshWatchdogTask: Task<Void, Never>?
    private var refreshInFlightOpId: String?
    private var refreshWatchdogObservedStartAt: Date = .distantPast
    private var refreshStuckThresholdSeconds: Double = 8.0
    private let pollingFallbackIntervalSeconds: Double = 20.0
    private let pollingFallbackInboxIntervalSeconds: Double = 8.0
    private let pollingIdleReprobeTicks: Int = 12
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
    var diagnosticsSmtpSendAttempts: Int = 0
    var diagnosticsSmtpSendSuccessCount: Int = 0
    var diagnosticsSmtpSendFailureCount: Int = 0
    var diagnosticsLastSmtpSendDurationMs: Int = 0
    var diagnosticsLastSmtpSuccessAt: Date?
    var diagnosticsLastSmtpFailureAt: Date?
    var diagnosticsLastSmtpError: String = "-"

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

    func requestFolderSelection(_ folder: FolderInfo) {
        let opId = beginOperation(
            "select-folder",
            ["folder": folder.name, "mailboxHash": String(folder.mailboxHash), "accountId": folder.accountId]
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
            ["id": message.id, "mailboxHash": String(message.mailboxHash)]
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
    private func enqueueRefresh(force: Bool) async -> RefreshRequestDecision {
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

    func requestSubmitPassword() {
        Task {
            await store.scheduleLatestLifecycleIntent(.submitPassword) {
                await self.submitPassword()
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

    func connect(opId: String? = nil) async {
        let op = opId ?? beginOperation("connect")
        await cancelInFlightOperations()
        isConnecting = true
        mailboxPhase = .loading
        defer { isConnecting = false }

        status = "Resolving accounts..."
        do {
            let result = try await store.connectAll()
            trace(op, "resolved-accounts", ["count": String(result.accounts.count)])
            apply(snapshot: MailboxSnapshot(
                accounts: result.accounts,
                foldersByAccount: result.foldersByAccount,
                messages: [],
                selectedFolder: result.selectedFolder,
                selectedMessage: nil,
                phase: .idle,
                status: status
            ))
            messageBody = nil

            guard !accounts.isEmpty else {
                updateApplicationBadge()
                status = "No accounts configured"
                mailboxPhase = .idle
                trace(op, "no-accounts")
                hasPerformedInitialConnect = true
                return
            }

            let count = await store.sessionCount()
            diagnosticsSessionCount = count
            let totalFolders = foldersByAccount.values.reduce(0) { $0 + $1.count }
            if let lastError = result.errors.last {
                status = lastError
                mailboxPhase = .error
                trace(op, "partial-failure", ["error": lastError])
            } else {
                status = "Connected — \(count) account\(count == 1 ? "" : "s"), \(totalFolders) folders"
                mailboxPhase = .idle
                trace(op, "connected", ["sessions": String(count), "folders": String(totalFolders)])
            }
            await store.snapshotUnreadBaseline()
            updateApplicationBadge()
            await requestNotificationPermission()
            diagnosticsIdleAvailable = true
            await refreshDiagnosticsSnapshot()
            startIdleWatch()
            #if os(iOS)
            Self.scheduleBackgroundRefresh()
            #endif
            hasPerformedInitialConnect = true
        } catch {
            let msg = errorMessage(error)
            if msg == "SETUP_NEEDED" {
                status = "Account setup required"
                needsSetup = true
                trace(op, "setup-needed")
                return
            }
            if msg.hasPrefix("PASSWORD_NEEDED:") {
                let parts = msg.split(separator: ":").map(String.init)
                if parts.count >= 4 {
                    passwordPromptAccountId = parts[1]
                    passwordPromptUsername = parts[2]
                    passwordPromptServer = parts[3]
                    status = "Password required for \(parts[2])"
                    needsPassword = true
                    trace(op, "password-needed", ["accountId": parts[1], "username": parts[2]])
                    return
                }
            }
            status = "Error: \(msg)"
            mailboxPhase = .error
            trace(op, "failed", ["error": msg])
        }
    }

    func handleScenePhase(_ phase: ScenePhase) async {
        switch phase {
        case .active:
            diagnosticsScenePhase = "active"
            trace(beginOperation("lifecycle"), "active")
            if !hasPerformedInitialConnect && !isConnecting {
                await connect(opId: beginOperation("connect-on-active"))
                return
            }
            if refreshTimer == nil {
                startIdleWatch()
            }
            await reconcileFocusedFoldersOnIOS(reason: "scene-active", opId: beginOperation("focused-reconcile-active"))
            if !isSearching {
                requestRefresh()
            }
            await refreshDiagnosticsSnapshot()
        case .inactive:
            diagnosticsScenePhase = "inactive"
            trace(beginOperation("lifecycle"), "inactive")
            stopBackgroundRefresh()
            await cancelInFlightOperations()
            autoReadTask?.cancel()
            autoReadTask = nil
        case .background:
            diagnosticsScenePhase = "background"
            trace(beginOperation("lifecycle"), "background")
            stopBackgroundRefresh()
            await cancelInFlightOperations()
            autoReadTask?.cancel()
            autoReadTask = nil
            #if os(iOS)
            Self.scheduleBackgroundRefresh()
            #endif
        @unknown default:
            break
        }
    }

    func submitSetup() async {
        do {
            try ffi_setup_submit(
                setupServer, setupPort, setupUsername, setupPassword,
                setupEmail, setupStarttls, setupLabel,
                setupSmtpServer, setupSmtpPort, setupSmtpUsername,
                setupSmtpPassword, setupSmtpStarttls
            )
        } catch {
            status = "Setup failed: \(errorMessage(error))"
            return
        }
        needsSetup = false
        await connect()
    }

    func submitPassword() async {
        guard !passwordInput.isEmpty else { return }
        do {
            try ffi_store_password(passwordPromptUsername, passwordPromptServer, passwordInput)
            try ffi_store_smtp_password(passwordPromptAccountId, passwordInput)
        } catch {
            status = "Failed to store password: \(errorMessage(error))"
            return
        }
        needsPassword = false
        passwordInput = ""
        await connect()
    }

    func selectFolder(
        _ folder: FolderInfo,
        preserveSelection: Bool = false,
        preferCachedProjection: Bool = true,
        opId: String? = nil
    ) async {
        let op = opId ?? beginOperation(
            "select-folder",
            ["folder": folder.name, "mailboxHash": String(folder.mailboxHash), "accountId": folder.accountId]
        )
        let ticket = await store.beginFolderSelectionTicket()
        projectFolderSelectionTransition(folder: folder, preserveSelection: preserveSelection)

        // Load cached messages first for instant display
        let cached: [MessageInfo]
        if preferCachedProjection {
            cached = await store.loadCachedMessages(accountId: folder.accountId, mailboxHash: folder.mailboxHash)
        } else {
            cached = []
        }
        if !cached.isEmpty {
            guard await store.isCurrentFolderSelectionTicket(ticket),
                  selectedFolder?.id == folder.id else {
                trace(op, "discard-cached-stale")
                return
            }
            _ = await projectSelectedMailboxTOC(
                source: "cache",
                preserveSelection: preserveSelection,
                opId: op,
                expectedFolderId: folder.id
            )
        }

        // Fetch live messages (updates cache transparently)
        do {
            let msgList = try await store.fetchMessages(accountId: folder.accountId, mailboxHash: folder.mailboxHash)
            guard await store.isCurrentFolderSelectionTicket(ticket),
                  selectedFolder?.id == folder.id else {
                trace(op, "discard-live-stale")
                return
            }
            if !cached.isEmpty, TocReconciler.didDrift(cached: cached, live: msgList) {
                diagnosticsTocDriftCount += 1
                trace(op, "toc-reconciled-imap-over-cache", ["cached": String(cached.count), "imap": String(msgList.count)])
            }
            _ = await projectSelectedMailboxTOC(
                source: "imap",
                preserveSelection: preserveSelection,
                opId: op,
                expectedFolderId: folder.id
            )
            foldersByAccount = await store.foldersSnapshot()
            updateApplicationBadge()
        } catch {
            guard await store.isCurrentFolderSelectionTicket(ticket),
                  selectedFolder?.id == folder.id else {
                trace(op, "discard-error-stale")
                return
            }
            // Session likely went stale — try reconnecting once
            if await store.reconnectAccount(folder.accountId) {
                do {
                    let msgList = try await store.fetchMessages(accountId: folder.accountId, mailboxHash: folder.mailboxHash)
                    guard await store.isCurrentFolderSelectionTicket(ticket),
                          selectedFolder?.id == folder.id else {
                        trace(op, "discard-reconnect-stale")
                        return
                    }
                    if !cached.isEmpty, TocReconciler.didDrift(cached: cached, live: msgList) {
                        diagnosticsTocDriftCount += 1
                        trace(op, "toc-reconciled-imap-over-cache", ["cached": String(cached.count), "imap": String(msgList.count)])
                    }
                    _ = await projectSelectedMailboxTOC(
                        source: "imap",
                        preserveSelection: preserveSelection,
                        opId: op,
                        expectedFolderId: folder.id
                    )
                    foldersByAccount = await store.foldersSnapshot()
                    updateApplicationBadge()
                    trace(op, "live-applied-after-reconnect", ["count": String(messages.count)])
                    return
                } catch {
                    // Reconnect succeeded but fetch still failed — drop and schedule
                    await dropSessionAndScheduleReconnect(folder.accountId, reason: "fetch-after-reconnect")
                }
            } else {
                // Reconnect itself failed — drop session and schedule backoff reconnect
                await dropSessionAndScheduleReconnect(folder.accountId, reason: "select-folder-reconnect-failed")
            }
            if messages.isEmpty {
                status = "Error loading messages: \(errorMessage(error))"
                trace(op, "failed", ["error": errorMessage(error)])
            } else {
                status = "Offline — showing cached messages"
                trace(op, "offline-cached")
            }
        }
    }

    func selectMessage(_ message: MessageInfo, opId: String? = nil) async {
        let op = opId ?? beginOperation("select-message", ["id": message.id])
        let ticket = await store.beginMessageSelectionTicket()
        selectedMessage = message
        messageBody = nil
        isLoadingBody = true

        // Cancel any pending auto-read from the previous message
        autoReadTask?.cancel()
        autoReadTask = nil

        do {
            let payload = try await store.fetchBody(
                accountHint: selectedFolder?.accountId,
                mailboxHash: message.mailboxHash,
                envelopeHash: message.envelopeHash
            )
            guard await store.isCurrentMessageSelectionTicket(ticket),
                  selectedMessage?.id == message.id else {
                trace(op, "discard-body-stale")
                return
            }
            messageBody = Self.convertBody(payload)
        } catch {
            guard await store.isCurrentMessageSelectionTicket(ticket),
                  selectedMessage?.id == message.id else {
                trace(op, "discard-error-stale")
                return
            }
            if bodyErrorIndicatesStaleMessage(error) {
                await reconcileStaleMessageAfterBodyFailure(message, opId: op)
            }
            // Message likely stale (cached TOC vs live session) — clear selection
            // silently so the next TOC reconciliation removes it from the list
            selectedMessage = nil
            messageBody = nil
            isLoadingBody = false
            trace(op, "evicted-stale-message", ["error": errorMessage(error)])
            return
        }
        guard await store.isCurrentMessageSelectionTicket(ticket),
              selectedMessage?.id == message.id else {
            trace(op, "discard-finalize-stale")
            return
        }
        isLoadingBody = false
        trace(op, "body-applied")

        // Auto-mark as read after 5 seconds of viewing
        if !message.isRead {
            autoReadTask = Task {
                try? await Task.sleep(for: .seconds(5))
                guard !Task.isCancelled else { return }
                guard self.selectedMessage?.id == message.id else { return }
                await markRead(message)
            }
        }
    }

    /// Mark a message as read (no toggle) and update canonical projections
    private func markRead(_ message: MessageInfo) async {
        guard !message.isRead else { return }
        guard beginMessageAction(id: "read:\(message.id)") else { return }
        defer { endMessageAction(id: "read:\(message.id)") }
        let ticket = await store.beginOperationTicket()
        do {
            let result = try await store.mutateToggleRead(message: message)
            guard await store.isCurrentOperationTicket(ticket) else { return }
            await applyFlagMutationResult(result, source: "local-flag", opName: "mark-read-apply")
        } catch {
            // Silent — not critical
        }
    }

    func saveAttachment(_ attachment: AttachmentInfo) {
        #if os(macOS)
        let panel = NSSavePanel()
        panel.nameFieldStringValue = attachment.filename
        panel.canCreateDirectories = true
        guard panel.runModal() == .OK, let url = panel.url else { return }
        do {
            try attachment.data.write(to: url)
            setTransientStatus("Saved \(attachment.filename)")
        } catch {
            status = "Save failed: \(error.localizedDescription)"
        }
        #else
        do {
            let stagedURL = try stageAttachmentForShare(attachment)
            pendingShareItems = [stagedURL]
            diagnosticsAttachmentShareReady = "true"
            diagnosticsAttachmentShareError = "-"
            showShareSheet = true
        } catch {
            diagnosticsAttachmentShareReady = "false"
            diagnosticsAttachmentShareError = error.localizedDescription
            status = "Share failed: \(error.localizedDescription)"
            trace(beginOperation("attachment-share"), "stage-failed", ["filename": attachment.filename, "error": error.localizedDescription])
        }
        #endif
    }

    #if os(iOS)
    var showShareSheet: Bool = false
    var pendingShareItems: [Any] = []

    private var pendingShareTempFiles: [URL] = []

    private func stageAttachmentForShare(_ attachment: AttachmentInfo) throws -> URL {
        let fileManager = FileManager.default
        let shareDirectory = fileManager.temporaryDirectory.appendingPathComponent("neverlight-share", isDirectory: true)
        try fileManager.createDirectory(at: shareDirectory, withIntermediateDirectories: true)

        let baseName = attachment.filename.trimmingCharacters(in: .whitespacesAndNewlines)
        let fallbackExt = attachment.isImage ? "png" : "bin"
        let resolvedName = baseName.isEmpty ? "attachment.\(fallbackExt)" : baseName
        let stagedURL = shareDirectory.appendingPathComponent("\(UUID().uuidString)-\(resolvedName)")
        try attachment.data.write(to: stagedURL, options: .atomic)
        pendingShareTempFiles.append(stagedURL)
        trace(beginOperation("attachment-share"), "staged", ["filename": resolvedName, "bytes": String(attachment.data.count)])
        return stagedURL
    }

    func clearPendingShareItems() {
        pendingShareItems = []
        showShareSheet = false
        let fileManager = FileManager.default
        for url in pendingShareTempFiles {
            try? fileManager.removeItem(at: url)
        }
        pendingShareTempFiles.removeAll()
    }
    #endif

    private func inboxFolder(preferredAccountId: String? = nil) -> FolderInfo? {
        if let preferredAccountId,
           let inbox = foldersByAccount[preferredAccountId]?.first(where: { $0.name.uppercased() == "INBOX" }) {
            return inbox
        }
        if let selectedAccountId = selectedFolder?.accountId,
           let inbox = foldersByAccount[selectedAccountId]?.first(where: { $0.name.uppercased() == "INBOX" }) {
            return inbox
        }
        for folders in foldersByAccount.values {
            if let inbox = folders.first(where: { $0.name.uppercased() == "INBOX" }) {
                return inbox
            }
        }
        return nil
    }

    private func applyFolderTOC(
        _ toc: [MessageInfo],
        source: String,
        preserveSelection: Bool,
        opId: String
    ) {
        messages = toc
        if preserveSelection, let selected = selectedMessage {
            let nextSelectedId = TocReconciler.resolvedSelection(currentSelectedId: selected.id, toc: toc)
            if let nextSelectedId, let canonical = toc.first(where: { $0.id == nextSelectedId }) {
                selectedMessage = canonical
            } else {
                selectedMessage = nil
                messageBody = nil
                trace(opId, "selected-message-evicted", ["source": source, "messageId": selected.id])
            }
        }
        status = source == "cache" ? "Cached — \(toc.count) messages" : "Connected — \(toc.count) messages"
        trace(opId, "\(source)-applied", ["count": String(toc.count)])
    }

    private func isSelectedMailbox(accountId: String?, mailboxHash: UInt64) -> Bool {
        guard let accountId else { return false }
        return selectedFolder?.accountId == accountId && selectedFolder?.mailboxHash == mailboxHash
    }

    private func bodyErrorIndicatesStaleMessage(_ error: any Error) -> Bool {
        let normalized = errorMessage(error).lowercased()
        return normalized.contains("not found")
            || normalized.contains("deleted before you requested")
            || normalized.contains("local cache")
    }

    private func reconcileStaleMessageAfterBodyFailure(_ message: MessageInfo, opId: String) async {
        guard let accountId = await store.accountIdForMailbox(message.mailboxHash) else { return }
        if let selected = selectedFolder,
           selected.accountId == accountId,
           selected.mailboxHash == message.mailboxHash {
            do {
                let liveTOC = try await store.fetchMessages(accountId: accountId, mailboxHash: message.mailboxHash)
                if TocReconciler.didDrift(cached: messages, live: liveTOC) {
                    diagnosticsTocDriftCount += 1
                    trace(opId, "stale-body-reconciled-imap-over-local", [
                        "local": String(messages.count),
                        "imap": String(liveTOC.count)
                    ])
                }
                _ = await projectSelectedMailboxTOC(
                    source: "imap",
                    preserveSelection: true,
                    opId: opId,
                    expectedFolderId: selected.id
                )
                foldersByAccount = await store.foldersSnapshot()
                updateApplicationBadge()
                return
            } catch {
                trace(opId, "stale-body-reconcile-failed", ["error": errorMessage(error)])
            }
        }
        if !message.isRead {
            await store.applyUnreadDelta(accountId: accountId, mailboxHash: message.mailboxHash, delta: -1)
        }
        await store.removeMessageFromMailbox(
            accountId: accountId,
            mailboxHash: message.mailboxHash,
            messageId: message.id
        )
        if isSelectedMailbox(accountId: accountId, mailboxHash: message.mailboxHash) {
            await applyCanonicalMailboxTOC(
                accountId: accountId,
                mailboxHash: message.mailboxHash,
                source: "stale-evict",
                preserveSelection: true,
                opId: opId
            )
        }
        foldersByAccount = await store.foldersSnapshot()
        updateApplicationBadge()
    }

    private func presentActionError(title: String, message: String, retry: MessageActionRetry?) {
        let next = ActionErrorStateMachine.present(
            current: currentActionErrorState(),
            title: title,
            message: message,
            retryable: retry != nil
        )
        actionErrorTitle = next.title
        actionErrorMessage = next.message
        actionRetry = retry
        showActionError = next.isVisible
    }

    var hasRetryableActionError: Bool {
        actionRetry != nil
    }

    func clearActionError() {
        let next = ActionErrorStateMachine.clear(current: currentActionErrorState())
        actionErrorTitle = next.title
        actionErrorMessage = next.message
        showActionError = next.isVisible
        actionRetry = nil
    }

    func retryLastAction() {
        guard let retry = actionRetry else { return }
        diagnosticsActionRetryCount += 1
        let retryFields: [String: String] = {
            switch retry {
            case let .delete(message):
                return ["type": "delete", "messageId": message.id]
            case let .move(message, destination):
                return ["type": "move", "messageId": message.id, "destination": destination.name]
            }
        }()
        trace(beginOperation("action-retry"), "invoked", retryFields)
        let next = ActionErrorStateMachine.beginRetry(current: currentActionErrorState())
        actionErrorTitle = next.title
        actionErrorMessage = next.message
        showActionError = next.isVisible
        actionRetry = nil
        switch retry {
        case let .delete(message):
            requestDeleteMessage(message)
        case let .move(message, destination):
            requestMoveMessage(message, to: destination)
        }
    }

    private func currentActionErrorState() -> ActionErrorState {
        ActionErrorState(
            title: actionErrorTitle,
            message: actionErrorMessage,
            isVisible: showActionError,
            isRetryable: actionRetry != nil
        )
    }

    private func applyMutationResult(
        _ result: MailStoreMutationResult,
        message: MessageInfo,
        source: String
    ) async {
        if isSelectedMailbox(accountId: result.sourceAccountId, mailboxHash: result.sourceMailboxHash) {
            await refreshSelectedMailboxProjectionIfNeeded(
                sourceAccountId: result.sourceAccountId,
                mailboxHash: result.sourceMailboxHash,
                source: source,
                opId: beginOperation("\(result.action.rawValue)-apply", ["messageId": message.id])
            )
        } else {
            await reprojectActiveViewportAfterMailboxChange(
                opId: beginOperation(
                    "\(result.action.rawValue)-reproject",
                    ["messageId": message.id]
                )
            )
        }
        if selectedMessage?.id == message.id {
            selectedMessage = nil
            messageBody = nil
        }
        foldersByAccount = await store.foldersSnapshot()
        _ = enforceSelectedFolderCanonicalOrEvict(source: source, opId: beginOperation("selected-folder-revalidate", [
            "trigger": "mutation-\(result.action.rawValue)"
        ]))
        updateApplicationBadge()

        let postOpId = beginOperation("post-\(result.action.rawValue)-verify", ["messageId": message.id])
        switch result.postcondition {
        case .removed:
            trace(postOpId, "postcondition-ok", ["action": result.action.rawValue])
        case .skippedNoSourceAccount:
            trace(postOpId, "postcondition-skipped", ["action": result.action.rawValue, "reason": "no-source-account"])
        case .checkFailed:
            trace(postOpId, "postcondition-check-failed", ["action": result.action.rawValue])
        case .stillPresent:
            diagnosticsPostconditionFailureCount += 1
            trace(postOpId, "postcondition-failed", ["action": result.action.rawValue, "messageId": message.id])
            if let sourceAccountId = result.sourceAccountId,
               selectedFolder?.accountId == sourceAccountId,
               selectedFolder?.mailboxHash == result.sourceMailboxHash {
                await applyCanonicalMailboxTOC(
                    accountId: sourceAccountId,
                    mailboxHash: result.sourceMailboxHash,
                    source: "imap",
                    preserveSelection: true,
                    opId: postOpId
                )
            }
            presentActionError(
                title: "\(result.action.rawValue.capitalized) not confirmed",
                message: "Server still reports this message in the source folder. Refreshed from IMAP.",
                retry: result.action == .delete ? .delete(message) : nil
            )
            requestRefresh(force: true)
        }
    }

    private func applyFlagMutationResult(
        _ result: MailStoreFlagMutationResult,
        source: String,
        opName: String
    ) async {
        if isSelectedMailbox(accountId: result.sourceAccountId, mailboxHash: result.mailboxHash) {
            await refreshSelectedMailboxProjectionIfNeeded(
                sourceAccountId: result.sourceAccountId,
                mailboxHash: result.mailboxHash,
                source: source,
                opId: beginOperation(opName, ["messageId": result.updatedMessage.id])
            )
        } else {
            await reprojectActiveViewportAfterMailboxChange(
                opId: beginOperation(
                    "\(opName)-reproject",
                    ["messageId": result.updatedMessage.id]
                )
            )
        }
        foldersByAccount = await store.foldersSnapshot()
        _ = enforceSelectedFolderCanonicalOrEvict(source: source, opId: beginOperation("selected-folder-revalidate", [
            "trigger": "flag-\(opName)"
        ]))
        updateApplicationBadge()
    }

    private func reconcileFolderTOCOnIOS(_ folder: FolderInfo, reason: String, opId: String) async {
        do {
            let liveTOC = try await store.fetchMessages(accountId: folder.accountId, mailboxHash: folder.mailboxHash)
            if selectedFolder?.accountId == folder.accountId, selectedFolder?.mailboxHash == folder.mailboxHash {
                if TocReconciler.didDrift(cached: messages, live: liveTOC) {
                    diagnosticsTocDriftCount += 1
                    trace(opId, "folder-toc-drift", [
                        "folder": folder.name,
                        "local": String(messages.count),
                        "imap": String(liveTOC.count),
                        "reason": reason
                    ])
                }
                _ = await projectSelectedMailboxTOC(
                    source: "imap",
                    preserveSelection: true,
                    opId: opId,
                    expectedFolderId: folder.id
                )
            } else {
                trace(opId, "folder-reconciled-cache-only", ["folder": folder.name, "reason": reason])
            }
        } catch {
            trace(opId, "folder-reconcile-failed", ["folder": folder.name, "reason": reason, "error": errorMessage(error)])
        }
    }

    private func applyCanonicalMailboxTOC(
        accountId: String,
        mailboxHash: UInt64,
        source: String,
        preserveSelection: Bool,
        opId: String
    ) async {
        let snapshot = await store.mailboxSnapshot(accountId: accountId, mailboxHash: mailboxHash)
        applyFolderTOC(snapshot.messages, source: source, preserveSelection: preserveSelection, opId: opId)
    }

    @discardableResult
    private func projectSelectedMailboxTOC(
        source: String,
        preserveSelection: Bool,
        opId: String,
        expectedFolderId: String? = nil
    ) async -> Bool {
        guard let selected = selectedFolder else { return false }
        if let expectedFolderId, selected.id != expectedFolderId {
            return false
        }
        guard enforceSelectedFolderCanonicalOrEvict(source: source, opId: opId),
              let canonical = selectedFolder else {
            return false
        }
        await applyCanonicalMailboxTOC(
            accountId: canonical.accountId,
            mailboxHash: canonical.mailboxHash,
            source: source,
            preserveSelection: preserveSelection,
            opId: opId
        )
        return true
    }

    private func refreshSelectedMailboxProjectionIfNeeded(
        sourceAccountId: String?,
        mailboxHash: UInt64,
        source: String,
        opId: String
    ) async {
        guard let sourceAccountId else { return }
        guard isSelectedMailbox(accountId: sourceAccountId, mailboxHash: mailboxHash) else { return }
        _ = await projectSelectedMailboxTOC(
            source: source,
            preserveSelection: true,
            opId: opId
        )
    }

    private func reprojectSearchViewportPreservingSelection(opId: String) async {
        guard isSearching else { return }
        let query = searchQuery.trimmingCharacters(in: .whitespaces)
        guard !query.isEmpty else { return }
        let ticket = await store.beginOperationTicket()
        do {
            let results = try await store.search(query: query, accountHint: selectedFolder?.accountId)
            guard await store.isCurrentOperationTicket(ticket) else {
                trace(opId, "search-reproject-discard-stale")
                return
            }
            messages = results
            if let selected = selectedMessage {
                if let updated = results.first(where: { $0.id == selected.id }) {
                    selectedMessage = updated
                } else {
                    selectedMessage = nil
                    messageBody = nil
                }
            }
            status = "Search — \(messages.count) result\(messages.count == 1 ? "" : "s")"
            trace(opId, "search-reprojected", ["count": String(messages.count)])
        } catch {
            guard await store.isCurrentOperationTicket(ticket) else {
                trace(opId, "search-reproject-error-discard-stale")
                return
            }
            status = "Search error: \(errorMessage(error))"
            mailboxPhase = .error
            trace(opId, "search-reproject-failed", ["error": errorMessage(error)])
        }
    }

    private func reprojectActiveViewportAfterMailboxChange(opId: String) async {
        if isSearching {
            await reprojectSearchViewportPreservingSelection(opId: opId)
            return
        }
        _ = await projectSelectedMailboxTOC(
            source: "viewport-reproject",
            preserveSelection: true,
            opId: opId
        )
    }

    private func selectedFolderUnreadMismatch() -> (folder: FolderInfo, tocUnread: Int)? {
        guard let selected = selectedFolder,
              let canonical = resolveFolderSelection(selected) else {
            return nil
        }
        let tocUnread = messages.reduce(into: 0) { partial, message in
            if !message.isRead {
                partial += 1
            }
        }
        let folderUnread = Int(canonical.unreadCount)
        guard folderUnread > tocUnread else { return nil }
        return (canonical, tocUnread)
    }

    private func reconcileSelectedFolderIfUnreadLeadsTOC(opId: String) async {
        guard let mismatch = selectedFolderUnreadMismatch() else { return }
        trace(opId, "selected-unread-mismatch", [
            "folder": mismatch.folder.name,
            "folderUnread": String(mismatch.folder.unreadCount),
            "tocUnread": String(mismatch.tocUnread)
        ])
        let reconnected = await store.reconnectAccount(mismatch.folder.accountId)
        guard reconnected else {
            trace(opId, "selected-unread-mismatch-reconnect-failed", [
                "folder": mismatch.folder.name
            ])
            return
        }
        do {
            _ = try await store.fetchMessages(
                accountId: mismatch.folder.accountId,
                mailboxHash: mismatch.folder.mailboxHash
            )
            _ = await projectSelectedMailboxTOC(
                source: "imap-resync",
                preserveSelection: true,
                opId: opId,
                expectedFolderId: mismatch.folder.id
            )
            foldersByAccount = await store.foldersSnapshot()
            updateApplicationBadge()
            diagnosticsLastSyncAt = Date()
            trace(opId, "selected-unread-mismatch-reconciled", ["folder": mismatch.folder.name])
        } catch {
            trace(opId, "selected-unread-mismatch-fetch-failed", [
                "folder": mismatch.folder.name,
                "error": errorMessage(error)
            ])
        }
    }

    @discardableResult
    private func enforceSelectedFolderCanonicalOrEvict(source: String, opId: String) -> Bool {
        guard let selected = selectedFolder else { return true }
        guard let canonical = resolveFolderSelection(selected) else {
            apply(snapshot: MailboxSnapshot(
                accounts: accounts,
                foldersByAccount: foldersByAccount,
                messages: [],
                selectedFolder: nil,
                selectedMessage: nil,
                phase: .error,
                status: "Error: Selected folder no longer exists on server"
            ))
            messageBody = nil
            trace(opId, "selected-folder-evicted", ["source": source, "folderId": selected.id])
            return false
        }
        selectedFolder = canonical
        return true
    }

    private func reconcileFocusedFoldersOnIOS(reason: String, preferredAccountId: String? = nil, opId: String? = nil) async {
        #if os(iOS)
        let op = opId ?? beginOperation("focused-reconcile", ["reason": reason])
        let canonicalSelected: FolderInfo? = {
            guard let selected = selectedFolder else { return nil }
            return resolveFolderSelection(selected)
        }()
        let inbox = inboxFolder(preferredAccountId: preferredAccountId)
        for folder in FocusedReconcilePlanner.plan(selected: canonicalSelected, inbox: inbox) {
            await reconcileFolderTOCOnIOS(folder, reason: reason, opId: op)
        }
        #endif
    }

    // MARK: - Message Actions

    func moveMessage(_ message: MessageInfo, to destination: FolderInfo) async {
        let actionId = "move:\(message.id)"
        guard beginMessageAction(id: actionId) else { return }
        defer { endMessageAction(id: actionId) }
        let ticket = await store.beginOperationTicket()
        do {
            let result = try await store.mutateMove(message: message, destination: destination)
            guard await store.isCurrentOperationTicket(ticket) else { return }
            diagnosticsLastSyncAt = Date()
            await applyMutationResult(result, message: message, source: "local-move")
            let destinationName = result.destinationFolderName ?? destination.name
            setTransientStatus("Moved to \(destinationName)")
        } catch {
            guard await store.isCurrentOperationTicket(ticket) else { return }
            status = "Move failed: \(errorMessage(error))"
            presentActionError(
                title: "Move failed",
                message: errorMessage(error),
                retry: .move(message, destination)
            )
            if let accountId = await store.accountIdForMailbox(message.mailboxHash) {
                let hasSession = await store.hasSession(accountId)
                if error is MailStoreError || !hasSession {
                    await dropSessionAndScheduleReconnect(accountId, reason: "move-failed")
                }
            }
        }
    }

    func deleteMessage(_ message: MessageInfo) async {
        let actionId = "delete:\(message.id)"
        guard beginMessageAction(id: actionId) else { return }
        defer { endMessageAction(id: actionId) }
        let ticket = await store.beginOperationTicket()
        let optimistic = await store.beginOptimisticDelete(message: message)
        if let sourceAccountId = optimistic.sourceAccountId {
            await refreshSelectedMailboxProjectionIfNeeded(
                sourceAccountId: sourceAccountId,
                mailboxHash: optimistic.sourceMailboxHash,
                source: "local-delete-optimistic",
                opId: beginOperation("delete-optimistic-apply", ["messageId": message.id])
            )
        } else {
            await reprojectActiveViewportAfterMailboxChange(
                opId: beginOperation("delete-optimistic-reproject", ["messageId": message.id])
            )
        }
        if selectedMessage?.id == message.id {
            selectedMessage = nil
            messageBody = nil
        }
        foldersByAccount = await store.foldersSnapshot()
        updateApplicationBadge()
        do {
            let result = try await store.mutateDelete(message: message, applyLocalMutation: false)
            guard await store.isCurrentOperationTicket(ticket) else { return }
            diagnosticsLastSyncAt = Date()
            await applyMutationResult(result, message: message, source: "local-delete")
            setTransientStatus("Message deleted")
        } catch {
            guard await store.isCurrentOperationTicket(ticket) else { return }
            await store.rollbackOptimisticDelete(optimistic)
            if let sourceAccountId = optimistic.sourceAccountId {
                await refreshSelectedMailboxProjectionIfNeeded(
                    sourceAccountId: sourceAccountId,
                    mailboxHash: optimistic.sourceMailboxHash,
                    source: "local-delete-rollback",
                    opId: beginOperation("delete-optimistic-rollback", ["messageId": message.id])
                )
            } else {
                await reprojectActiveViewportAfterMailboxChange(
                    opId: beginOperation("delete-rollback-reproject", ["messageId": message.id])
                )
            }
            foldersByAccount = await store.foldersSnapshot()
            updateApplicationBadge()
            status = "Delete failed: \(errorMessage(error))"
            presentActionError(
                title: "Delete failed",
                message: errorMessage(error),
                retry: .delete(message)
            )
            if let accountId = await store.accountIdForMailbox(message.mailboxHash) {
                let hasSession = await store.hasSession(accountId)
                if error is MailStoreError || !hasSession {
                    await dropSessionAndScheduleReconnect(accountId, reason: "delete-failed")
                }
            }
        }
    }

    func toggleRead(_ message: MessageInfo) async {
        let actionId = "toggle-read:\(message.id)"
        guard beginMessageAction(id: actionId) else { return }
        defer { endMessageAction(id: actionId) }
        let ticket = await store.beginOperationTicket()
        do {
            let result = try await store.mutateToggleRead(message: message)
            guard await store.isCurrentOperationTicket(ticket) else { return }
            await applyFlagMutationResult(result, source: "local-flag", opName: "toggle-read-apply")
        } catch {
            guard await store.isCurrentOperationTicket(ticket) else { return }
            status = "Flag update failed: \(errorMessage(error))"
        }
    }

    func toggleStar(_ message: MessageInfo) async {
        let actionId = "toggle-star:\(message.id)"
        guard beginMessageAction(id: actionId) else { return }
        defer { endMessageAction(id: actionId) }
        let ticket = await store.beginOperationTicket()
        do {
            let result = try await store.mutateToggleStar(message: message)
            guard await store.isCurrentOperationTicket(ticket) else { return }
            await applyFlagMutationResult(result, source: "local-flag", opName: "toggle-star-apply")
        } catch {
            guard await store.isCurrentOperationTicket(ticket) else { return }
            status = "Flag update failed: \(errorMessage(error))"
        }
    }

    // MARK: - Compose

    var isComposing: Bool = false
    var composeTo: String = ""
    var composeSubject: String = ""
    var composeBody: String = ""
    var composeInReplyTo: String?
    var composeReferences: String?
    var composeAttachments: [ComposeAttachment] = []
    var isSending: Bool = false

    var senderAddress: String {
        if let accountId = selectedFolder?.accountId,
           let account = accounts.first(where: { $0.id == accountId }) {
            return account.email
        }
        return accounts.first?.email ?? ""
    }

    private func resetCompose() {
        composeTo = ""
        composeSubject = ""
        composeBody = ""
        composeInReplyTo = nil
        composeReferences = nil
        composeAttachments = []
    }

    func newCompose() {
        resetCompose()
        isComposing = true
    }

    func reply(to message: MessageInfo) {
        resetCompose()
        composeTo = message.from
        composeSubject = message.subject.hasPrefix("Re: ") ? message.subject : "Re: \(message.subject)"
        composeBody = "\n\nOn \(message.date), \(message.from) wrote:\n> "
        isComposing = true
    }

    func forward(_ message: MessageInfo) {
        resetCompose()
        composeSubject = message.subject.hasPrefix("Fwd: ") ? message.subject : "Fwd: \(message.subject)"
        let bodyText = messageBody?.plain ?? ""
        composeBody = "\n\n---------- Forwarded message ----------\nFrom: \(message.from)\nDate: \(message.date)\nSubject: \(message.subject)\nTo: \(message.to)\n\n\(bodyText)"
        isComposing = true
    }

    func addComposeAttachment(url: URL) {
        guard let data = try? Data(contentsOf: url) else { return }
        let mimeType = mimeTypeForURL(url)
        composeAttachments.append(ComposeAttachment(
            id: UUID().uuidString,
            filename: url.lastPathComponent,
            mimeType: mimeType,
            data: data
        ))
    }

    func removeComposeAttachment(_ attachment: ComposeAttachment) {
        composeAttachments.removeAll { $0.id == attachment.id }
    }

    func sendCompose() async {
        guard !accounts.isEmpty else {
            status = "Not connected"
            return
        }

        let opId = beginOperation(
            "smtp-send",
            [
                "accountId": selectedFolder?.accountId ?? "-",
                "attachments": String(composeAttachments.count)
            ]
        )
        isSending = true
        defer { isSending = false }
        diagnosticsSmtpSendAttempts += 1
        let sendStartedAt = Date()

        do {
            if composeAttachments.isEmpty {
                try await store.sendMessage(
                    accountHint: selectedFolder?.accountId,
                    to: composeTo,
                    subject: composeSubject,
                    body: composeBody,
                    inReplyTo: composeInReplyTo,
                    references: composeReferences
                )
            } else {
                try await store.sendMessageWithAttachments(
                    accountHint: selectedFolder?.accountId,
                    to: composeTo,
                    subject: composeSubject,
                    body: composeBody,
                    inReplyTo: composeInReplyTo,
                    references: composeReferences,
                    attachments: composeAttachments
                )
            }
            diagnosticsSmtpSendSuccessCount += 1
            diagnosticsLastSmtpSuccessAt = Date()
            diagnosticsLastSmtpSendDurationMs = Int(Date().timeIntervalSince(sendStartedAt) * 1000)
            diagnosticsLastSmtpError = "-"
            trace(opId, "succeeded", ["durationMs": String(diagnosticsLastSmtpSendDurationMs)])
            isComposing = false
            setTransientStatus("Message sent")
        } catch {
            diagnosticsSmtpSendFailureCount += 1
            diagnosticsLastSmtpFailureAt = Date()
            diagnosticsLastSmtpSendDurationMs = Int(Date().timeIntervalSince(sendStartedAt) * 1000)
            let message = errorMessage(error)
            diagnosticsLastSmtpError = message
            trace(opId, "failed", [
                "durationMs": String(diagnosticsLastSmtpSendDurationMs),
                "error": message
            ])
            status = "Send failed: \(message)"
        }
    }

    private func mimeTypeForURL(_ url: URL) -> String {
        let ext = url.pathExtension.lowercased()
        switch ext {
        case "pdf": return "application/pdf"
        case "png": return "image/png"
        case "jpg", "jpeg": return "image/jpeg"
        case "gif": return "image/gif"
        case "zip": return "application/zip"
        case "txt": return "text/plain"
        case "html", "htm": return "text/html"
        case "csv": return "text/csv"
        case "doc": return "application/msword"
        case "docx": return "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
        default: return "application/octet-stream"
        }
    }

    // MARK: - Status Helpers

    /// Show a transient status message that reverts to connected status after 3 seconds
    private func setTransientStatus(_ message: String) {
        status = message
        let expected = message
        statusTask?.cancel()
        statusTask = Task {
            try? await Task.sleep(for: .seconds(3))
            guard !Task.isCancelled else { return }
            // Only revert if nothing else has changed the status
            if status == expected {
                if selectedFolder != nil {
                    status = "Connected — \(messages.count) messages"
                } else {
                    status = "Connected — \(accounts.count) account\(accounts.count == 1 ? "" : "s")"
                }
            }
        }
    }

    // MARK: - Refresh

    func refresh(opId: String? = nil) async {
        let op = opId ?? beginOperation("refresh")
        let ticket = await store.beginOperationTicket()
        await projectRefreshLaneDiagnostics(opId: op)
        mailboxPhase = .refreshing
        let startedAt = (await store.refreshLaneSnapshot()).lastStartedAt

        func finalizeRefresh(runQueuedRefreshAfterFinalize: Bool) async {
            await projectRefreshLaneDiagnostics()
            diagnosticsLastRefreshDurationMs = Int(Date().timeIntervalSince(startedAt) * 1000)
            mailboxPhase = status.hasPrefix("Error") ? .error : .idle
            if runQueuedRefreshAfterFinalize {
                _ = await enqueueRefresh(force: true)
            }
        }

        await store.snapshotUnreadBaseline()
        // Fetch folder counts first — this sends LIST/STATUS which syncs
        // server-side state after IDLE, so subsequent message fetch sees new mail
        foldersByAccount = await store.fetchFoldersForAllAccountsWithReconnect()
        guard await store.isCurrentOperationTicket(ticket) else {
            let runQueuedRefreshAfterFinalize = await store.completeRefreshCycle(startedAt: startedAt)
            await finalizeRefresh(runQueuedRefreshAfterFinalize: runQueuedRefreshAfterFinalize)
            trace(op, "discard-stale-operation")
            return
        }
        if selectedFolder != nil {
            guard enforceSelectedFolderCanonicalOrEvict(source: "refresh", opId: op),
                  let canonicalFolder = selectedFolder else {
                let runQueuedRefreshAfterFinalize = await store.completeRefreshCycle(startedAt: startedAt)
                await finalizeRefresh(runQueuedRefreshAfterFinalize: runQueuedRefreshAfterFinalize)
                return
            }
            await selectFolder(
                canonicalFolder,
                preserveSelection: true,
                preferCachedProjection: false,
                opId: op
            )
        }
        if await store.sessionCount() == 0 {
            if !status.hasPrefix("Failed") && !status.hasPrefix("Error") {
                status = "Error: No active mail session"
            }
            let runQueuedRefreshAfterFinalize = await store.completeRefreshCycle(startedAt: startedAt)
            await finalizeRefresh(runQueuedRefreshAfterFinalize: runQueuedRefreshAfterFinalize)
            trace(op, "no-sessions-fast-fail")
            return
        }
        guard await store.isCurrentOperationTicket(ticket) else {
            let runQueuedRefreshAfterFinalize = await store.completeRefreshCycle(startedAt: startedAt)
            await finalizeRefresh(runQueuedRefreshAfterFinalize: runQueuedRefreshAfterFinalize)
            trace(op, "discard-stale-operation")
            return
        }
        await reconcileSelectedFolderIfUnreadLeadsTOC(opId: op)
        guard await store.isCurrentOperationTicket(ticket) else {
            let runQueuedRefreshAfterFinalize = await store.completeRefreshCycle(startedAt: startedAt)
            await finalizeRefresh(runQueuedRefreshAfterFinalize: runQueuedRefreshAfterFinalize)
            trace(op, "discard-stale-operation")
            return
        }
        await checkAndNotifyNewMail()
        updateApplicationBadge()
        diagnosticsLastRefreshAt = Date()
        let runQueuedRefreshAfterFinalize = await store.completeRefreshCycle(startedAt: startedAt)
        await finalizeRefresh(runQueuedRefreshAfterFinalize: runQueuedRefreshAfterFinalize)
        trace(op, "completed", ["durationMs": String(diagnosticsLastRefreshDurationMs)])
    }

    func reconnect() async {
        stopBackgroundRefresh()
        await cancelInFlightOperations()
        idleAvailable = true
        diagnosticsIdleAvailable = true
        await store.clearAll()
        diagnosticsSessionCount = 0
        apply(snapshot: MailboxSnapshot(
            accounts: [],
            foldersByAccount: [:],
            messages: [],
            selectedFolder: nil,
            selectedMessage: nil,
            phase: .loading,
            status: "Reconnecting..."
        ))
        messageBody = nil
        await connect()
    }

    private func scheduleReconnect(accountId: String) {
        reconnectTasks[accountId]?.cancel()
        reconnectTasks[accountId] = Task { [weak self] in
            guard let self else { return }
            let delay = await store.reconnectBackoff(accountId)
            let opId = beginOperation("auto-reconnect", ["accountId": accountId, "delaySeconds": String(Int(delay))])
            try? await Task.sleep(for: .seconds(delay))
            guard !Task.isCancelled else { return }
            let success = await store.reconnectAccount(accountId)
            if success {
                diagnosticsReconnectCount += 1
                diagnosticsSessionCount = await store.sessionCount()
                trace(opId, "reconnected")
                reconnectTasks.removeValue(forKey: accountId)
                await enqueueRefresh(force: true)
            } else {
                let attempts = await store.reconnectAttempts[accountId] ?? 0
                trace(opId, "failed", ["attempt": String(attempts)])
                scheduleReconnect(accountId: accountId)
            }
        }
    }

    private func cancelReconnectTasks() {
        for task in reconnectTasks.values {
            task.cancel()
        }
        reconnectTasks.removeAll()
    }

    private func dropSessionAndScheduleReconnect(_ accountId: String, reason: String) async {
        let label = await store.dropSession(accountId)
        diagnosticsSessionCount = await store.sessionCount()
        let opId = beginOperation("session-drop", ["accountId": accountId, "reason": reason])
        trace(opId, "dropped", ["label": label ?? accountId])
        scheduleReconnect(accountId: accountId)
    }

    private var idleAvailable: Bool = true

    private func pollingFallbackInterval() -> Double {
        if selectedFolder?.name.uppercased() == "INBOX" {
            return pollingFallbackInboxIntervalSeconds
        }
        return pollingFallbackIntervalSeconds
    }

    func startIdleWatch() {
        refreshTimer?.cancel()
        diagnosticsIdleWatcherRunning = true
        refreshTimer = Task {
            var fallbackPollTicks = 0
            while !Task.isCancelled {
                guard idleAvailable else {
                    // Fallback polling when IDLE is not supported.
                    try? await Task.sleep(for: .seconds(pollingFallbackInterval()))
                    guard !Task.isCancelled else { break }
                    fallbackPollTicks += 1
                    if fallbackPollTicks >= pollingIdleReprobeTicks {
                        fallbackPollTicks = 0
                        idleAvailable = true
                        diagnosticsIdleAvailable = true
                        let reprobeOp = beginOperation("idle-reprobe")
                        trace(reprobeOp, "scheduled")
                    }
                    await enqueueRefresh(force: true)
                    continue
                }
                fallbackPollTicks = 0

                guard await store.sessionCount() > 0 else {
                    try? await Task.sleep(for: .seconds(10))
                    continue
                }

                do {
                    let idleOp = beginOperation("idle-wait")
                    let changedAccountId = try await store.waitForChanges()
                    guard !Task.isCancelled else { break }
                    if let changedAccountId {
                        trace(idleOp, "changed", ["accountId": changedAccountId])
                        // Session's internal UID state is stale after IDLE —
                        // reconnect to guarantee fetch_messages sees new mail
                        _ = await store.reconnectAccount(changedAccountId)
                        await reconcileFocusedFoldersOnIOS(reason: "idle-change", preferredAccountId: changedAccountId, opId: idleOp)
                        await enqueueRefresh(force: true)
                    } else {
                        trace(idleOp, "timeout-no-change")
                    }
                    // If all accounts timed out/no changes, just re-enter IDLE loop.
                } catch {
                    // IDLE not supported or connection error — fall back to polling
                    idleAvailable = false
                    diagnosticsIdleAvailable = false
                }
            }
        }
    }

    func stopBackgroundRefresh() {
        refreshTimer?.cancel()
        refreshTimer = nil
        diagnosticsIdleWatcherRunning = false
    }

    // MARK: - Notifications

    func requestNotificationPermission() async {
        let center = UNUserNotificationCenter.current()
        let current = await center.notificationSettings()
        diagnosticsNotificationStatus = authorizationStatusText(current.authorizationStatus)
        switch current.authorizationStatus {
        case .notDetermined:
            _ = try? await center.requestAuthorization(options: [.alert, .badge, .sound])
            let updated = await center.notificationSettings()
            diagnosticsNotificationStatus = authorizationStatusText(updated.authorizationStatus)
            if updated.authorizationStatus == .denied {
                Self.logger.info("Notifications denied by user")
            }
        case .denied:
            Self.logger.info("Notifications already denied")
        case .authorized, .provisional, .ephemeral:
            break
        @unknown default:
            break
        }
    }

    private func notificationsEnabled() async -> Bool {
        let settings = await UNUserNotificationCenter.current().notificationSettings()
        diagnosticsNotificationStatus = authorizationStatusText(settings.authorizationStatus)
        switch settings.authorizationStatus {
        case .authorized, .provisional, .ephemeral:
            return true
        case .notDetermined, .denied:
            return false
        @unknown default:
            return false
        }
    }

    func refreshDiagnosticsSnapshot() async {
        diagnosticsSessionCount = await store.sessionCount()
        let settings = await UNUserNotificationCenter.current().notificationSettings()
        diagnosticsNotificationStatus = authorizationStatusText(settings.authorizationStatus)
        diagnosticsBundleId = Bundle.main.bundleIdentifier ?? "-"
        diagnosticsAppVersion = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "-"
        diagnosticsBuildNumber = Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? "-"
        #if os(macOS)
        diagnosticsSandboxed = ProcessInfo.processInfo.environment["APP_SANDBOX_CONTAINER_ID"] == nil ? "false" : "true"
        #else
        diagnosticsSandboxed = "true"
        #endif
    }

    private func authorizationStatusText(_ status: UNAuthorizationStatus) -> String {
        switch status {
        case .notDetermined: return "notDetermined"
        case .denied: return "denied"
        case .authorized: return "authorized"
        case .provisional: return "provisional"
        case .ephemeral: return "ephemeral"
        @unknown default: return "unknown"
        }
    }

    /// Compare current unread counts to snapshot, notify if new mail arrived
    private func checkAndNotifyNewMail() async {
        guard await notificationsEnabled() else { return }
        let delta = await store.unreadDeltaSinceBaseline()
        guard delta.totalNew > 0 else { return }

        let content = UNMutableNotificationContent()
        content.sound = .default
        if delta.inboxNew > 0 {
            content.title = "New Mail"
            content.body = delta.inboxNew == 1
                ? "1 new message in Inbox"
                : "\(delta.inboxNew) new messages in Inbox"
        } else {
            content.title = "New Mail"
            content.body = "\(delta.totalNew) new message\(delta.totalNew == 1 ? "" : "s")"
        }

        // Update badge to total unread across all inboxes
        content.badge = NSNumber(value: delta.totalInboxUnread)

        let request = UNNotificationRequest(
            identifier: UUID().uuidString,
            content: content,
            trigger: nil
        )
        try? await UNUserNotificationCenter.current().add(request)
    }

    private func totalInboxUnread() -> Int {
        foldersByAccount.values.flatMap { $0 }
            .filter { $0.name.uppercased() == "INBOX" }
            .reduce(0) { $0 + Int($1.unreadCount) }
    }

    private func updateApplicationBadge() {
        let unread = totalInboxUnread()
        #if os(iOS)
        UNUserNotificationCenter.current().setBadgeCount(unread) { _ in }
        #elseif os(macOS)
        NSApp.dockTile.badgeLabel = unread > 0 ? String(unread) : nil
        #endif
    }

    /// Lightweight refresh for background: reconnect + fetch folder counts only
    func backgroundRefresh() async {
        await store.snapshotUnreadBaseline()
        foldersByAccount = await store.fetchFoldersForAllAccountsWithReconnect()

        await checkAndNotifyNewMail()
        updateApplicationBadge()
    }

    /// iOS background task: use cached folder counts as baseline, connect + fetch live counts, compare
    static func backgroundRefreshWithCachedBaseline() async {
        // Resolve accounts
        guard let accountList = try? ffi_resolve_accounts() else { return }
        let accounts = convertAccounts(accountList)
        guard !accounts.isEmpty else { return }

        // Load cached folder counts as baseline (no IMAP connection needed)
        var previousCounts: [String: UInt32] = [:]  // "mailboxHash-accountId" -> unread
        for account in accounts {
            if let cached = try? await ffi_load_cached_folders(account.id) {
                for i in 0..<cached.folder_count() {
                    if let f = cached.folder_at(i) {
                        let key = "\(f.mailbox_hash)-\(account.id)"
                        previousCounts[key] = f.unread_count
                    }
                }
            }
        }

        // Connect each account and fetch live folder counts
        var liveFolders: [String: [FolderInfo]] = [:]
        for account in accounts {
            guard let session = try? await ffi_connect_account(account.id) else { continue }
            if let folderList = try? await session.fetch_folders() {
                liveFolders[account.id] = convertFolders(folderList, accountId: account.id)
            }
        }

        // Compare live vs cached and notify
        var totalNew: UInt32 = 0
        var inboxNew: UInt32 = 0
        for (accountId, folders) in liveFolders {
            for folder in folders {
                let key = "\(folder.mailboxHash)-\(accountId)"
                let previous = previousCounts[key] ?? 0
                if folder.unreadCount > previous {
                    let delta = folder.unreadCount - previous
                    totalNew += delta
                    if folder.name.uppercased() == "INBOX" {
                        inboxNew += delta
                    }
                }
            }
        }

        guard totalNew > 0 else { return }

        let content = UNMutableNotificationContent()
        content.sound = .default
        if inboxNew > 0 {
            content.title = "New Mail"
            content.body = inboxNew == 1
                ? "1 new message in Inbox"
                : "\(inboxNew) new messages in Inbox"
        } else {
            content.title = "New Mail"
            content.body = "\(totalNew) new message\(totalNew == 1 ? "" : "s")"
        }

        let totalUnread = liveFolders.values.flatMap { $0 }
            .filter { $0.name.uppercased() == "INBOX" }
            .reduce(0) { $0 + Int($1.unreadCount) }
        content.badge = NSNumber(value: totalUnread)

        let request = UNNotificationRequest(
            identifier: UUID().uuidString,
            content: content,
            trigger: nil
        )
        try? await UNUserNotificationCenter.current().add(request)
    }

    #if os(iOS)
    static let backgroundTaskIdentifier = "com.neverlight.mail.refresh"

    static func scheduleBackgroundRefresh() {
        let request = BGAppRefreshTaskRequest(identifier: backgroundTaskIdentifier)
        request.earliestBeginDate = Date(timeIntervalSinceNow: 5 * 60)
        do {
            try BGTaskScheduler.shared.submit(request)
        } catch {
            logger.error("Failed to schedule background refresh: \(error.localizedDescription, privacy: .public)")
        }
    }
    #endif

    // MARK: - Search

    func performSearch(_ query: String, opId: String? = nil) async {
        let op = opId ?? beginOperation("search", ["query": query])
        let trimmed = query.trimmingCharacters(in: .whitespaces)
        guard !trimmed.isEmpty else {
            await clearSearch()
            trace(op, "cleared")
            return
        }

        let ticket = await store.beginSearchTicket()

        isSearching = true
        mailboxPhase = .searching
        selectedMessage = nil
        messageBody = nil

        do {
            let results = try await store.search(query: trimmed, accountHint: selectedFolder?.accountId)
            guard await store.isCurrentSearchTicket(ticket) else {
                trace(op, "discard-stale")
                return
            }
            messages = results
            status = "Search — \(messages.count) result\(messages.count == 1 ? "" : "s")"
            trace(op, "applied", ["count": String(messages.count)])
        } catch {
            guard await store.isCurrentSearchTicket(ticket) else {
                trace(op, "discard-error-stale")
                return
            }
            status = "Search error: \(errorMessage(error))"
            mailboxPhase = .error
            trace(op, "failed", ["error": errorMessage(error)])
        }
        guard await store.isCurrentSearchTicket(ticket) else {
            trace(op, "discard-finalize-stale")
            return
        }
        isSearching = false
        if mailboxPhase != .error {
            mailboxPhase = .idle
        }
    }

    private func apply(snapshot: MailboxSnapshot) {
        accounts = snapshot.accounts
        foldersByAccount = snapshot.foldersByAccount
        messages = snapshot.messages
        selectedFolder = snapshot.selectedFolder
        selectedMessage = snapshot.selectedMessage
        mailboxPhase = snapshot.phase
        status = snapshot.status
    }

    private func projectFolderSelectionTransition(folder: FolderInfo, preserveSelection: Bool) {
        let nextSelectedMessage = preserveSelection ? selectedMessage : nil
        let nextMessages = preserveSelection ? messages : []
        let nextPhase = preserveSelection ? mailboxPhase : .loading
        let nextStatus = preserveSelection ? status : "Loading \(folder.name)..."
        apply(snapshot: MailboxSnapshot(
            accounts: accounts,
            foldersByAccount: foldersByAccount,
            messages: nextMessages,
            selectedFolder: folder,
            selectedMessage: nextSelectedMessage,
            phase: nextPhase,
            status: nextStatus
        ))
        if !preserveSelection {
            messageBody = nil
        }
    }

    private func beginOperation(_ name: String, _ fields: [String: String] = [:]) -> String {
        operationSequence &+= 1
        let opId = "\(name)#\(operationSequence)"
        diagnosticsLastOperationId = opId
        trace(opId, "start", fields)
        return opId
    }

    private func cancelInFlightOperations() async {
        await store.cancelMailboxIntentTasks()
        await store.cancelLifecycleIntentTasks()
        for task in mailboxMutationTasks.values {
            task.cancel()
        }
        mailboxMutationTasks.removeAll()
        for task in mailboxFlagTasks.values {
            task.cancel()
        }
        mailboxFlagTasks.removeAll()
        cancelReconnectTasks()
        refreshWatchdogTask?.cancel()
        refreshWatchdogTask = nil
        refreshInFlightOpId = nil
        diagnosticsRefreshStuck = false
        statusTask?.cancel()
        statusTask = nil
        diagnosticsPersistTask?.cancel()
        diagnosticsPersistTask = nil
        await store.invalidateOperationGenerations()
        await store.resetRefreshLane()
        isSearching = false
        await projectRefreshLaneDiagnostics()
        messageActionGate.reset()
    }

    private func enqueueMailboxMutation(_ operation: @escaping @MainActor @Sendable () async -> Void) {
        let id = UUID()
        let task = Task { @MainActor [weak self] in
            guard let self else { return }
            defer { self.mailboxMutationTasks[id] = nil }
            guard !Task.isCancelled else { return }
            _ = try? await self.store.withMutationLane {
                await operation()
                return true
            }
        }
        mailboxMutationTasks[id] = task
    }

    private func enqueueMailboxFlag(_ operation: @escaping @MainActor @Sendable () async -> Void) {
        let id = UUID()
        let task = Task { @MainActor [weak self] in
            guard let self else { return }
            defer { self.mailboxFlagTasks[id] = nil }
            guard !Task.isCancelled else { return }
            _ = try? await self.store.withFlagLane {
                await operation()
                return true
            }
        }
        mailboxFlagTasks[id] = task
    }

#if DEBUG
    func _debugSetRefreshState(isRefreshing: Bool, refreshPending: Bool, lastStartedAt: Date) async {
        await store.debugSetRefreshLaneState(
            isRefreshing: isRefreshing,
            refreshPending: refreshPending,
            lastStartedAt: lastStartedAt
        )
        await projectRefreshLaneDiagnostics(opId: "refresh-debug-set")
    }

    func _debugIncrementRefreshCompletion() async {
        await store.debugIncrementRefreshCompletionCount()
    }

    func _debugSetRefreshWatchdogThreshold(seconds: Double) {
        refreshStuckThresholdSeconds = max(0.01, seconds)
    }

    func _debugTriggerRefreshWatchdog(opId: String = "refresh-test") async {
        let startedAt = Date()
        refreshInFlightOpId = opId
        await store.debugSetRefreshLaneState(
            isRefreshing: true,
            refreshPending: false,
            lastStartedAt: startedAt
        )
        await projectRefreshLaneDiagnostics(opId: opId)
    }

    func _debugClearRefreshWatchdog() async {
        await store.resetRefreshLane()
        await projectRefreshLaneDiagnostics(opId: "refresh-debug-clear")
    }

    @discardableResult
    func _debugEnforceSelectedFolderCanonicalOrEvict(source: String = "debug", opId: String = "debug-folder-evict") -> Bool {
        enforceSelectedFolderCanonicalOrEvict(source: source, opId: opId)
    }
#endif

    private func projectRefreshLaneDiagnostics(opId: String? = nil) async {
        let lane = await store.refreshLaneSnapshot()
        diagnosticsIsRefreshing = lane.isRefreshing
        diagnosticsRefreshPending = lane.refreshPending
        applyRefreshWatchdogObserver(lane: lane, opId: opId)
    }

    private func applyRefreshWatchdogObserver(lane: MailStoreRefreshLaneSnapshot, opId: String?) {
        guard lane.isRefreshing else {
            diagnosticsRefreshStuck = false
            refreshInFlightOpId = nil
            refreshWatchdogObservedStartAt = .distantPast
            refreshWatchdogTask?.cancel()
            refreshWatchdogTask = nil
            return
        }

        let startedAt = lane.lastStartedAt
        guard startedAt != refreshWatchdogObservedStartAt else { return }
        refreshWatchdogObservedStartAt = startedAt
        diagnosticsRefreshStuck = false
        refreshInFlightOpId = opId ?? refreshInFlightOpId ?? diagnosticsLastOperationId
        refreshWatchdogTask?.cancel()
        let thresholdSeconds = refreshStuckThresholdSeconds
        let observedOp = refreshInFlightOpId ?? "refresh-watchdog"
        refreshWatchdogTask = Task {
            try? await Task.sleep(for: .seconds(thresholdSeconds))
            guard !Task.isCancelled else { return }
            let current = await store.refreshLaneSnapshot()
            guard current.isRefreshing, current.lastStartedAt == startedAt else { return }
            diagnosticsRefreshStuck = true
            diagnosticsRefreshStuckCount += 1
            let elapsedMs = Int(Date().timeIntervalSince(startedAt) * 1000)
            trace(observedOp, "stuck", ["elapsedMs": String(elapsedMs), "thresholdMs": String(Int(thresholdSeconds * 1000))])
            // Force-clear the stuck refresh lane and start a fresh one
            let newGen = await store.forceResetRefreshLane()
            // Project lane diagnostics but preserve the stuck flag — it clears on next successful refresh
            let lane = await store.refreshLaneSnapshot()
            diagnosticsIsRefreshing = lane.isRefreshing
            diagnosticsRefreshPending = lane.refreshPending
            trace(observedOp, "force-cleared", ["newOperationGeneration": String(newGen)])
            await enqueueRefresh(force: true)
        }
    }

    private func resolveFolderSelection(_ folder: FolderInfo) -> FolderInfo? {
        FolderSelectionResolver.resolve(folder, foldersByAccount: foldersByAccount)
    }

    private func beginMessageAction(id: String) -> Bool {
        messageActionGate.begin(id)
    }

    private func endMessageAction(id: String) {
        messageActionGate.end(id)
    }

    private func trace(_ opId: String, _ event: String, _ fields: [String: String] = [:]) {
        let message: String
        if fields.isEmpty {
            message = "[\(opId)] \(event)"
        } else {
            let detail = fields.map { "\($0.key)=\($0.value)" }.sorted().joined(separator: " ")
            message = "[\(opId)] \(event) \(detail)"
        }
        diagnosticsRecentEvents.append(message)
        if diagnosticsRecentEvents.count > 40 {
            diagnosticsRecentEvents.removeFirst(diagnosticsRecentEvents.count - 40)
        }
        scheduleDiagnosticsPersist()
        Self.logger.info("\(message, privacy: .public)")
    }

    private func scheduleDiagnosticsPersist() {
        let snapshot = diagnosticsRecentEvents
        diagnosticsPersistTask?.cancel()
        diagnosticsPersistTask = Task.detached(priority: .utility) {
            try? await Task.sleep(for: .milliseconds(350))
            try? DiagnosticsPersistence.save(events: snapshot)
        }
    }

    func diagnosticsReport() -> String {
        var lines: [String] = []
        lines.append("Neverlight Mail Diagnostics")
        lines.append("scene=\(diagnosticsScenePhase)")
        lines.append("lastOp=\(diagnosticsLastOperationId)")
        lines.append("accounts=\(accounts.count)")
        lines.append("sessions=\(diagnosticsSessionCount)")
        lines.append("folders=\(allFolders.count)")
        lines.append("selected=\(selectedFolder?.name ?? "none")")
        lines.append("messages=\(messages.count)")
        lines.append("phase=\(mailboxPhase.rawValue)")
        lines.append("connecting=\(isConnecting)")
        lines.append("refreshing=\(diagnosticsIsRefreshing)")
        lines.append("idleAvailable=\(diagnosticsIdleAvailable)")
        lines.append("idleRunning=\(diagnosticsIdleWatcherRunning)")
        lines.append("refreshStuck=\(diagnosticsRefreshStuck)")
        lines.append("refreshStuckCount=\(diagnosticsRefreshStuckCount)")
        lines.append("lastRefreshDurationMs=\(diagnosticsLastRefreshDurationMs)")
        lines.append("tocDriftCount=\(diagnosticsTocDriftCount)")
        lines.append("postconditionFailureCount=\(diagnosticsPostconditionFailureCount)")
        lines.append("actionRetryCount=\(diagnosticsActionRetryCount)")
        lines.append("autoReconnectCount=\(diagnosticsReconnectCount)")
        lines.append("smtpSendAttempts=\(diagnosticsSmtpSendAttempts)")
        lines.append("smtpSendSuccessCount=\(diagnosticsSmtpSendSuccessCount)")
        lines.append("smtpSendFailureCount=\(diagnosticsSmtpSendFailureCount)")
        lines.append("lastSmtpSendDurationMs=\(diagnosticsLastSmtpSendDurationMs)")
        if let lastRefresh = diagnosticsLastRefreshAt {
            lines.append("lastRefreshAt=\(lastRefresh)")
        }
        if let lastSync = diagnosticsLastSyncAt {
            lines.append("lastSyncAt=\(lastSync)")
        }
        if let lastSmtpSuccess = diagnosticsLastSmtpSuccessAt {
            lines.append("lastSmtpSuccessAt=\(lastSmtpSuccess)")
        }
        if let lastSmtpFailure = diagnosticsLastSmtpFailureAt {
            lines.append("lastSmtpFailureAt=\(lastSmtpFailure)")
        }
        lines.append("lastSmtpError=\(diagnosticsLastSmtpError)")
        lines.append("notificationAuth=\(diagnosticsNotificationStatus)")
        #if os(iOS)
        lines.append("attachmentShareReady=\(diagnosticsAttachmentShareReady)")
        lines.append("attachmentShareError=\(diagnosticsAttachmentShareError)")
        #endif
        lines.append("bundleId=\(diagnosticsBundleId)")
        lines.append("appVersion=\(diagnosticsAppVersion)")
        lines.append("build=\(diagnosticsBuildNumber)")
        lines.append("sandboxed=\(diagnosticsSandboxed)")
        if let diagnosticsFile = DiagnosticsPersistence.fileURL()?.path {
            lines.append("diagnosticsFile=\(diagnosticsFile)")
        }
        lines.append("status=\(status)")
        lines.append("recentEvents:")
        for event in diagnosticsRecentEvents.suffix(20) {
            lines.append("  \(event)")
        }
        return lines.joined(separator: "\n")
    }

    func clearSearch() async {
        _ = await store.beginSearchGeneration()
        searchQuery = ""
        isSearching = false
        if let folder = selectedFolder {
            await selectFolder(folder)
        }
    }

    // MARK: - FFI Conversions

    nonisolated private static func convertAccounts(_ list: FfiAccountList) -> [AccountInfo] {
        var result: [AccountInfo] = []
        for i in 0..<list.account_count() {
            if let acct = list.account_at(i) {
                result.append(AccountInfo(
                    id: acct.id.toString(),
                    label: acct.label.toString(),
                    imapServer: acct.imap_server.toString(),
                    username: acct.username.toString(),
                    email: acct.email.toString()
                ))
            }
        }
        return result
    }

    nonisolated private static func convertFolders(_ list: FfiFolderList, accountId: String) -> [FolderInfo] {
        var result: [FolderInfo] = []
        for i in 0..<list.folder_count() {
            if let f = list.folder_at(i) {
                result.append(FolderInfo(
                    name: f.name.toString(),
                    path: f.path.toString(),
                    unreadCount: f.unread_count,
                    totalCount: f.total_count,
                    mailboxHash: f.mailbox_hash,
                    accountId: accountId
                ))
            }
        }
        return result.sorted { folderSortKey($0.name) < folderSortKey($1.name) }
    }

    nonisolated private static func folderSortKey(_ name: String) -> (Int, String) {
        let priority: [String: Int] = [
            "INBOX": 0,
            "DRAFTS": 1,
            "SENT": 2, "SENT MAIL": 2, "SENT ITEMS": 2,
            "ARCHIVE": 3,
            "JUNK": 4, "SPAM": 4,
            "TRASH": 5, "DELETED ITEMS": 5,
        ]
        let rank = priority[name.uppercased()] ?? 99
        return (rank, name.lowercased())
    }

    nonisolated private static func convertMessages(_ list: FfiMessageList) -> [MessageInfo] {
        var byKey: [String: MessageInfo] = [:]
        for i in 0..<list.message_count() {
            if let m = list.message_at(i) {
                let message = MessageInfo(
                    id: "\(m.mailbox_hash)-\(m.envelope_hash)-\(m.uid)",
                    uid: m.uid,
                    subject: m.subject.toString(),
                    from: m.from.toString(),
                    to: m.to.toString(),
                    date: m.date.toString(),
                    isRead: m.is_read,
                    isStarred: m.is_starred,
                    hasAttachments: m.has_attachments,
                    threadDepth: m.thread_depth,
                    timestamp: m.timestamp,
                    envelopeHash: m.envelope_hash,
                    mailboxHash: m.mailbox_hash
                )
                let dedupeKey: String
                if m.envelope_hash != 0 {
                    dedupeKey = "e:\(m.mailbox_hash):\(m.envelope_hash)"
                } else {
                    dedupeKey = "u:\(m.mailbox_hash):\(m.uid)"
                }
                if let existing = byKey[dedupeKey] {
                    if message.timestamp >= existing.timestamp {
                        byKey[dedupeKey] = message
                    }
                } else {
                    byKey[dedupeKey] = message
                }
            }
        }
        return byKey.values.sorted { lhs, rhs in
            if lhs.timestamp != rhs.timestamp { return lhs.timestamp > rhs.timestamp }
            if lhs.mailboxHash != rhs.mailboxHash { return lhs.mailboxHash > rhs.mailboxHash }
            return lhs.uid > rhs.uid
        }
    }

    nonisolated private static func convertBody(_ result: MailStoreBodyPayload) -> MessageBody {
        var attachments: [AttachmentInfo] = []
        for info in result.attachments {
            var image: PlatformImage?
            if info.isImage {
                #if os(macOS)
                image = NSImage(data: info.data)
                #else
                image = UIImage(data: info.data)
                #endif
            }

            attachments.append(AttachmentInfo(
                id: info.id,
                filename: info.filename,
                mimeType: info.mimeType,
                dataSize: info.dataSize,
                isImage: info.isImage,
                image: image,
                data: info.data
            ))
        }

        return MessageBody(
            markdown: result.markdown,
            plain: result.plain,
            attachments: attachments
        )
    }
}
