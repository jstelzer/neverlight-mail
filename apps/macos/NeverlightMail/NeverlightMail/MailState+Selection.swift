import Foundation

#if os(macOS)
import AppKit
#else
import UIKit
#endif

extension MailState {
    func selectFolder(
        _ folder: FolderInfo,
        preserveSelection: Bool = false,
        preferCachedProjection: Bool = true,
        opId: String? = nil
    ) async {
        let op =
            opId
            ?? beginOperation(
                "select-folder",
                ["folder": folder.name, "mailboxId": folder.mailboxId, "accountId": folder.accountId]
            )
        let ticket = await store.beginFolderSelectionTicket()
        projectFolderSelectionTransition(folder: folder, preserveSelection: preserveSelection)

        // Load cached messages first for instant display
        let cached: [MessageInfo]
        if preferCachedProjection {
            cached = await store.loadCachedMessages(accountId: folder.accountId, mailboxId: folder.mailboxId)
        } else {
            cached = []
        }
        if !cached.isEmpty {
            guard await store.isCurrentFolderSelectionTicket(ticket),
                selectedFolder?.id == folder.id
            else {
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
            let msgList = try await store.fetchMessages(accountId: folder.accountId, mailboxId: folder.mailboxId)
            syncSucceeded(accountId: folder.accountId)
            guard await store.isCurrentFolderSelectionTicket(ticket),
                selectedFolder?.id == folder.id
            else {
                trace(op, "discard-live-stale")
                return
            }
            if !cached.isEmpty, TocReconciler.didDrift(cached: cached, live: msgList) {
                diagnosticsTocDriftCount += 1
                trace(
                    op, "toc-reconciled-jmap-over-cache",
                    ["cached": String(cached.count), "live": String(msgList.count)])
            }
            _ = await projectSelectedMailboxTOC(
                source: "jmap",
                preserveSelection: preserveSelection,
                opId: op,
                expectedFolderId: folder.id
            )
            foldersByAccount = await store.foldersSnapshot()
            updateApplicationBadge()
        } catch {
            guard await store.isCurrentFolderSelectionTicket(ticket),
                selectedFolder?.id == folder.id
            else {
                trace(op, "discard-error-stale")
                return
            }
            // A lost session gets one reconnect now; anything else, or a
            // failed reconnect, goes to core's policy (#17).
            if case .Reconnect = ffi_respond(failureRecovery(error), .Sync) {
                if let reconnectError = await store.reconnectAccount(folder.accountId) {
                    await handleFailure(
                        reconnectError, accountId: folder.accountId, doing: .Connect,
                        reason: "select-folder-reconnect-failed")
                } else {
                    do {
                        let msgList = try await store.fetchMessages(
                            accountId: folder.accountId, mailboxId: folder.mailboxId)
                        guard await store.isCurrentFolderSelectionTicket(ticket),
                            selectedFolder?.id == folder.id
                        else {
                            trace(op, "discard-reconnect-stale")
                            return
                        }
                        if !cached.isEmpty, TocReconciler.didDrift(cached: cached, live: msgList) {
                            diagnosticsTocDriftCount += 1
                            trace(
                                op, "toc-reconciled-jmap-over-cache",
                                ["cached": String(cached.count), "live": String(msgList.count)])
                        }
                        _ = await projectSelectedMailboxTOC(
                            source: "jmap",
                            preserveSelection: preserveSelection,
                            opId: op,
                            expectedFolderId: folder.id
                        )
                        foldersByAccount = await store.foldersSnapshot()
                        updateApplicationBadge()
                        trace(op, "live-applied-after-reconnect", ["count": String(messages.count)])
                        return
                    } catch {
                        await handleFailure(
                            error, accountId: folder.accountId, doing: .Sync, reason: "fetch-after-reconnect")
                    }
                }
            } else {
                await handleFailure(error, accountId: folder.accountId, doing: .Sync, reason: "select-folder-failed")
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

    /// Open a row's conversation: the cached emails at once, then the
    /// server's, with bodies loading progressively.
    func selectMessage(_ message: MessageInfo, opId: String? = nil) async {
        let op = opId ?? beginOperation("select-message", ["id": message.id])
        let ticket = await store.beginMessageSelectionTicket()
        // Several were selected before this one opened.
        guard selectedIds.count < 2 else { return }
        selectedMessage = message
        clearConversation()
        isLoadingBody = true

        scheduleAutoRead(message: message)
        await loadOpenConversation(message, ticket: ticket, opId: op)
    }

    /// The selected row changed: another conversation opens; the same one
    /// stays as it is unless there's something to load (#379).
    func selectedRowChanged(from old: MessageInfo?, to new: MessageInfo?) {
        guard let new else { return }
        switch ConversationUpdate.of(old: old, new: new, shown: conversation) {
        case .open:
            requestMessageSelection(new)
        case .reload:
            scheduleAutoRead(message: new)
            requestConversationReload(new)
        case .finishLoading:
            stopAutoReadIfRead(new)
            requestConversationReload(new)
        case .keep:
            stopAutoReadIfRead(new)
        }
    }

    /// Marked read already: the wait mustn't undo a later "mark unread".
    private func stopAutoReadIfRead(_ row: MessageInfo) {
        guard row.unreadCount == 0 else { return }
        autoReadTask?.cancel()
        autoReadTask = nil
    }

    /// Load the open conversation again without emptying it, so what's being
    /// read stays where it is.
    func reloadConversation(_ message: MessageInfo, opId: String) async {
        let ticket = await store.beginMessageSelectionTicket()
        guard selectedMessage?.id == message.id else { return }
        isLoadingBody = conversation.isEmpty
        await loadOpenConversation(message, ticket: ticket, opId: opId)
    }

    private func loadOpenConversation(
        _ message: MessageInfo, ticket: MailStoreMessageSelectionTicket, opId op: String
    ) async {
        if let cached = try? await store.cachedConversation(for: message), !cached.isEmpty {
            guard await isCurrentSelection(ticket, message) else {
                trace(op, "discard-cached-conversation-stale")
                return
            }
            await showConversation(cached, accountId: message.accountId, ticket: ticket, opId: op)
        }

        do {
            let fresh = try await store.loadConversation(for: message)
            guard await isCurrentSelection(ticket, message) else {
                trace(op, "discard-conversation-stale")
                return
            }
            await showConversation(fresh, accountId: message.accountId, ticket: ticket, opId: op)
            if fresh.isEmpty {
                status = "Conversation is empty"
            }
        } catch {
            guard await isCurrentSelection(ticket, message) else { return }
            trace(op, "conversation-load-failed", ["error": errorMessage(error)])
            if conversation.isEmpty {
                status = "Error loading conversation: \(errorMessage(error))"
            }
        }
        isLoadingBody = false
    }

    func clearConversation() {
        conversation = []
        activeConversationId = nil
    }

    private func isCurrentSelection(_ ticket: MailStoreMessageSelectionTicket, _ message: MessageInfo) async -> Bool {
        let current = await store.isCurrentMessageSelectionTicket(ticket)
        return current && selectedMessage?.id == message.id
    }

    /// Show a conversation's emails, keeping bodies already loaded for the
    /// same emails, and load the rest.
    private func showConversation(
        _ messages: [MessageInfo],
        accountId: String,
        ticket: MailStoreMessageSelectionTicket,
        opId: String
    ) async {
        let senderEmails =
            accounts
            .filter { $0.id == accountId }
            .map { $0.email.lowercased() }
            .filter { !$0.isEmpty }
        let previous = Dictionary(conversation.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        conversation = messages.map { msg in
            ConversationEntry(
                id: msg.emailId,
                message: msg,
                body: previous[msg.emailId]?.body,
                isSent: senderEmails.contains(where: { msg.from.lowercased().contains($0) }),
                // One that failed is tried again.
                loaded: previous[msg.emailId]?.body != nil
            )
        }
        pruneInlineOriginals()
        if !conversation.contains(where: { $0.id == activeConversationId }) {
            activeConversationId = conversation.last?.id
        }
        isLoadingBody = false
        trace(opId, "conversation-shown", ["count": String(messages.count)])

        let toLoad = conversation.filter { !$0.loaded }.map(\.id)
        await withTaskGroup(of: (String, MessageBody?).self) { group in
            for emailId in toLoad {
                group.addTask {
                    guard
                        let payload = try? await self.store.fetchBody(
                            accountHint: accountId,
                            emailId: emailId
                        )
                    else {
                        return (emailId, nil)
                    }
                    return (emailId, Self.convertBody(payload))
                }
            }
            for await (emailId, body) in group {
                guard await store.isCurrentMessageSelectionTicket(ticket) else {
                    trace(opId, "discard-conversation-body-stale")
                    return
                }
                if let idx = conversation.firstIndex(where: { $0.id == emailId }) {
                    conversation[idx].body = body
                    conversation[idx].loaded = true
                }
            }
        }
        trace(opId, "conversation-bodies-loaded")
    }

    /// Replaces any wait already under way.
    private func scheduleAutoRead(message: MessageInfo) {
        autoReadTask?.cancel()
        autoReadTask = nil
        guard let wait = Self.markReadWait(markReadChoice, unreadCount: message.unreadCount) else { return }
        autoReadTask = Task {
            try? await Task.sleep(for: wait)
            guard !Task.isCancelled else { return }
            // The row as it is now: it may have been starred meanwhile.
            guard let current = self.selectedMessage, current.id == message.id else { return }
            await markRead(current)
        }
    }

    /// Mark a row's thread read (never unread), as the manual toggle does, so
    /// a refusal or failure is shown and handled the same way (#327).
    func markRead(_ message: MessageInfo) async {
        guard message.unreadCount > 0 else { return }
        await toggleRead(message)
    }

    /// Append the next page of the selected mailbox's thread list.
    func loadMoreThreads() async {
        guard !isSearching, hasMoreThreads, !isLoadingMoreThreads, let folder = selectedFolder else { return }
        let op = beginOperation("load-more", ["mailboxId": folder.mailboxId])
        isLoadingMoreThreads = true
        defer { isLoadingMoreThreads = false }
        do {
            try await store.loadMoreThreads(accountId: folder.accountId, mailboxId: folder.mailboxId)
            _ = await projectSelectedMailboxTOC(
                source: "jmap-more",
                preserveSelection: true,
                opId: op,
                expectedFolderId: folder.id
            )
        } catch {
            status = "Load more failed: \(errorMessage(error))"
            trace(op, "failed", ["error": errorMessage(error)])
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
            trace(
                beginOperation("attachment-share"), "stage-failed",
                ["filename": attachment.filename, "error": error.localizedDescription])
        }
        #endif
    }

    #if os(iOS)
    func stageAttachmentForShare(_ attachment: AttachmentInfo) throws -> URL {
        let fileManager = FileManager.default
        let shareDirectory = fileManager.temporaryDirectory.appendingPathComponent(
            "neverlight-share", isDirectory: true)
        try fileManager.createDirectory(at: shareDirectory, withIntermediateDirectories: true)

        let baseName = attachment.filename.trimmingCharacters(in: .whitespacesAndNewlines)
        let fallbackExt = attachment.isImage ? "png" : "bin"
        let resolvedName = baseName.isEmpty ? "attachment.\(fallbackExt)" : baseName
        let stagedURL = shareDirectory.appendingPathComponent("\(UUID().uuidString)-\(resolvedName)")
        try attachment.data.write(to: stagedURL, options: .atomic)
        pendingShareTempFiles.append(stagedURL)
        trace(
            beginOperation("attachment-share"), "staged",
            ["filename": resolvedName, "bytes": String(attachment.data.count)])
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

    func inboxFolder(preferredAccountId: String? = nil) -> FolderInfo? {
        if let preferredAccountId,
            let inbox = foldersByAccount[preferredAccountId]?.first(where: { $0.name.uppercased() == "INBOX" })
        {
            return inbox
        }
        if let selectedAccountId = selectedFolder?.accountId,
            let inbox = foldersByAccount[selectedAccountId]?.first(where: { $0.name.uppercased() == "INBOX" })
        {
            return inbox
        }
        for folders in foldersByAccount.values {
            if let inbox = folders.first(where: { $0.name.uppercased() == "INBOX" }) {
                return inbox
            }
        }
        return nil
    }
}
