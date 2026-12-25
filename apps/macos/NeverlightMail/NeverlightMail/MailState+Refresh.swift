import Foundation

extension MailState {
    /// Show a transient status message that reverts to connected status after 3 seconds
    func setTransientStatus(_ message: String) {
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

    /// `accountId`: the account a push named; only its folders are fetched.
    /// Nil fetches every account's.
    func refresh(opId: String? = nil, changedTypes: String? = nil, accountId: String? = nil) async {
        let op = opId ?? beginOperation("refresh")
        let ticket = await store.beginOperationTicket()
        await projectRefreshLaneDiagnostics(opId: op)
        mailboxPhase = .refreshing
        let lane = await store.refreshLaneSnapshot()
        let refreshTicket = lane.runningTicket
        let startedAt = lane.lastStartedAt

        await store.pauseBackfill()
        diagnosticsBackfillPaused = true

        func finalizeRefresh(runQueuedRefreshAfterFinalize: Bool) async {
            await store.resumeBackfill()
            diagnosticsBackfillPaused = false
            await projectRefreshLaneDiagnostics()
            diagnosticsLastRefreshDurationMs = Int(Date().timeIntervalSince(startedAt) * 1000)
            mailboxPhase = status.hasPrefix("Error") ? .error : .idle
            if runQueuedRefreshAfterFinalize {
                _ = await enqueueRefresh(force: true)
            }
        }

        // Skip folder sync when push tells us only emails changed.
        // Mailbox/changes is a separate round trip we can avoid in the common case.
        // `*`: the push stream reopened, so anything may have changed (#257).
        let skipFolderSync = changedTypes.map { !$0.contains("Mailbox") && !$0.contains("*") } ?? false

        await store.snapshotUnreadBaseline()
        if !skipFolderSync {
            foldersByAccount = await store.fetchFoldersWithReconnect(only: accountId)
        }
        guard await store.isCurrentOperationTicket(ticket) else {
            let runQueuedRefreshAfterFinalize = await store.completeRefreshCycle(ticket: refreshTicket)
            await finalizeRefresh(runQueuedRefreshAfterFinalize: runQueuedRefreshAfterFinalize)
            trace(op, "discard-stale-operation")
            return
        }
        // New mail is told from the folders' unread counts, which are in
        // now: the reloads below don't wait in front of the notification.
        await checkAndNotifyNewMail()
        updateApplicationBadge()
        if selectedFolder != nil {
            guard enforceSelectedFolderCanonicalOrEvict(source: "refresh", opId: op),
                let canonicalFolder = selectedFolder
            else {
                let runQueuedRefreshAfterFinalize = await store.completeRefreshCycle(ticket: refreshTicket)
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
            let runQueuedRefreshAfterFinalize = await store.completeRefreshCycle(ticket: refreshTicket)
            await finalizeRefresh(runQueuedRefreshAfterFinalize: runQueuedRefreshAfterFinalize)
            trace(op, "no-sessions-fast-fail")
            return
        }
        guard await store.isCurrentOperationTicket(ticket) else {
            let runQueuedRefreshAfterFinalize = await store.completeRefreshCycle(ticket: refreshTicket)
            await finalizeRefresh(runQueuedRefreshAfterFinalize: runQueuedRefreshAfterFinalize)
            trace(op, "discard-stale-operation")
            return
        }
        await reconcileSelectedFolderIfUnreadLeadsTOC(opId: op)
        guard await store.isCurrentOperationTicket(ticket) else {
            let runQueuedRefreshAfterFinalize = await store.completeRefreshCycle(ticket: refreshTicket)
            await finalizeRefresh(runQueuedRefreshAfterFinalize: runQueuedRefreshAfterFinalize)
            trace(op, "discard-stale-operation")
            return
        }
        drainAllOutboxes()
        checkAllAutoReplies()
        checkAllMaskedEmails()
        syncAllContacts()
        requestCheckSortingRules()
        // A renewed token reaches the notification extension (#365).
        requestShareInboxChecks()
        diagnosticsLastRefreshAt = Date()
        let runQueuedRefreshAfterFinalize = await store.completeRefreshCycle(ticket: refreshTicket)
        await finalizeRefresh(runQueuedRefreshAfterFinalize: runQueuedRefreshAfterFinalize)
        trace(op, "completed", ["durationMs": String(diagnosticsLastRefreshDurationMs)])
    }

    func reconnect() async {
        cancelAllBackfill()
        stopBackgroundRefresh()
        await cancelInFlightOperations()
        idleAvailable = true
        diagnosticsIdleAvailable = true
        await store.clearAll()
        diagnosticsSessionCount = 0
        apply(
            snapshot: MailboxSnapshot(
                accounts: [],
                foldersByAccount: [:],
                messages: [],
                selectedFolder: nil,
                selectedMessage: nil,
                phase: .loading,
                status: "Reconnecting..."
            ))
        clearConversation()
        await connect()
    }

    func scheduleReconnect(accountId: String) {
        guard !removedAccounts.contains(accountId) else { return }
        reconnectTasks[accountId]?.cancel()
        reconnectTasks[accountId] = Task { [weak self] in
            guard let self else { return }
            let delay = await store.reconnectDelay(accountId)
            let opId = beginOperation("auto-reconnect", ["accountId": accountId, "delaySeconds": String(Int(delay))])
            try? await Task.sleep(for: .seconds(delay))
            guard !Task.isCancelled else { return }
            reconnectTasks.removeValue(forKey: accountId)
            guard let error = await store.reconnectAccount(accountId) else {
                diagnosticsReconnectCount += 1
                diagnosticsSessionCount = await store.sessionCount()
                trace(opId, "reconnected")
                await enqueueRefresh(force: true)
                return
            }
            let attempts = await store.reconnectAttempts[accountId] ?? 0
            trace(opId, "failed", ["attempt": String(attempts), "error": errorMessage(error)])
            // Again with backoff, or prompt for a rejected credential and
            // stop, or stop if retrying can't help (core policy, #17).
            await handleFailure(error, accountId: accountId, doing: .Connect, reason: "reconnect-failed")
        }
    }

    /// What a failure is, for core's policy: an FfiError says; a missing
    /// session means reconnect; anything else is permanent.
    func failureRecovery(_ error: any Error) -> FfiRecovery {
        if let ffi = error as? FfiError {
            return ffi.recovery
        }
        switch error as? MailStoreError {
        case .noSession, .accountSessionMissing:
            return .Reconnect
        case .permanentDeleteUnsupported, .severalRuleHomes, nil:
            return .Permanent
        }
    }

    /// Do what core's policy (#17) says a failure calls for. The caller has
    /// already shown it and rolled back what it changed.
    func handleFailure(_ error: any Error, accountId: String, doing: FfiDoing, reason: String) async {
        guard !removedAccounts.contains(accountId) else { return }
        switch ffi_respond(failureRecovery(error), doing) {
        case .Reconnect:
            await dropSessionAndScheduleReconnect(accountId, reason: reason)
        case .PromptCredentials:
            // Only a new credential helps: stop retrying and ask for it.
            reconnectTasks.removeValue(forKey: accountId)?.cancel()
            await store.dropSession(accountId)
            diagnosticsSessionCount = await store.sessionCount()
            let opId = beginOperation("credential-rejected", ["accountId": accountId, "reason": reason])
            if !promptForCredential(error as? FfiError, opId: opId) {
                status = "Sign-in rejected: \(errorMessage(error))"
            }
        case .Resync:
            await enqueueRefresh(force: true)
        case .RetryLater:
            scheduleSyncRetry(accountId: accountId, reason: reason)
        case .Report:
            break
        }
    }

    /// A sync failed with RetryLater: refresh (routine) after core's wait,
    /// unless the account synced since (#146). A push change or the user may
    /// refresh first; the gate throttles and coalesces this one like any other.
    func scheduleSyncRetry(accountId: String, reason: String) {
        let retries = syncRetries[accountId] ?? ffi_sync_retry()
        syncRetries[accountId] = retries
        let retry = retries.failed()
        let opId = beginOperation(
            "sync-retry", ["accountId": accountId, "reason": reason, "afterSecs": String(retry.after_secs)])
        syncRetryTasks.removeValue(forKey: accountId)?.cancel()
        syncRetryTasks[accountId] = Task { [weak self] in
            try? await Task.sleep(for: .seconds(retry.after_secs))
            guard !Task.isCancelled, let self else { return }
            guard self.syncRetries[accountId]?.due(retry.ticket) == true else {
                self.trace(opId, "moot")
                return
            }
            self.trace(opId, "refresh")
            _ = await self.enqueueRefresh(force: false)
        }
    }

    /// A sync worked: the backoff starts over, and a scheduled retry is moot.
    func syncSucceeded(accountId: String) {
        syncRetries[accountId]?.succeeded()
    }

    func cancelReconnectTasks() {
        for task in reconnectTasks.values {
            task.cancel()
        }
        reconnectTasks.removeAll()
    }

    func dropSessionAndScheduleReconnect(_ accountId: String, reason: String) async {
        let label = await store.dropSession(accountId)
        diagnosticsSessionCount = await store.sessionCount()
        let opId = beginOperation("session-drop", ["accountId": accountId, "reason": reason])
        trace(opId, "dropped", ["label": label ?? accountId])
        scheduleReconnect(accountId: accountId)
    }

    func startIdleWatch() {
        refreshTimer?.cancel()
        diagnosticsIdleWatcherRunning = true
        refreshTimer = Task {
            var fallbackPollTicks = 0
            while !Task.isCancelled {
                guard idleAvailable else {
                    // Fallback polling when EventSource push is not supported.
                    try? await Task.sleep(for: .seconds(pollingIntervalSeconds))
                    guard !Task.isCancelled else { break }
                    fallbackPollTicks += 1
                    if fallbackPollTicks >= pollingIdleReprobeTicks {
                        fallbackPollTicks = 0
                        idleAvailable = true
                        diagnosticsIdleAvailable = true
                        let reprobeOp = beginOperation("idle-reprobe")
                        trace(reprobeOp, "scheduled")
                    }
                    // Routine: polling is throttled like any timer.
                    await enqueueRefresh(force: false)
                    continue
                }
                fallbackPollTicks = 0

                guard await store.sessionCount() > 0 else {
                    try? await Task.sleep(for: .seconds(10))
                    continue
                }

                let idleOp = beginOperation("idle-wait")
                let news = await store.waitForChanges()
                // A stopped watcher leaves its news unhandled: the next
                // watcher's wait reports it again (#254).
                guard !Task.isCancelled else { break }
                guard let news else {
                    trace(idleOp, "timeout-no-change")
                    continue
                }
                switch news.kind {
                case .changed(let types):
                    trace(idleOp, "changed", ["accountId": news.accountId, "types": types])
                    // The refresh first: it notifies once the counts are in.
                    await enqueueRefresh(force: true, changedTypes: types, accountId: news.accountId)
                    await reconcileInboxAfterPushOnIOS(accountId: news.accountId, opId: idleOp)
                case .reconnect(let message):
                    // Core's push::watch stops only to reconnect (the stream
                    // was refused) or to poll (no push here), #17.
                    await handleFailure(
                        FfiError.Reconnect(message: RustString(message)), accountId: news.accountId,
                        doing: .Sync, reason: "push-refused")
                case .poll(let message):
                    trace(idleOp, "poll", ["accountId": news.accountId, "why": message])
                    idleAvailable = false
                    diagnosticsIdleAvailable = false
                }
                news.handled()
            }
        }
    }

    func stopBackgroundRefresh() {
        refreshTimer?.cancel()
        refreshTimer = nil
        diagnosticsIdleWatcherRunning = false
    }
}
