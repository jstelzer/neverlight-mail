#if os(macOS)
import AppKit
#else
import UIKit
#endif
import Foundation

extension MailState {
    func selectFolder(
        _ folder: FolderInfo,
        preserveSelection: Bool = false,
        preferCachedProjection: Bool = true,
        opId: String? = nil
    ) async {
        let op = opId ?? beginOperation(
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
            let msgList = try await store.fetchMessages(accountId: folder.accountId, mailboxId: folder.mailboxId)
            guard await store.isCurrentFolderSelectionTicket(ticket),
                  selectedFolder?.id == folder.id else {
                trace(op, "discard-live-stale")
                return
            }
            if !cached.isEmpty, TocReconciler.didDrift(cached: cached, live: msgList) {
                diagnosticsTocDriftCount += 1
                trace(op, "toc-reconciled-jmap-over-cache", ["cached": String(cached.count), "live": String(msgList.count)])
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
                  selectedFolder?.id == folder.id else {
                trace(op, "discard-error-stale")
                return
            }
            // Session likely went stale — try reconnecting once
            if await store.reconnectAccount(folder.accountId) {
                do {
                    let msgList = try await store.fetchMessages(accountId: folder.accountId, mailboxId: folder.mailboxId)
                    guard await store.isCurrentFolderSelectionTicket(ticket),
                          selectedFolder?.id == folder.id else {
                        trace(op, "discard-reconnect-stale")
                        return
                    }
                    if !cached.isEmpty, TocReconciler.didDrift(cached: cached, live: msgList) {
                        diagnosticsTocDriftCount += 1
                        trace(op, "toc-reconciled-jmap-over-cache", ["cached": String(cached.count), "live": String(msgList.count)])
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
                emailId: message.emailId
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
    func markRead(_ message: MessageInfo) async {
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
    func stageAttachmentForShare(_ attachment: AttachmentInfo) throws -> URL {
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

    func inboxFolder(preferredAccountId: String? = nil) -> FolderInfo? {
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
}
