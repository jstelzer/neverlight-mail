import Foundation
import OSLog

extension MailState {
    func apply(snapshot: MailboxSnapshot) {
        // A connect begun before an account was removed ends after it.
        accounts = snapshot.accounts.filter { !removedAccounts.contains($0.id) }
        foldersByAccount = snapshot.foldersByAccount.filter { !removedAccounts.contains($0.key) }
        messages = snapshot.messages
        // An emptied list has nothing to continue.
        if snapshot.messages.isEmpty {
            hasMoreThreads = false
        }
        selectedFolder = snapshot.selectedFolder.flatMap { removedAccounts.contains($0.accountId) ? nil : $0 }
        selectedMessage = snapshot.selectedMessage
        mailboxPhase = snapshot.phase
        status = snapshot.status
    }

    func projectFolderSelectionTransition(folder: FolderInfo, preserveSelection: Bool) {
        let nextSelectedMessage = preserveSelection ? selectedMessage : nil
        let nextMessages = preserveSelection ? messages : []
        let nextPhase = preserveSelection ? mailboxPhase : .loading
        let nextStatus = preserveSelection ? status : "Loading \(folder.name)..."
        apply(
            snapshot: MailboxSnapshot(
                accounts: accounts,
                foldersByAccount: foldersByAccount,
                messages: nextMessages,
                selectedFolder: folder,
                selectedMessage: nextSelectedMessage,
                phase: nextPhase,
                status: nextStatus
            ))
        if !preserveSelection {
            clearConversation()
        }
    }

    func beginOperation(_ name: String, _ fields: [String: String] = [:]) -> String {
        operationSequence &+= 1
        let opId = "\(name)#\(operationSequence)"
        diagnosticsLastOperationId = opId
        trace(opId, "start", fields)
        return opId
    }

    func cancelInFlightOperations() async {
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
        resetSearchResults()
        await projectRefreshLaneDiagnostics()
        messageActionGate.reset()
    }

    func enqueueMailboxMutation(_ operation: @escaping @MainActor @Sendable () async -> Void) {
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

    func enqueueMailboxFlag(_ operation: @escaping @MainActor @Sendable () async -> Void) {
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
    func _debugSetRefreshLane(_ lane: DebugRefreshLane) async {
        await store.debugSetRefreshLane(lane)
        await projectRefreshLaneDiagnostics(opId: "refresh-debug-set")
    }

    func _debugIncrementRefreshCompletion() async {
        await store.debugIncrementRefreshCompletionCount()
    }

    /// Start a refresh that never ends, and make the watchdog check after
    /// `seconds` with the gate's clock past its stuck time.
    func _debugTriggerStuckRefresh(checkAfter seconds: Double, opId: String = "refresh-test") async {
        refreshWatchdogDelaySeconds = max(0.01, seconds)
        refreshInFlightOpId = opId
        await store.debugSetRefreshLane(.running)
        await store.debugAdvanceRefreshClock(by: ffi_refresh_stuck_after_secs())
        await projectRefreshLaneDiagnostics(opId: opId)
    }

    func _debugClearRefreshWatchdog() async {
        await store.resetRefreshLane()
        await projectRefreshLaneDiagnostics(opId: "refresh-debug-clear")
    }

    @discardableResult
    func _debugEnforceSelectedFolderCanonicalOrEvict(source: String = "debug", opId: String = "debug-folder-evict")
        -> Bool
    {
        enforceSelectedFolderCanonicalOrEvict(source: source, opId: opId)
    }
    #endif

    func projectRefreshLaneDiagnostics(opId: String? = nil) async {
        let lane = await store.refreshLaneSnapshot()
        diagnosticsIsRefreshing = lane.isRefreshing
        diagnosticsRefreshPending = lane.refreshPending
        applyRefreshWatchdogObserver(lane: lane, opId: opId)
    }

    func applyRefreshWatchdogObserver(lane: MailStoreRefreshLaneSnapshot, opId: String?) {
        guard let ticket = lane.runningTicket else {
            diagnosticsRefreshStuck = false
            refreshInFlightOpId = nil
            refreshWatchdogObservedTicket = nil
            refreshWatchdogTask?.cancel()
            refreshWatchdogTask = nil
            return
        }
        guard ticket != refreshWatchdogObservedTicket else { return }
        refreshWatchdogObservedTicket = ticket
        diagnosticsRefreshStuck = false
        refreshInFlightOpId = opId ?? refreshInFlightOpId ?? diagnosticsLastOperationId
        refreshWatchdogTask?.cancel()
        let delaySeconds = refreshWatchdogDelaySeconds
        let observedOp = refreshInFlightOpId ?? "refresh-watchdog"
        let startedAt = lane.lastStartedAt
        refreshWatchdogTask = Task {
            try? await Task.sleep(for: .seconds(delaySeconds))
            guard !Task.isCancelled else { return }
            // The gate decides (core policy, #17); a forced request then
            // abandons the stuck refresh and starts another.
            guard await store.refreshIsStuck(ticket: ticket) else { return }
            diagnosticsRefreshStuck = true
            let elapsedMs = Int(Date().timeIntervalSince(startedAt) * 1000)
            trace(observedOp, "stuck", ["elapsedMs": String(elapsedMs), "ticket": String(ticket)])
            await enqueueRefresh(force: true)
        }
    }

    func resolveFolderSelection(_ folder: FolderInfo) -> FolderInfo? {
        FolderSelectionResolver.resolve(folder, foldersByAccount: foldersByAccount)
    }

    func beginMessageAction(id: String) -> Bool {
        messageActionGate.begin(id)
    }

    func endMessageAction(id: String) {
        messageActionGate.end(id)
    }

    func trace(_ opId: String, _ event: String, _ fields: [String: String] = [:]) {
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

    func scheduleDiagnosticsPersist() {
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
        lines.append("backfillActive=\(diagnosticsBackfillActive)")
        lines.append("backfillPaused=\(diagnosticsBackfillPaused)")
        lines.append("idleAvailable=\(diagnosticsIdleAvailable)")
        lines.append("idleRunning=\(diagnosticsIdleWatcherRunning)")
        lines.append("refreshStuck=\(diagnosticsRefreshStuck)")
        lines.append("refreshStuckCount=\(diagnosticsRefreshStuckCount)")
        lines.append("lastRefreshDurationMs=\(diagnosticsLastRefreshDurationMs)")
        lines.append("tocDriftCount=\(diagnosticsTocDriftCount)")
        lines.append("postconditionFailureCount=\(diagnosticsPostconditionFailureCount)")
        lines.append("actionRetryCount=\(diagnosticsActionRetryCount)")
        lines.append("reconnecting=\(reconnectTasks.count)")
        lines.append("autoReconnectCount=\(diagnosticsReconnectCount)")
        lines.append("sendAttempts=\(diagnosticsSendAttempts)")
        lines.append("sendSuccessCount=\(diagnosticsSendSuccessCount)")
        lines.append("sendFailureCount=\(diagnosticsSendFailureCount)")
        lines.append("lastSendDurationMs=\(diagnosticsLastSendDurationMs)")
        if let lastRefresh = diagnosticsLastRefreshAt {
            lines.append("lastRefreshAt=\(lastRefresh)")
        }
        if let lastSync = diagnosticsLastSyncAt {
            lines.append("lastSyncAt=\(lastSync)")
        }
        if let lastSmtpSuccess = diagnosticsLastSendSuccessAt {
            lines.append("lastSendSuccessAt=\(lastSmtpSuccess)")
        }
        if let lastSmtpFailure = diagnosticsLastSendFailureAt {
            lines.append("lastSendFailureAt=\(lastSmtpFailure)")
        }
        lines.append("lastSendError=\(diagnosticsLastSendError)")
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
}
