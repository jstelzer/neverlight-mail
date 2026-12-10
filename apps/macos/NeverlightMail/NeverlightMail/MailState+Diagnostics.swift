import Foundation
import OSLog

extension MailState {
    func apply(snapshot: MailboxSnapshot) {
        accounts = snapshot.accounts
        foldersByAccount = snapshot.foldersByAccount
        messages = snapshot.messages
        // An emptied list has nothing to continue.
        if snapshot.messages.isEmpty {
            hasMoreThreads = false
        }
        selectedFolder = snapshot.selectedFolder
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
            trace(
                observedOp, "stuck",
                ["elapsedMs": String(elapsedMs), "thresholdMs": String(Int(thresholdSeconds * 1000))])
            // Force-clear the stuck refresh lane and start a fresh one
            let newGen = await store.forceResetRefreshLane()
            let lane = await store.refreshLaneSnapshot()
            diagnosticsIsRefreshing = lane.isRefreshing
            diagnosticsRefreshPending = lane.refreshPending
            trace(observedOp, "force-cleared", ["newOperationGeneration": String(newGen)])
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
