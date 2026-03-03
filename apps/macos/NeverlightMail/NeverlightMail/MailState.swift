#if os(macOS)
import AppKit
#else
import UIKit
import BackgroundTasks
#endif
import Foundation
import UserNotifications

/// Extract the actual message from swift-bridge RustString errors
private func errorMessage(_ error: any Error) -> String {
    if let rs = error as? RustString {
        return rs.toString()
    }
    return error.localizedDescription
}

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

    private var sessions: [String: FfiImapSession] = [:]
    private var autoReadTask: Task<Void, Never>?
    private var refreshTimer: Task<Void, Never>?
    private var previousUnreadCounts: [String: UInt32] = [:]  // mailboxHash-accountId -> count
    private var isRefreshing: Bool = false

    /// All folders across all accounts, for move-to menus
    var allFolders: [FolderInfo] {
        accounts.flatMap { foldersByAccount[$0.id] ?? [] }
    }

    /// Folders for the currently selected account (based on selected folder)
    var currentAccountFolders: [FolderInfo] {
        guard let accountId = selectedFolder?.accountId else { return allFolders }
        return foldersByAccount[accountId] ?? []
    }

    private func session(for accountId: String) -> FfiImapSession? {
        sessions[accountId]
    }

    private func activeSession() -> FfiImapSession? {
        if let accountId = selectedFolder?.accountId {
            return sessions[accountId]
        }
        return sessions.values.first
    }

    func connect() async {
        isConnecting = true
        defer { isConnecting = false }

        status = "Resolving accounts..."
        do {
            let accountList = try ffi_resolve_accounts()
            accounts = Self.convertAccounts(accountList)
            let accountIds = Set(accounts.map(\.id))
            sessions = sessions.filter { accountIds.contains($0.key) }
            foldersByAccount = foldersByAccount.filter { accountIds.contains($0.key) }
            if let selected = selectedFolder, !accountIds.contains(selected.accountId) {
                selectedFolder = nil
                selectedMessage = nil
                messageBody = nil
                messages = []
            }

            guard !accounts.isEmpty else {
                sessions.removeAll()
                foldersByAccount.removeAll()
                selectedFolder = nil
                selectedMessage = nil
                messageBody = nil
                messages = []
                updateApplicationBadge()
                status = "No accounts configured"
                return
            }

            // Connect all accounts concurrently
            await withTaskGroup(of: (String, FfiImapSession?, [FolderInfo], String?).self) { group in
                for account in accounts {
                    group.addTask {
                        do {
                            let sess = try await ffi_connect_account(account.id)

                            // Load cached folders first for instant display
                            var folders: [FolderInfo] = []
                            if let cached = try? await sess.load_cached_folders() {
                                let cachedFolders = Self.convertFolders(cached, accountId: account.id)
                                if !cachedFolders.isEmpty {
                                    folders = cachedFolders
                                }
                            }

                            // Fetch live folders (updates cache transparently)
                            let folderList = try await sess.fetch_folders()
                            folders = Self.convertFolders(folderList, accountId: account.id)

                            return (account.id, sess, folders, nil)
                        } catch {
                            return (account.id, nil, [], "Failed to connect \(account.label): \(errorMessage(error))")
                        }
                    }
                }

                for await (accountId, sess, folders, error) in group {
                    if let sess {
                        sessions[accountId] = sess
                        foldersByAccount[accountId] = folders
                    }
                    if let error {
                        status = error
                    }
                }
            }

            // Auto-select first account's INBOX
            if let firstAccount = accounts.first,
               let folders = foldersByAccount[firstAccount.id] {
                if let inbox = folders.first(where: { $0.name.uppercased() == "INBOX" }) ?? folders.first {
                    selectedFolder = inbox
                }
            }

            let totalFolders = foldersByAccount.values.reduce(0) { $0 + $1.count }
            status = "Connected — \(sessions.count) account\(sessions.count == 1 ? "" : "s"), \(totalFolders) folders"
            snapshotUnreadCounts()
            updateApplicationBadge()
            requestNotificationPermission()
            startIdleWatch()
            #if os(iOS)
            Self.scheduleBackgroundRefresh()
            #endif
        } catch {
            let msg = errorMessage(error)
            if msg == "SETUP_NEEDED" {
                status = "Account setup required"
                needsSetup = true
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
                    return
                }
            }
            status = "Error: \(msg)"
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

    func selectFolder(_ folder: FolderInfo) async {
        selectedFolder = folder
        selectedMessage = nil
        messageBody = nil
        messages = []

        guard let session = session(for: folder.accountId) else { return }

        // Load cached messages first for instant display
        if let cached = try? await session.load_cached_messages(folder.mailboxHash) {
            let cachedMessages = Self.convertMessages(cached)
            if !cachedMessages.isEmpty {
                messages = cachedMessages
                status = "Cached — \(cachedMessages.count) messages"
            }
        }

        // Fetch live messages (updates cache transparently)
        do {
            let msgList = try await session.fetch_messages(folder.mailboxHash)
            messages = Self.convertMessages(msgList)
            status = "Connected — \(messages.count) messages"
        } catch {
            // Session likely went stale — try reconnecting once
            if let newSession = await reconnectAccount(folder.accountId) {
                do {
                    let msgList = try await newSession.fetch_messages(folder.mailboxHash)
                    messages = Self.convertMessages(msgList)
                    status = "Connected — \(messages.count) messages"
                    return
                } catch {
                    // Reconnect succeeded but fetch still failed
                }
            }
            if messages.isEmpty {
                status = "Error loading messages: \(errorMessage(error))"
            } else {
                status = "Offline — showing cached messages"
            }
        }
    }

    /// Reconnect a single account session, returning the new session on success
    private func reconnectAccount(_ accountId: String) async -> FfiImapSession? {
        do {
            let newSession = try await ffi_connect_account(accountId)
            sessions[accountId] = newSession
            return newSession
        } catch {
            return nil
        }
    }

    func selectMessage(_ message: MessageInfo) async {
        selectedMessage = message
        messageBody = nil
        isLoadingBody = true

        // Cancel any pending auto-read from the previous message
        autoReadTask?.cancel()
        autoReadTask = nil

        guard let session = activeSession() else {
            isLoadingBody = false
            return
        }

        do {
            let result = try await session.fetch_body(message.envelopeHash)
            messageBody = Self.convertBody(result)
        } catch {
            messageBody = MessageBody(
                markdown: "",
                plain: "Failed to load body: \(errorMessage(error))",
                attachments: []
            )
        }
        isLoadingBody = false

        // Auto-mark as read after 5 seconds of viewing
        if !message.isRead {
            autoReadTask = Task {
                try? await Task.sleep(for: .seconds(5))
                guard !Task.isCancelled else { return }
                await markRead(message)
            }
        }
    }

    /// Mark a message as read (no toggle) and update sidebar counts
    private func markRead(_ message: MessageInfo) async {
        guard !message.isRead else { return }
        guard let session = activeSession() else { return }
        do {
            try await session.set_flag(
                message.envelopeHash,
                message.mailboxHash,
                "seen",
                true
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
            adjustUnreadCount(accountId: selectedFolder?.accountId, mailboxHash: message.mailboxHash, delta: -1)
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
        if let image = attachment.image {
            pendingShareItems = [image]
        } else {
            pendingShareItems = [attachment.data]
        }
        showShareSheet = true
        #endif
    }

    #if os(iOS)
    var showShareSheet: Bool = false
    var pendingShareItems: [Any] = []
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
            // Keep selectedFolder in sync
            if selectedFolder?.mailboxHash == mailboxHash && selectedFolder?.accountId == accountId {
                selectedFolder = folders[idx]
            }
            updateApplicationBadge()
        }
    }

    // MARK: - Message Actions

    var trashFolder: FolderInfo? {
        currentAccountFolders.first { folder in
            let upper = folder.name.uppercased()
            return upper == "TRASH" || upper == "DELETED ITEMS" || upper == "[GMAIL]/TRASH"
        }
    }

    func moveMessage(_ message: MessageInfo, to destination: FolderInfo) async {
        guard let session = session(for: destination.accountId) else { return }
        do {
            try await session.move_message(
                message.envelopeHash,
                message.mailboxHash,
                destination.mailboxHash
            )
            messages.removeAll { $0.id == message.id }
            if selectedMessage?.id == message.id {
                selectedMessage = nil
                messageBody = nil
            }
            if !message.isRead {
                adjustUnreadCount(accountId: selectedFolder?.accountId, mailboxHash: message.mailboxHash, delta: -1)
                adjustUnreadCount(accountId: destination.accountId, mailboxHash: destination.mailboxHash, delta: 1)
            }
            setTransientStatus("Moved to \(destination.name)")
        } catch {
            status = "Move failed: \(errorMessage(error))"
        }
    }

    func deleteMessage(_ message: MessageInfo) async {
        if let trash = trashFolder, message.mailboxHash != trash.mailboxHash {
            await moveMessage(message, to: trash)
        } else {
            guard let session = activeSession() else { return }
            do {
                try await session.set_flag(
                    message.envelopeHash,
                    message.mailboxHash,
                    "deleted",
                    true
                )
                messages.removeAll { $0.id == message.id }
                if selectedMessage?.id == message.id {
                    selectedMessage = nil
                    messageBody = nil
                }
                if !message.isRead {
                    adjustUnreadCount(accountId: selectedFolder?.accountId, mailboxHash: message.mailboxHash, delta: -1)
                }
                setTransientStatus("Message deleted")
            } catch {
                status = "Delete failed: \(errorMessage(error))"
            }
        }
    }

    func toggleRead(_ message: MessageInfo) async {
        guard let session = activeSession() else { return }
        let newValue = !message.isRead
        do {
            try await session.set_flag(
                message.envelopeHash,
                message.mailboxHash,
                "seen",
                newValue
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
                accountId: selectedFolder?.accountId,
                mailboxHash: message.mailboxHash,
                delta: newValue ? -1 : 1
            )
        } catch {
            status = "Flag update failed: \(errorMessage(error))"
        }
    }

    func toggleStar(_ message: MessageInfo) async {
        guard let session = activeSession() else { return }
        let newValue = !message.isStarred
        do {
            try await session.set_flag(
                message.envelopeHash,
                message.mailboxHash,
                "flagged",
                newValue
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
        activeSession()?.sender_address().toString() ?? accounts.first?.email ?? ""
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
        guard let session = activeSession() else {
            status = "Not connected"
            return
        }

        isSending = true
        defer { isSending = false }

        do {
            if composeAttachments.isEmpty {
                try await session.send_message(
                    composeTo,
                    composeSubject,
                    composeBody,
                    composeInReplyTo,
                    composeReferences
                )
            } else {
                let atts = ffi_new_attachments()
                for att in composeAttachments {
                    let rustVec = RustVec<UInt8>()
                    for byte in att.data {
                        rustVec.push(value: byte)
                    }
                    atts.add(att.filename, att.mimeType, rustVec)
                }
                try await session.send_message_with_attachments(
                    composeTo,
                    composeSubject,
                    composeBody,
                    composeInReplyTo,
                    composeReferences,
                    atts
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
        Task {
            try? await Task.sleep(for: .seconds(3))
            // Only revert if nothing else has changed the status
            if status == expected {
                if selectedFolder != nil {
                    status = "Connected — \(messages.count) messages"
                } else {
                    status = "Connected — \(sessions.count) account\(sessions.count == 1 ? "" : "s")"
                }
            }
        }
    }

    // MARK: - Refresh

    func refresh() async {
        guard !isRefreshing else { return }
        isRefreshing = true
        defer { isRefreshing = false }

        snapshotUnreadCounts()
        // Fetch folder counts first — this sends LIST/STATUS which syncs
        // server-side state after IDLE, so subsequent message fetch sees new mail
        for account in accounts {
            guard let session = sessions[account.id] else { continue }
            if let folderList = try? await session.fetch_folders() {
                foldersByAccount[account.id] = Self.convertFolders(folderList, accountId: account.id)
            }
        }
        if let folder = selectedFolder {
            await selectFolder(folder)
        }
        checkAndNotifyNewMail()
        updateApplicationBadge()
    }

    func reconnect() async {
        stopBackgroundRefresh()
        idleAvailable = true
        sessions.removeAll()
        foldersByAccount.removeAll()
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
        refreshTimer = Task {
            while !Task.isCancelled {
                guard idleAvailable else {
                    // Fallback: 60s polling when IDLE is not supported
                    try? await Task.sleep(for: .seconds(60))
                    guard !Task.isCancelled else { break }
                    await refresh()
                    continue
                }

                guard !sessions.isEmpty else {
                    try? await Task.sleep(for: .seconds(10))
                    continue
                }

                do {
                    // Wait on all connected accounts; refresh as soon as any account reports changes.
                    let changedAccountId = try await withThrowingTaskGroup(of: String?.self) { group in
                        for (accountId, session) in sessions {
                            group.addTask {
                                let changed = try await session.wait_for_changes()
                                return changed ? accountId : nil
                            }
                        }

                        var changed: String?
                        while let result = try await group.next() {
                            if let accountId = result {
                                changed = accountId
                                group.cancelAll()
                                break
                            }
                        }
                        return changed
                    }
                    guard !Task.isCancelled else { break }
                    if let changedAccountId {
                        // Session's internal UID state is stale after IDLE —
                        // reconnect to guarantee fetch_messages sees new mail
                        _ = await reconnectAccount(changedAccountId)
                        await refresh()
                    }
                    // If all accounts timed out/no changes, just re-enter IDLE loop.
                } catch {
                    // IDLE not supported or connection error — fall back to polling
                    idleAvailable = false
                }
            }
        }
    }

    func stopBackgroundRefresh() {
        refreshTimer?.cancel()
        refreshTimer = nil
    }

    // MARK: - Notifications

    func requestNotificationPermission() {
        UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .badge, .sound]) { _, _ in }
    }

    /// Snapshot current unread counts so we can detect increases after refresh
    private func snapshotUnreadCounts() {
        previousUnreadCounts = [:]
        for (accountId, folders) in foldersByAccount {
            for folder in folders {
                let key = "\(folder.mailboxHash)-\(accountId)"
                previousUnreadCounts[key] = folder.unreadCount
            }
        }
    }

    /// Compare current unread counts to snapshot, notify if new mail arrived
    private func checkAndNotifyNewMail() {
        var totalNew: UInt32 = 0
        var inboxNew: UInt32 = 0

        for (accountId, folders) in foldersByAccount {
            for folder in folders {
                let key = "\(folder.mailboxHash)-\(accountId)"
                let previous = previousUnreadCounts[key] ?? 0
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

        // Update badge to total unread across all inboxes
        content.badge = NSNumber(value: totalInboxUnread())

        let request = UNNotificationRequest(
            identifier: UUID().uuidString,
            content: content,
            trigger: nil
        )
        UNUserNotificationCenter.current().add(request)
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
        snapshotUnreadCounts()

        for account in accounts {
            let session: FfiImapSession
            if let existing = sessions[account.id] {
                session = existing
            } else if let reconnected = await reconnectAccount(account.id) {
                session = reconnected
            } else {
                continue
            }
            if let folderList = try? await session.fetch_folders() {
                foldersByAccount[account.id] = Self.convertFolders(folderList, accountId: account.id)
            }
        }

        checkAndNotifyNewMail()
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
        try? BGTaskScheduler.shared.submit(request)
    }
    #endif

    // MARK: - Search

    func performSearch(_ query: String) async {
        let trimmed = query.trimmingCharacters(in: .whitespaces)
        guard !trimmed.isEmpty else {
            clearSearch()
            return
        }

        isSearching = true
        selectedMessage = nil
        messageBody = nil

        guard let session = activeSession() else {
            isSearching = false
            return
        }

        do {
            let results = try await session.search(trimmed)
            messages = Self.convertMessages(results)
            status = "Search — \(messages.count) result\(messages.count == 1 ? "" : "s")"
        } catch {
            status = "Search error: \(errorMessage(error))"
        }
        isSearching = false
    }

    func clearSearch() {
        searchQuery = ""
        isSearching = false
        if let folder = selectedFolder {
            Task { await selectFolder(folder) }
        }
    }

    // MARK: - FFI Conversions

    private static func convertAccounts(_ list: FfiAccountList) -> [AccountInfo] {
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

    private static func convertFolders(_ list: FfiFolderList, accountId: String) -> [FolderInfo] {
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

    private static func folderSortKey(_ name: String) -> (Int, String) {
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

    private static func convertMessages(_ list: FfiMessageList) -> [MessageInfo] {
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

    private static func convertBody(_ result: FfiBodyResult) -> MessageBody {
        var attachments: [AttachmentInfo] = []
        for i in 0..<result.attachment_count() {
            if let info = result.attachment_info_at(i) {
                let bytes = result.attachment_bytes_at(i)
                let data = Data(bytes: bytes.as_ptr(), count: bytes.count)

                var image: PlatformImage?
                if info.is_image {
                    #if os(macOS)
                    image = NSImage(data: data)
                    #else
                    image = UIImage(data: data)
                    #endif
                }

                attachments.append(AttachmentInfo(
                    id: Int(i),
                    filename: info.filename.toString(),
                    mimeType: info.mime_type.toString(),
                    dataSize: info.data_size,
                    isImage: info.is_image,
                    image: image,
                    data: data
                ))
            }
        }

        return MessageBody(
            markdown: result.body_markdown().toString(),
            plain: result.body_plain().toString(),
            attachments: attachments
        )
    }
}
