import Foundation

extension MailState {
    func applyFolderTOC(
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

    func isSelectedMailbox(accountId: String?, mailboxId: String) -> Bool {
        guard let accountId else { return false }
        return selectedFolder?.accountId == accountId && selectedFolder?.mailboxId == mailboxId
    }

    func bodyErrorIndicatesStaleMessage(_ error: any Error) -> Bool {
        let normalized = errorMessage(error).lowercased()
        return normalized.contains("not found")
            || normalized.contains("deleted before you requested")
            || normalized.contains("local cache")
    }

    func reconcileStaleMessageAfterBodyFailure(_ message: MessageInfo, opId: String) async {
        guard let accountId = await store.accountIdForMailbox(message.mailboxId) else { return }
        if let selected = selectedFolder,
           selected.accountId == accountId,
           selected.mailboxId == message.mailboxId {
            do {
                let liveTOC = try await store.fetchMessages(accountId: accountId, mailboxId: message.mailboxId)
                if TocReconciler.didDrift(cached: messages, live: liveTOC) {
                    diagnosticsTocDriftCount += 1
                    trace(opId, "stale-body-reconciled-jmap-over-local", [
                        "local": String(messages.count),
                        "live": String(liveTOC.count)
                    ])
                }
                _ = await projectSelectedMailboxTOC(
                    source: "jmap",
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
        // Cannot reconcile — evict from local store
        guard let accountId = await store.accountIdForMailbox(message.mailboxId) else { return }
        if !message.isRead {
            await store.applyUnreadDelta(accountId: accountId, mailboxId: message.mailboxId, delta: -1)
        }
        await store.removeMessageFromMailbox(
            accountId: accountId,
            mailboxId: message.mailboxId,
            messageId: message.id
        )
        if isSelectedMailbox(accountId: accountId, mailboxId: message.mailboxId) {
            await applyCanonicalMailboxTOC(
                accountId: accountId,
                mailboxId: message.mailboxId,
                source: "stale-evict",
                preserveSelection: true,
                opId: opId
            )
        }
        foldersByAccount = await store.foldersSnapshot()
        updateApplicationBadge()
    }

    func presentActionError(title: String, message: String, retry: MessageActionRetry?) {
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

    func currentActionErrorState() -> ActionErrorState {
        ActionErrorState(
            title: actionErrorTitle,
            message: actionErrorMessage,
            isVisible: showActionError,
            isRetryable: actionRetry != nil
        )
    }

    func applyMutationResult(
        _ result: MailStoreMutationResult,
        message: MessageInfo,
        source: String
    ) async {
        if isSelectedMailbox(accountId: result.sourceAccountId, mailboxId: result.sourceMailboxId) {
            await refreshSelectedMailboxProjectionIfNeeded(
                sourceAccountId: result.sourceAccountId,
                mailboxId: result.sourceMailboxId,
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
               selectedFolder?.mailboxId == result.sourceMailboxId {
                await applyCanonicalMailboxTOC(
                    accountId: sourceAccountId,
                    mailboxId: result.sourceMailboxId,
                    source: "jmap",
                    preserveSelection: true,
                    opId: postOpId
                )
            }
            presentActionError(
                title: "\(result.action.rawValue.capitalized) not confirmed",
                message: "Server still reports this message in the source folder. Refreshed from JMAP.",
                retry: result.action == .delete ? .delete(message) : nil
            )
            requestRefresh(force: true)
        }
    }

    func applyFlagMutationResult(
        _ result: MailStoreFlagMutationResult,
        source: String,
        opName: String
    ) async {
        if isSelectedMailbox(accountId: result.sourceAccountId, mailboxId: result.mailboxId) {
            await refreshSelectedMailboxProjectionIfNeeded(
                sourceAccountId: result.sourceAccountId,
                mailboxId: result.mailboxId,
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

    func reconcileFolderTOCOnIOS(_ folder: FolderInfo, reason: String, opId: String) async {
        do {
            let liveTOC = try await store.fetchMessages(accountId: folder.accountId, mailboxId: folder.mailboxId)
            if selectedFolder?.accountId == folder.accountId, selectedFolder?.mailboxId == folder.mailboxId {
                if TocReconciler.didDrift(cached: messages, live: liveTOC) {
                    diagnosticsTocDriftCount += 1
                    trace(opId, "folder-toc-drift", [
                        "folder": folder.name,
                        "local": String(messages.count),
                        "live": String(liveTOC.count),
                        "reason": reason
                    ])
                }
                _ = await projectSelectedMailboxTOC(
                    source: "jmap",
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

    func applyCanonicalMailboxTOC(
        accountId: String,
        mailboxId: String,
        source: String,
        preserveSelection: Bool,
        opId: String
    ) async {
        let snapshot = await store.mailboxSnapshot(accountId: accountId, mailboxId: mailboxId)
        applyFolderTOC(snapshot.messages, source: source, preserveSelection: preserveSelection, opId: opId)
    }

    @discardableResult
    func projectSelectedMailboxTOC(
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
            mailboxId: canonical.mailboxId,
            source: source,
            preserveSelection: preserveSelection,
            opId: opId
        )
        return true
    }

    func refreshSelectedMailboxProjectionIfNeeded(
        sourceAccountId: String?,
        mailboxId: String,
        source: String,
        opId: String
    ) async {
        guard let sourceAccountId else { return }
        guard isSelectedMailbox(accountId: sourceAccountId, mailboxId: mailboxId) else { return }
        _ = await projectSelectedMailboxTOC(
            source: source,
            preserveSelection: true,
            opId: opId
        )
    }

    func reprojectSearchViewportPreservingSelection(opId: String) async {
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

    func reprojectActiveViewportAfterMailboxChange(opId: String) async {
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

    func selectedFolderUnreadMismatch() -> (folder: FolderInfo, tocUnread: Int)? {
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

    func reconcileSelectedFolderIfUnreadLeadsTOC(opId: String) async {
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
                mailboxId: mismatch.folder.mailboxId
            )
            _ = await projectSelectedMailboxTOC(
                source: "jmap-resync",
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
    func enforceSelectedFolderCanonicalOrEvict(source: String, opId: String) -> Bool {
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

    func reconcileFocusedFoldersOnIOS(reason: String, preferredAccountId: String? = nil, opId: String? = nil) async {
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
}
