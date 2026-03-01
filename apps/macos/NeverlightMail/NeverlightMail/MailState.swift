import AppKit
import Foundation

@Observable
final class MailState {
    var accounts: [AccountInfo] = []
    var folders: [FolderInfo] = []
    var messages: [MessageInfo] = []
    var selectedFolder: FolderInfo?
    var selectedMessage: MessageInfo?
    var messageBody: MessageBody?
    var isLoadingBody: Bool = false
    var searchQuery: String = ""
    var isSearching: Bool = false
    var status: String = "Ready"
    var isConnecting: Bool = false

    private var session: FfiImapSession?

    func connect() async {
        isConnecting = true
        defer { isConnecting = false }

        status = "Resolving accounts..."
        do {
            let accountList = try ffi_resolve_accounts()
            accounts = Self.convertAccounts(accountList)

            guard let first = accounts.first else {
                status = "No accounts configured"
                return
            }

            status = "Connecting \(first.label)..."
            let sess = try await ffi_connect_account(first.id)
            session = sess

            status = "Fetching folders..."
            let folderList = try await sess.fetch_folders()
            folders = Self.convertFolders(folderList)

            // Auto-select INBOX
            if let inbox = folders.first(where: { $0.name.uppercased() == "INBOX" }) ?? folders.first {
                selectedFolder = inbox
                await selectFolder(inbox)
            }

            status = "Connected — \(folders.count) folders"
        } catch {
            status = "Error: \(error)"
        }
    }

    func selectFolder(_ folder: FolderInfo) async {
        selectedFolder = folder
        selectedMessage = nil
        messageBody = nil
        messages = []

        guard let session else { return }

        do {
            status = "Loading \(folder.name)..."
            let msgList = try await session.fetch_messages(folder.mailboxHash)
            messages = Self.convertMessages(msgList)
            status = "Connected — \(messages.count) messages"
        } catch {
            status = "Error loading messages: \(error)"
        }
    }

    func selectMessage(_ message: MessageInfo) async {
        selectedMessage = message
        messageBody = nil
        isLoadingBody = true

        guard let session else { return }

        do {
            let result = try await session.fetch_body(message.envelopeHash)
            messageBody = Self.convertBody(result)
        } catch {
            messageBody = MessageBody(
                markdown: "",
                plain: "Failed to load body: \(error)",
                attachments: []
            )
        }
        isLoadingBody = false
    }

    func saveAttachment(_ attachment: AttachmentInfo) {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = attachment.filename
        panel.canCreateDirectories = true
        guard panel.runModal() == .OK, let url = panel.url else { return }
        do {
            try attachment.data.write(to: url)
            status = "Saved \(attachment.filename)"
        } catch {
            status = "Save failed: \(error.localizedDescription)"
        }
    }

    // MARK: - Message Actions

    var trashFolder: FolderInfo? {
        folders.first { name in
            let upper = name.name.uppercased()
            return upper == "TRASH" || upper == "DELETED ITEMS" || upper == "[GMAIL]/TRASH"
        }
    }

    func moveMessage(_ message: MessageInfo, to destination: FolderInfo) async {
        guard let session else { return }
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
            status = "Moved to \(destination.name)"
        } catch {
            status = "Move failed: \(error)"
        }
    }

    func deleteMessage(_ message: MessageInfo) async {
        if let trash = trashFolder, message.mailboxHash != trash.mailboxHash {
            await moveMessage(message, to: trash)
        } else {
            // Already in Trash — flag as deleted
            guard let session else { return }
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
                status = "Message deleted"
            } catch {
                status = "Delete failed: \(error)"
            }
        }
    }

    func toggleRead(_ message: MessageInfo) async {
        guard let session else { return }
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
            }
        } catch {
            status = "Flag update failed: \(error)"
        }
    }

    func toggleStar(_ message: MessageInfo) async {
        guard let session else { return }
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
            }
        } catch {
            status = "Flag update failed: \(error)"
        }
    }

    // MARK: - Refresh

    func refresh() async {
        if let folder = selectedFolder {
            await selectFolder(folder)
        }
    }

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

        guard let session else {
            isSearching = false
            return
        }

        do {
            let results = try await session.search(trimmed)
            messages = Self.convertMessages(results)
            status = "Search — \(messages.count) result\(messages.count == 1 ? "" : "s")"
        } catch {
            status = "Search error: \(error)"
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

    private static func convertFolders(_ list: FfiFolderList) -> [FolderInfo] {
        var result: [FolderInfo] = []
        for i in 0..<list.folder_count() {
            if let f = list.folder_at(i) {
                result.append(FolderInfo(
                    name: f.name.toString(),
                    path: f.path.toString(),
                    unreadCount: f.unread_count,
                    totalCount: f.total_count,
                    mailboxHash: f.mailbox_hash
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
        var result: [MessageInfo] = []
        for i in 0..<list.message_count() {
            if let m = list.message_at(i) {
                result.append(MessageInfo(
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
                ))
            }
        }
        return result.sorted { $0.timestamp > $1.timestamp }
    }

    private static func convertBody(_ result: FfiBodyResult) -> MessageBody {
        var attachments: [AttachmentInfo] = []
        for i in 0..<result.attachment_count() {
            if let info = result.attachment_info_at(i) {
                let bytes = result.attachment_bytes_at(i)
                let data = Data(bytes: bytes.as_ptr(), count: bytes.count)

                var image: NSImage?
                if info.is_image {
                    image = NSImage(data: data)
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
