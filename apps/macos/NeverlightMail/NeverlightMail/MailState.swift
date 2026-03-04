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
    private var isRefreshing: Bool = false
    private var folderSelectionGeneration: UInt64 = 0
    private var messageSelectionGeneration: UInt64 = 0
    private var searchGeneration: UInt64 = 0
    private var statusTask: Task<Void, Never>?
    private var folderSelectionTask: Task<Void, Never>?
    private var messageSelectionTask: Task<Void, Never>?
    private var searchTask: Task<Void, Never>?
    private var refreshTask: Task<Void, Never>?
    private var scenePhaseTask: Task<Void, Never>?
    private var reconnectTask: Task<Void, Never>?
    private var submitSetupTask: Task<Void, Never>?
    private var submitPasswordTask: Task<Void, Never>?
    private var sendComposeTask: Task<Void, Never>?
    private var mailboxMutationTask: Task<Void, Never>?
    private var mailboxFlagTask: Task<Void, Never>?
    private var diagnosticsRefreshTask: Task<Void, Never>?
    private var operationSequence: UInt64 = 0
    private var hasPerformedInitialConnect = false
    private var refreshPending = false
    private var refreshCompletionCount: UInt64 = 0
    private var lastRefreshStartedAt: Date = .distantPast
    private let minRefreshInterval: TimeInterval = 1.5
    private static let logger = Logger(subsystem: "com.neverlight.mail", category: "mailstate")
    private var messageActionGate = MessageActionGate()
    private var diagnosticsPersistTask: Task<Void, Never>?
    private var unreadDeltaTask: Task<Void, Never>?
    private var refreshWatchdogTask: Task<Void, Never>?
    private var refreshInFlightOpId: String?
    private var refreshStuckThresholdSeconds: Double = 8.0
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
        searchTask?.cancel()
        searchGeneration &+= 1
        isSearching = false
        searchQuery = ""
        folderSelectionTask?.cancel()
        folderSelectionTask = Task { await selectFolder(folder, opId: opId) }
    }

    func requestMessageSelection(_ message: MessageInfo) {
        let opId = beginOperation(
            "select-message",
            ["id": message.id, "mailboxHash": String(message.mailboxHash)]
        )
        messageSelectionTask?.cancel()
        messageSelectionTask = Task { await selectMessage(message, opId: opId) }
    }

    func requestSearch(_ query: String) {
        let opId = beginOperation("search", ["query": query])
        folderSelectionTask?.cancel()
        searchTask?.cancel()
        searchTask = Task { await performSearch(query, opId: opId) }
    }

    func requestRefresh(force: Bool = false) {
        _ = enqueueRefresh(force: force)
    }

    func requestRefreshAndWait(force: Bool = false) async {
        let baseline = refreshCompletionCount
        let decision = enqueueRefresh(force: force)
        let required = RefreshAwaitPlanner.requiredCompletions(for: decision)
        guard required > 0 else { return }
        let target = baseline + required
        while refreshCompletionCount < target {
            if Task.isCancelled {
                return
            }
            if !isRefreshing, !refreshPending, refreshCompletionCount > baseline {
                return
            }
            try? await Task.sleep(for: .milliseconds(20))
        }
    }

    @discardableResult
    private func enqueueRefresh(force: Bool) -> RefreshRequestDecision {
        let opId = beginOperation("refresh")
        let decision = RefreshPolicy.decideRequest(
            isRefreshing: isRefreshing,
            force: force,
            lastStartedAt: lastRefreshStartedAt,
            minInterval: minRefreshInterval,
            now: Date()
        )
        switch decision {
        case .queued:
            refreshPending = true
            diagnosticsRefreshPending = true
            trace(opId, "queued-while-refreshing")
            return decision
        case let .throttled(elapsed):
            trace(opId, "throttled", ["elapsed": String(format: "%.2f", elapsed)])
            return decision
        case .startNow:
            break
        }
        refreshTask?.cancel()
        refreshTask = Task { await refresh(opId: opId) }
        return decision
    }

    func requestScenePhase(_ phase: ScenePhase) {
        scenePhaseTask?.cancel()
        scenePhaseTask = Task { await handleScenePhase(phase) }
    }

    func requestReconnect() {
        reconnectTask?.cancel()
        reconnectTask = Task { await reconnect() }
    }

    func requestSubmitSetup() {
        submitSetupTask?.cancel()
        submitSetupTask = Task { await submitSetup() }
    }

    func requestSubmitPassword() {
        submitPasswordTask?.cancel()
        submitPasswordTask = Task { await submitPassword() }
    }

    func requestSendCompose() {
        sendComposeTask?.cancel()
        sendComposeTask = Task { await sendCompose() }
    }

    func requestRefreshDiagnosticsSnapshot() {
        diagnosticsRefreshTask?.cancel()
        diagnosticsRefreshTask = Task { await refreshDiagnosticsSnapshot() }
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
        cancelInFlightOperations()
        isConnecting = true
        defer { isConnecting = false }

        status = "Resolving accounts..."
        do {
            let result = try await store.connectAll()
            trace(op, "resolved-accounts", ["count": String(result.accounts.count)])
            accounts = result.accounts
            foldersByAccount = result.foldersByAccount
            selectedFolder = result.selectedFolder
            selectedMessage = nil
            messageBody = nil
            messages = []

            guard !accounts.isEmpty else {
                updateApplicationBadge()
                status = "No accounts configured"
                trace(op, "no-accounts")
                hasPerformedInitialConnect = true
                return
            }

            let count = await store.sessionCount()
            diagnosticsSessionCount = count
            let totalFolders = foldersByAccount.values.reduce(0) { $0 + $1.count }
            if let lastError = result.errors.last {
                status = lastError
                trace(op, "partial-failure", ["error": lastError])
            } else {
                status = "Connected — \(count) account\(count == 1 ? "" : "s"), \(totalFolders) folders"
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
            cancelInFlightOperations()
            autoReadTask?.cancel()
            autoReadTask = nil
        case .background:
            diagnosticsScenePhase = "background"
            trace(beginOperation("lifecycle"), "background")
            stopBackgroundRefresh()
            cancelInFlightOperations()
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

    func selectFolder(_ folder: FolderInfo, preserveSelection: Bool = false, opId: String? = nil) async {
        let op = opId ?? beginOperation(
            "select-folder",
            ["folder": folder.name, "mailboxHash": String(folder.mailboxHash), "accountId": folder.accountId]
        )
        folderSelectionGeneration &+= 1
        let generation = folderSelectionGeneration
        selectedFolder = folder
        if !preserveSelection {
            selectedMessage = nil
            messageBody = nil
            messages = []
        }

        // Load cached messages first for instant display
        let cached = await store.loadCachedMessages(accountId: folder.accountId, mailboxHash: folder.mailboxHash)
        if !cached.isEmpty {
            guard generation == folderSelectionGeneration, selectedFolder?.id == folder.id else {
                trace(op, "discard-cached-stale")
                return
            }
            applyFolderTOC(cached, source: "cache", preserveSelection: preserveSelection, opId: op)
        }

        // Fetch live messages (updates cache transparently)
        do {
            let msgList = try await store.fetchMessages(accountId: folder.accountId, mailboxHash: folder.mailboxHash)
            guard generation == folderSelectionGeneration, selectedFolder?.id == folder.id else {
                trace(op, "discard-live-stale")
                return
            }
            if !cached.isEmpty, TocReconciler.didDrift(cached: cached, live: msgList) {
                diagnosticsTocDriftCount += 1
                trace(op, "toc-reconciled-imap-over-cache", ["cached": String(cached.count), "imap": String(msgList.count)])
            }
            applyFolderTOC(msgList, source: "imap", preserveSelection: preserveSelection, opId: op)
        } catch {
            guard generation == folderSelectionGeneration, selectedFolder?.id == folder.id else {
                trace(op, "discard-error-stale")
                return
            }
            // Session likely went stale — try reconnecting once
            if await store.reconnectAccount(folder.accountId) {
                do {
                    let msgList = try await store.fetchMessages(accountId: folder.accountId, mailboxHash: folder.mailboxHash)
                    guard generation == folderSelectionGeneration, selectedFolder?.id == folder.id else {
                        trace(op, "discard-reconnect-stale")
                        return
                    }
                    if !cached.isEmpty, TocReconciler.didDrift(cached: cached, live: msgList) {
                        diagnosticsTocDriftCount += 1
                        trace(op, "toc-reconciled-imap-over-cache", ["cached": String(cached.count), "imap": String(msgList.count)])
                    }
                    applyFolderTOC(msgList, source: "imap", preserveSelection: preserveSelection, opId: op)
                    trace(op, "live-applied-after-reconnect", ["count": String(messages.count)])
                    return
                } catch {
                    // Reconnect succeeded but fetch still failed
                }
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
        messageSelectionGeneration &+= 1
        let generation = messageSelectionGeneration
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
            guard generation == messageSelectionGeneration, selectedMessage?.id == message.id else {
                trace(op, "discard-body-stale")
                return
            }
            messageBody = Self.convertBody(payload)
        } catch {
            guard generation == messageSelectionGeneration, selectedMessage?.id == message.id else {
                trace(op, "discard-error-stale")
                return
            }
            messageBody = MessageBody(
                markdown: "",
                plain: "Failed to load body: \(errorMessage(error))",
                attachments: []
            )
            trace(op, "failed", ["error": errorMessage(error)])
        }
        guard generation == messageSelectionGeneration, selectedMessage?.id == message.id else {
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

    /// Mark a message as read (no toggle) and update sidebar counts
    private func markRead(_ message: MessageInfo) async {
        guard !message.isRead else { return }
        guard beginMessageAction(id: "read:\(message.id)") else { return }
        defer { endMessageAction(id: "read:\(message.id)") }
        let sourceAccountId = accountIdForMailbox(message.mailboxHash)
        do {
            try await store.setFlag(
                accountHint: sourceAccountId,
                mailboxHash: message.mailboxHash,
                envelopeHash: message.envelopeHash,
                flag: "seen",
                value: true
            )
            if let idx = messages.firstIndex(where: { $0.id == message.id }) {
                let m = messages[idx]
                messages[idx] = MessageInfo(
                    id: m.id, uid: m.uid, subject: m.subject, from: m.from,
                    to: m.to, date: m.date, isRead: true, isStarred: m.isStarred,
                    hasAttachments: m.hasAttachments, threadDepth: m.threadDepth,
                    timestamp: m.timestamp, envelopeHash: m.envelopeHash,
                    mailboxHash: m.mailboxHash
                )
                if selectedMessage?.id == message.id {
                    selectedMessage = messages[idx]
                }
            }
            adjustUnreadCount(accountId: sourceAccountId, mailboxHash: message.mailboxHash, delta: -1)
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

    // MARK: - Sidebar Unread Counts

    private func adjustUnreadCount(accountId: String?, mailboxHash: UInt64, delta: Int32) {
        let resolvedAccountId: String? = {
            if let accountId,
               foldersByAccount[accountId]?.contains(where: { $0.mailboxHash == mailboxHash }) == true {
                return accountId
            }
            return foldersByAccount.first { _, folders in
                folders.contains(where: { $0.mailboxHash == mailboxHash })
            }?.key
        }()

        guard let accountId = resolvedAccountId else { return }
        guard var folders = foldersByAccount[accountId] else { return }
        if let idx = folders.firstIndex(where: { $0.mailboxHash == mailboxHash }) {
            let newCount = Int32(folders[idx].unreadCount) + delta
            folders[idx].unreadCount = UInt32(max(0, newCount))
            foldersByAccount[accountId] = folders
            enqueueUnreadDelta(accountId: accountId, mailboxHash: mailboxHash, delta: delta)
            // Keep selectedFolder in sync
            if selectedFolder?.mailboxHash == mailboxHash && selectedFolder?.accountId == accountId {
                selectedFolder = folders[idx]
            }
            updateApplicationBadge()
        }
    }

    private func accountIdForMailbox(_ mailboxHash: UInt64) -> String? {
        foldersByAccount.first { _, folders in
            folders.contains(where: { $0.mailboxHash == mailboxHash })
        }?.key
    }

    private func trashFolder(for mailboxHash: UInt64) -> FolderInfo? {
        guard let accountId = accountIdForMailbox(mailboxHash),
              let folders = foldersByAccount[accountId] else {
            return nil
        }
        return folders.first { folder in
            let upper = folder.name.uppercased()
            return upper == "TRASH" || upper == "DELETED ITEMS" || upper == "[GMAIL]/TRASH"
        }
    }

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

    private func verifyMessageRemovedFromSourceTOC(
        _ message: MessageInfo,
        sourceAccountId: String?,
        action: String,
        opId: String
    ) async {
        guard let sourceAccountId else {
            trace(opId, "postcondition-skipped", ["action": action, "reason": "no-source-account"])
            return
        }
        try? await Task.sleep(for: .milliseconds(200))
        do {
            let sourceTOC = try await store.fetchMessages(accountId: sourceAccountId, mailboxHash: message.mailboxHash)
            if MessagePostconditionEvaluator.evaluate(message: message, sourceTOC: sourceTOC) == .removed {
                trace(opId, "postcondition-ok", ["action": action])
                return
            }
            diagnosticsPostconditionFailureCount += 1
            trace(opId, "postcondition-failed", ["action": action, "messageId": message.id])
            if selectedFolder?.accountId == sourceAccountId, selectedFolder?.mailboxHash == message.mailboxHash {
                applyFolderTOC(sourceTOC, source: "imap", preserveSelection: true, opId: opId)
            }
            presentActionError(
                title: "\(action.capitalized) not confirmed",
                message: "Server still reports this message in the source folder. Refreshed from IMAP.",
                retry: action == "delete" ? .delete(message) : nil
            )
            requestRefresh(force: true)
        } catch {
            trace(opId, "postcondition-check-failed", ["action": action, "error": errorMessage(error)])
        }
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
                applyFolderTOC(liveTOC, source: "imap", preserveSelection: true, opId: opId)
            } else {
                trace(opId, "folder-reconciled-cache-only", ["folder": folder.name, "reason": reason])
            }
        } catch {
            trace(opId, "folder-reconcile-failed", ["folder": folder.name, "reason": reason, "error": errorMessage(error)])
        }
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
        let sourceAccountId = accountIdForMailbox(message.mailboxHash)
        do {
            try await store.moveMessage(
                accountId: destination.accountId,
                envelopeHash: message.envelopeHash,
                sourceMailboxHash: message.mailboxHash,
                destinationMailboxHash: destination.mailboxHash
            )
            messages.removeAll { $0.id == message.id }
            if selectedMessage?.id == message.id {
                selectedMessage = nil
                messageBody = nil
            }
            if !message.isRead {
                adjustUnreadCount(accountId: sourceAccountId, mailboxHash: message.mailboxHash, delta: -1)
                adjustUnreadCount(accountId: destination.accountId, mailboxHash: destination.mailboxHash, delta: 1)
            }
            setTransientStatus("Moved to \(destination.name)")
            await verifyMessageRemovedFromSourceTOC(
                message,
                sourceAccountId: sourceAccountId,
                action: "move",
                opId: beginOperation("post-move-verify", ["messageId": message.id])
            )
        } catch {
            status = "Move failed: \(errorMessage(error))"
            presentActionError(
                title: "Move failed",
                message: errorMessage(error),
                retry: .move(message, destination)
            )
        }
    }

    func deleteMessage(_ message: MessageInfo) async {
        let actionId = "delete:\(message.id)"
        guard beginMessageAction(id: actionId) else { return }
        defer { endMessageAction(id: actionId) }
        let sourceAccountId = accountIdForMailbox(message.mailboxHash)
        if let trash = trashFolder(for: message.mailboxHash), message.mailboxHash != trash.mailboxHash {
            await moveMessage(message, to: trash)
        } else {
            do {
                try await store.setFlag(
                    accountHint: sourceAccountId,
                    mailboxHash: message.mailboxHash,
                    envelopeHash: message.envelopeHash,
                    flag: "deleted",
                    value: true
                )
                messages.removeAll { $0.id == message.id }
                if selectedMessage?.id == message.id {
                    selectedMessage = nil
                    messageBody = nil
                }
                if !message.isRead {
                    adjustUnreadCount(accountId: sourceAccountId, mailboxHash: message.mailboxHash, delta: -1)
                }
                setTransientStatus("Message deleted")
                await verifyMessageRemovedFromSourceTOC(
                    message,
                    sourceAccountId: sourceAccountId,
                    action: "delete",
                    opId: beginOperation("post-delete-verify", ["messageId": message.id])
                )
            } catch {
                status = "Delete failed: \(errorMessage(error))"
                presentActionError(
                    title: "Delete failed",
                    message: errorMessage(error),
                    retry: .delete(message)
                )
            }
        }
    }

    func toggleRead(_ message: MessageInfo) async {
        let actionId = "toggle-read:\(message.id)"
        guard beginMessageAction(id: actionId) else { return }
        defer { endMessageAction(id: actionId) }
        let newValue = !message.isRead
        let sourceAccountId = accountIdForMailbox(message.mailboxHash)
        do {
            try await store.setFlag(
                accountHint: sourceAccountId,
                mailboxHash: message.mailboxHash,
                envelopeHash: message.envelopeHash,
                flag: "seen",
                value: newValue
            )
            if let idx = messages.firstIndex(where: { $0.id == message.id }) {
                let m = messages[idx]
                messages[idx] = MessageInfo(
                    id: m.id, uid: m.uid, subject: m.subject, from: m.from,
                    to: m.to, date: m.date, isRead: newValue, isStarred: m.isStarred,
                    hasAttachments: m.hasAttachments, threadDepth: m.threadDepth,
                    timestamp: m.timestamp, envelopeHash: m.envelopeHash,
                    mailboxHash: m.mailboxHash
                )
                if selectedMessage?.id == message.id {
                    selectedMessage = messages[idx]
                }
            }
            adjustUnreadCount(
                accountId: sourceAccountId,
                mailboxHash: message.mailboxHash,
                delta: newValue ? -1 : 1
            )
        } catch {
            status = "Flag update failed: \(errorMessage(error))"
        }
    }

    func toggleStar(_ message: MessageInfo) async {
        let actionId = "toggle-star:\(message.id)"
        guard beginMessageAction(id: actionId) else { return }
        defer { endMessageAction(id: actionId) }
        let newValue = !message.isStarred
        let sourceAccountId = accountIdForMailbox(message.mailboxHash)
        do {
            try await store.setFlag(
                accountHint: sourceAccountId,
                mailboxHash: message.mailboxHash,
                envelopeHash: message.envelopeHash,
                flag: "flagged",
                value: newValue
            )
            if let idx = messages.firstIndex(where: { $0.id == message.id }) {
                let m = messages[idx]
                messages[idx] = MessageInfo(
                    id: m.id, uid: m.uid, subject: m.subject, from: m.from,
                    to: m.to, date: m.date, isRead: m.isRead, isStarred: newValue,
                    hasAttachments: m.hasAttachments, threadDepth: m.threadDepth,
                    timestamp: m.timestamp, envelopeHash: m.envelopeHash,
                    mailboxHash: m.mailboxHash
                )
                if selectedMessage?.id == message.id {
                    selectedMessage = messages[idx]
                }
            }
        } catch {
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

        isSending = true
        defer { isSending = false }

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
            isComposing = false
            setTransientStatus("Message sent")
        } catch {
            status = "Send failed: \(errorMessage(error))"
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
        guard !isRefreshing else {
            refreshPending = true
            diagnosticsRefreshPending = true
            trace(op, "queued-reentrant")
            return
        }
        isRefreshing = true
        diagnosticsIsRefreshing = true
        let startedAt = Date()
        lastRefreshStartedAt = startedAt
        refreshInFlightOpId = op
        diagnosticsRefreshStuck = false
        refreshWatchdogTask?.cancel()
        refreshWatchdogTask = Task {
            try? await Task.sleep(for: .seconds(refreshStuckThresholdSeconds))
            guard !Task.isCancelled else { return }
            guard isRefreshing, refreshInFlightOpId == op else { return }
            diagnosticsRefreshStuck = true
            diagnosticsRefreshStuckCount += 1
            let elapsedMs = Int(Date().timeIntervalSince(startedAt) * 1000)
            trace(op, "stuck", ["elapsedMs": String(elapsedMs), "thresholdMs": String(Int(refreshStuckThresholdSeconds * 1000))])
        }
        defer {
            let runQueuedRefreshAfterFinalize = refreshPending
            refreshPending = false
            diagnosticsRefreshPending = false
            diagnosticsIsRefreshing = false
            isRefreshing = false
            diagnosticsRefreshStuck = false
            refreshInFlightOpId = nil
            refreshWatchdogTask?.cancel()
            refreshWatchdogTask = nil
            diagnosticsLastRefreshDurationMs = Int(Date().timeIntervalSince(startedAt) * 1000)
            refreshCompletionCount &+= 1
            if runQueuedRefreshAfterFinalize {
                requestRefresh(force: true)
            }
        }

        await store.snapshotUnreadBaseline()
        // Fetch folder counts first — this sends LIST/STATUS which syncs
        // server-side state after IDLE, so subsequent message fetch sees new mail
        foldersByAccount = await store.fetchFoldersForAllAccounts()
        if let folder = selectedFolder {
            guard let canonicalFolder = resolveFolderSelection(folder) else {
                selectedFolder = nil
                selectedMessage = nil
                messageBody = nil
                messages = []
                status = "Selected folder no longer exists on server"
                trace(op, "selected-folder-missing", ["folder": folder.name, "accountId": folder.accountId])
                return
            }
            selectedFolder = canonicalFolder
            await selectFolder(canonicalFolder, preserveSelection: true, opId: op)
        }
        await checkAndNotifyNewMail()
        updateApplicationBadge()
        trace(op, "completed", ["durationMs": String(diagnosticsLastRefreshDurationMs)])
    }

    func reconnect() async {
        stopBackgroundRefresh()
        cancelInFlightOperations()
        idleAvailable = true
        diagnosticsIdleAvailable = true
        await store.clearAll()
        diagnosticsSessionCount = 0
        foldersByAccount = [:]
        accounts = []
        messages = []
        selectedFolder = nil
        selectedMessage = nil
        messageBody = nil
        status = "Reconnecting..."
        await connect()
    }

    private var idleAvailable: Bool = true

    func startIdleWatch() {
        refreshTimer?.cancel()
        diagnosticsIdleWatcherRunning = true
        refreshTimer = Task {
            while !Task.isCancelled {
                guard idleAvailable else {
                    // Fallback: 60s polling when IDLE is not supported
                    try? await Task.sleep(for: .seconds(60))
                    guard !Task.isCancelled else { break }
                    await refresh()
                    continue
                }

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
                        await refresh(opId: idleOp)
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

        searchGeneration &+= 1
        let generation = searchGeneration

        isSearching = true
        selectedMessage = nil
        messageBody = nil

        do {
            let results = try await store.search(query: trimmed, accountHint: selectedFolder?.accountId)
            guard generation == searchGeneration else {
                trace(op, "discard-stale")
                return
            }
            messages = results
            status = "Search — \(messages.count) result\(messages.count == 1 ? "" : "s")"
            trace(op, "applied", ["count": String(messages.count)])
        } catch {
            guard generation == searchGeneration else {
                trace(op, "discard-error-stale")
                return
            }
            status = "Search error: \(errorMessage(error))"
            trace(op, "failed", ["error": errorMessage(error)])
        }
        guard generation == searchGeneration else {
            trace(op, "discard-finalize-stale")
            return
        }
        isSearching = false
    }

    private func beginOperation(_ name: String, _ fields: [String: String] = [:]) -> String {
        operationSequence &+= 1
        let opId = "\(name)#\(operationSequence)"
        diagnosticsLastOperationId = opId
        trace(opId, "start", fields)
        return opId
    }

    private func cancelInFlightOperations() {
        folderSelectionTask?.cancel()
        folderSelectionTask = nil
        messageSelectionTask?.cancel()
        messageSelectionTask = nil
        searchTask?.cancel()
        searchTask = nil
        refreshTask?.cancel()
        refreshTask = nil
        scenePhaseTask?.cancel()
        scenePhaseTask = nil
        reconnectTask?.cancel()
        reconnectTask = nil
        submitSetupTask?.cancel()
        submitSetupTask = nil
        submitPasswordTask?.cancel()
        submitPasswordTask = nil
        sendComposeTask?.cancel()
        sendComposeTask = nil
        mailboxMutationTask?.cancel()
        mailboxMutationTask = nil
        mailboxFlagTask?.cancel()
        mailboxFlagTask = nil
        diagnosticsRefreshTask?.cancel()
        diagnosticsRefreshTask = nil
        unreadDeltaTask?.cancel()
        unreadDeltaTask = nil
        refreshWatchdogTask?.cancel()
        refreshWatchdogTask = nil
        refreshInFlightOpId = nil
        diagnosticsRefreshStuck = false
        statusTask?.cancel()
        statusTask = nil
        diagnosticsPersistTask?.cancel()
        diagnosticsPersistTask = nil
        folderSelectionGeneration &+= 1
        messageSelectionGeneration &+= 1
        searchGeneration &+= 1
        isSearching = false
        refreshPending = false
        diagnosticsRefreshPending = false
        messageActionGate.reset()
    }

    private func enqueueMailboxMutation(_ operation: @escaping @MainActor () async -> Void) {
        let previous = mailboxMutationTask
        mailboxMutationTask = Task {
            _ = await previous?.result
            guard !Task.isCancelled else { return }
            await operation()
        }
    }

    private func enqueueMailboxFlag(_ operation: @escaping @MainActor () async -> Void) {
        let previous = mailboxFlagTask
        mailboxFlagTask = Task {
            _ = await previous?.result
            guard !Task.isCancelled else { return }
            await operation()
        }
    }

    private func enqueueUnreadDelta(accountId: String, mailboxHash: UInt64, delta: Int32) {
        let previous = unreadDeltaTask
        unreadDeltaTask = Task {
            _ = await previous?.result
            guard !Task.isCancelled else { return }
            await store.applyUnreadDelta(accountId: accountId, mailboxHash: mailboxHash, delta: delta)
        }
    }

#if DEBUG
    func _debugSetRefreshState(isRefreshing: Bool, refreshPending: Bool, lastStartedAt: Date) {
        self.isRefreshing = isRefreshing
        self.diagnosticsIsRefreshing = isRefreshing
        self.refreshPending = refreshPending
        self.diagnosticsRefreshPending = refreshPending
        self.lastRefreshStartedAt = lastStartedAt
    }

    func _debugIncrementRefreshCompletion() {
        refreshCompletionCount &+= 1
    }

    func _debugSetRefreshWatchdogThreshold(seconds: Double) {
        refreshStuckThresholdSeconds = max(0.01, seconds)
    }

    func _debugTriggerRefreshWatchdog(opId: String = "refresh-test") {
        let startedAt = Date()
        isRefreshing = true
        diagnosticsIsRefreshing = true
        refreshInFlightOpId = opId
        diagnosticsRefreshStuck = false
        refreshWatchdogTask?.cancel()
        refreshWatchdogTask = Task {
            try? await Task.sleep(for: .seconds(refreshStuckThresholdSeconds))
            guard !Task.isCancelled else { return }
            guard isRefreshing, refreshInFlightOpId == opId else { return }
            diagnosticsRefreshStuck = true
            diagnosticsRefreshStuckCount += 1
            let elapsedMs = Int(Date().timeIntervalSince(startedAt) * 1000)
            trace(opId, "stuck", ["elapsedMs": String(elapsedMs), "thresholdMs": String(Int(refreshStuckThresholdSeconds * 1000))])
        }
    }

    func _debugClearRefreshWatchdog() {
        refreshWatchdogTask?.cancel()
        refreshWatchdogTask = nil
        refreshInFlightOpId = nil
        diagnosticsRefreshStuck = false
        isRefreshing = false
        diagnosticsIsRefreshing = false
    }
#endif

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
        searchGeneration &+= 1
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
