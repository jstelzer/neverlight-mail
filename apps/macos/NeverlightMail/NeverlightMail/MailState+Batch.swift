import Foundation

/// Selecting several conversations, and acting on them together (#333).
extension MailState {
    /// What the selection's actions apply to: the open conversation, or
    /// every selected row, in the list's order.
    var selectedRows: [MessageInfo] {
        if let selectedMessage { return [selectedMessage] }
        return messages.filter { selectedIds.contains($0.id) }
    }

    /// What an action on `row` (its menu, a drag) applies to: the whole
    /// selection if the row is in it, else only the row.
    func actionRows(for row: MessageInfo) -> [MessageInfo] {
        let rows = selectedRows
        return rows.contains(where: { $0.id == row.id }) ? rows : [row]
    }

    /// The list's selection changed. One row opens its conversation; several
    /// open, and mark read, nothing.
    func select(_ ids: Set<MessageInfo.ID>) {
        guard ids != selectedIds else { return }
        if ids.count == 1 {
            selectedMessage = messages.first { ids.contains($0.id) }
            return
        }
        autoReadTask?.cancel()
        autoReadTask = nil
        selectedIds = ids
        selectedMessage = nil
        isLoadingBody = false
        clearConversation()
    }

    /// Rows gone from the list leave a selection of several. One left over
    /// isn't opened (that would mark it read), so it isn't selected either.
    func dropSelectedNotListed() {
        guard selectedIds.count > 1 else { return }
        let left = selectedIds.intersection(messages.map(\.id))
        selectedIds = left.count > 1 ? left : []
    }

    // MARK: - Requests

    func requestDelete(_ rows: [MessageInfo]) {
        guard rows.count > 1 else { return rows.forEach(requestDeleteMessage) }
        let store = store
        enqueueMailboxMutation {
            await self.runBatch(rows, .init(doing: "Deleting", done: "Moved to Trash", reason: "delete-failed")) {
                if let refusal = await store.deleteRefusal($0) { throw BatchRefusal(message: refusal) }
                _ = try await store.mutateDelete(message: $0)
            }
        }
    }

    func requestMove(_ rows: [MessageInfo], to destination: FolderInfo) {
        let rows = rows.filter { $0.mailboxId != destination.mailboxId || $0.accountId != destination.accountId }
        guard rows.count > 1 else {
            for row in rows { requestMoveMessage(row, to: destination) }
            return
        }
        requestMoveBatch(rows, "Moved to \(destination.name)") { _ in destination }
    }

    /// Each to its own account's Archive.
    func requestArchive(_ rows: [MessageInfo]) {
        guard rows.count > 1 else { return rows.forEach(requestArchiveMessage) }
        let archives = foldersByAccount.compactMapValues { folders in folders.first { $0.role == "archive" } }
        requestMoveBatch(rows, "Archived") { archives[$0.accountId] }
    }

    private func requestMoveBatch(
        _ rows: [MessageInfo], _ done: String, to destination: @escaping @Sendable (MessageInfo) -> FolderInfo?
    ) {
        let store = store
        enqueueMailboxMutation {
            await self.runBatch(rows, .init(doing: "Moving", done: done, reason: "move-failed")) {
                guard let folder = destination($0) else {
                    throw BatchRefusal(message: "This account has no Archive folder")
                }
                if let refusal = await store.moveRefusal($0, to: folder) { throw BatchRefusal(message: refusal) }
                _ = try await store.mutateMove(message: $0, destination: folder)
            }
        }
    }

    /// Read if any of them is unread, else unread.
    func requestToggleRead(_ rows: [MessageInfo]) {
        guard rows.count > 1 else {
            for row in rows { requestToggleRead(row) }
            return
        }
        let unread = rows.filter { $0.unreadCount > 0 }
        requestFlagBatch(
            unread.isEmpty ? rows : unread, flag: "seen", unread.isEmpty ? "Marked unread" : "Marked read")
    }

    /// Starred if any of them isn't, else unstarred.
    func requestToggleStar(_ rows: [MessageInfo]) {
        guard rows.count > 1 else {
            for row in rows { requestToggleStar(row) }
            return
        }
        let plain = rows.filter { !$0.isStarred }
        requestFlagBatch(plain.isEmpty ? rows : plain, flag: "flagged", plain.isEmpty ? "Unstarred" : "Starred")
    }

    private func requestFlagBatch(_ rows: [MessageInfo], flag: String, _ done: String) {
        let store = store
        enqueueMailboxFlag {
            await self.runBatch(rows, .init(doing: "Updating", done: done, reason: "flag-failed")) {
                if let refusal = await store.flagRefusal($0, flag: flag) { throw BatchRefusal(message: refusal) }
                switch flag {
                case "seen": _ = try await store.mutateToggleRead(message: $0)
                default: _ = try await store.mutateToggleStar(message: $0)
                }
            }
        }
    }

    /// Conversations dropped on a folder: false refuses them, so they spring
    /// back. Another account's (#332) refuses them all.
    func acceptDrop(of rows: [MessageInfo], on folder: FolderInfo) -> Bool {
        if let refusal = rows.lazy.compactMap({ MailStore.accountRefusal($0, to: folder) }).first {
            status = refusal
            return false
        }
        let moving = rows.filter { $0.mailboxId != folder.mailboxId }
        guard !moving.isEmpty else { return false }
        requestMove(moving, to: folder)
        return true
    }

    // MARK: - Running

    /// Change `rows` one after another, then show the list once. One refused
    /// doesn't stop the rest; a lost connection or sign-in stops its own
    /// account's, which would all fail the same way. What didn't change
    /// stays listed, and the user is told how many and why.
    func runBatch(
        _ rows: [MessageInfo], _ batch: BatchText, change: (MessageInfo) async throws -> Void
    ) async {
        let ticket = await store.beginOperationTicket()
        status = "\(batch.doing) \(rows.count) conversations…"
        var changed = 0
        var why: String?
        var stopped: [String: any Error] = [:]
        for row in rows where stopped[row.accountId] == nil {
            do {
                try await change(row)
                changed += 1
            } catch {
                why = why ?? errorMessage(error)
                if case .Report = ffi_respond(failureRecovery(error), .Action) { continue }
                stopped[row.accountId] = error
            }
        }

        if await store.isCurrentOperationTicket(ticket) {
            diagnosticsLastSyncAt = Date()
            await reprojectActiveViewportAfterMailboxChange(
                opId: beginOperation("batch-reproject", ["count": String(changed)]))
            foldersByAccount = await store.foldersSnapshot()
            updateApplicationBadge()
        }
        // Said even if a reconnect replaced the list meanwhile.
        guard let why else {
            setTransientStatus("\(batch.done): \(changed) conversations")
            return
        }
        let missed = "\(rows.count - changed) of \(rows.count) conversations not changed"
        status = "\(missed): \(why)"
        presentActionError(title: missed, message: why, retry: nil)
        for (accountId, error) in stopped {
            await handleFailure(error, accountId: accountId, doing: .Action, reason: batch.reason)
        }
    }
}

/// What a batch says while it runs and when it's done.
struct BatchText {
    let doing: String
    let done: String
    /// For the diagnostics.
    let reason: String
}

/// A row the folders' rights, or the account, refuse: nothing was sent.
struct BatchRefusal: LocalizedError {
    let message: String
    var errorDescription: String? { message }
}
