import Foundation

extension MailState {
    /// A store error that means the session is gone (not a refused action).
    func errorIndicatesLostSession(_ error: any Error) -> Bool {
        switch error as? MailStoreError {
        case .noSession, .accountSessionMissing:
            return true
        case .permanentDeleteUnsupported, nil:
            return false
        }
    }

    func moveMessage(_ message: MessageInfo, to destination: FolderInfo) async {
        if let refusal = await store.moveRefusal(message, to: destination) {
            status = refusal
            return
        }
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
            if let accountId = await store.accountIdForMailbox(message.mailboxId) {
                let hasSession = await store.hasSession(accountId)
                if errorIndicatesLostSession(error) || !hasSession {
                    await dropSessionAndScheduleReconnect(accountId, reason: "move-failed")
                }
            }
        }
    }

    func deleteMessage(_ message: MessageInfo) async {
        // Before the optimistic removal, so a refused delete never shows.
        if let refusal = await store.deleteRefusal(message) {
            status = refusal
            return
        }
        let actionId = "delete:\(message.id)"
        guard beginMessageAction(id: actionId) else { return }
        defer { endMessageAction(id: actionId) }
        let ticket = await store.beginOperationTicket()
        let optimistic = await store.beginOptimisticDelete(message: message)
        if let sourceAccountId = optimistic.sourceAccountId {
            await refreshSelectedMailboxProjectionIfNeeded(
                sourceAccountId: sourceAccountId,
                mailboxId: optimistic.sourceMailboxId,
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
            clearConversation()
        }
        foldersByAccount = await store.foldersSnapshot()
        updateApplicationBadge()
        do {
            let result = try await store.mutateDelete(message: message, applyLocalMutation: false)
            guard await store.isCurrentOperationTicket(ticket) else { return }
            diagnosticsLastSyncAt = Date()
            await applyMutationResult(result, message: message, source: "local-delete")
            setTransientStatus("Moved to Trash")
        } catch {
            guard await store.isCurrentOperationTicket(ticket) else { return }
            await store.rollbackOptimisticDelete(optimistic)
            if let sourceAccountId = optimistic.sourceAccountId {
                await refreshSelectedMailboxProjectionIfNeeded(
                    sourceAccountId: sourceAccountId,
                    mailboxId: optimistic.sourceMailboxId,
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
            if let accountId = await store.accountIdForMailbox(message.mailboxId) {
                let hasSession = await store.hasSession(accountId)
                if errorIndicatesLostSession(error) || !hasSession {
                    await dropSessionAndScheduleReconnect(accountId, reason: "delete-failed")
                }
            }
        }
    }

    func toggleRead(_ message: MessageInfo) async {
        if let refusal = await store.flagRefusal(message, flag: "seen") {
            status = refusal
            return
        }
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
        if let refusal = await store.flagRefusal(message, flag: "flagged") {
            status = refusal
            return
        }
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
}
