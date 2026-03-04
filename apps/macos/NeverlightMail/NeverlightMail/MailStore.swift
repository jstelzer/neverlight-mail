import Foundation

private func storeErrorMessage(_ error: any Error) -> String {
    if let rs = error as? RustString {
        return rs.toString()
    }
    return error.localizedDescription
}

enum MailStoreError: LocalizedError, Sendable {
    case noSession
    case accountSessionMissing(String)

    var errorDescription: String? {
        switch self {
        case .noSession:
            return "No active mail session"
        case let .accountSessionMissing(accountId):
            return "No active mail session for account \(accountId)"
        }
    }
}

struct MailStoreConnectResult: Sendable {
    let accounts: [AccountInfo]
    let foldersByAccount: [String: [FolderInfo]]
    let selectedFolder: FolderInfo?
    let errors: [String]
}

struct MailStoreAttachmentPayload: Sendable {
    let id: Int
    let filename: String
    let mimeType: String
    let dataSize: UInt64
    let isImage: Bool
    let data: Data
}

struct MailStoreBodyPayload: Sendable {
    let markdown: String
    let plain: String
    let attachments: [MailStoreAttachmentPayload]
}

struct MailStoreUnreadDelta: Sendable {
    let totalNew: UInt32
    let inboxNew: UInt32
    let totalInboxUnread: Int
}

actor MailStore {
    private var sessions: [String: FfiImapSession] = [:]
    private var accounts: [AccountInfo] = []
    private var foldersByAccount: [String: [FolderInfo]] = [:]
    private var unreadBaseline: [String: UInt32] = [:]

    func clearAll() {
        sessions.removeAll()
        accounts = []
        foldersByAccount = [:]
        unreadBaseline = [:]
    }

    func sessionCount() -> Int {
        sessions.count
    }

    func connectAll() async throws -> MailStoreConnectResult {
        let accountList = try ffi_resolve_accounts()
        accounts = Self.convertAccounts(accountList)
        let accountIds = Set(accounts.map(\.id))
        sessions = sessions.filter { accountIds.contains($0.key) }
        foldersByAccount = foldersByAccount.filter { accountIds.contains($0.key) }

        guard !accounts.isEmpty else {
            sessions.removeAll()
            foldersByAccount = [:]
            return MailStoreConnectResult(
                accounts: [],
                foldersByAccount: [:],
                selectedFolder: nil,
                errors: []
            )
        }

        var errors: [String] = []
        for account in accounts {
            do {
                let sess = try await ffi_connect_account(account.id)
                sessions[account.id] = sess

                if let cached = try? await sess.load_cached_folders() {
                    let cachedFolders = Self.convertFolders(cached, accountId: account.id)
                    if !cachedFolders.isEmpty {
                        foldersByAccount[account.id] = cachedFolders
                    }
                }

                let folderList = try await sess.fetch_folders()
                foldersByAccount[account.id] = Self.convertFolders(folderList, accountId: account.id)
            } catch {
                errors.append("Failed to connect \(account.label): \(storeErrorMessage(error))")
            }
        }

        let selectedFolder: FolderInfo?
        if let firstAccount = accounts.first,
           let folders = foldersByAccount[firstAccount.id] {
            selectedFolder = folders.first(where: { $0.name.uppercased() == "INBOX" }) ?? folders.first
        } else {
            selectedFolder = nil
        }

        return MailStoreConnectResult(
            accounts: accounts,
            foldersByAccount: foldersByAccount,
            selectedFolder: selectedFolder,
            errors: errors
        )
    }

    func reconnectAccount(_ accountId: String) async -> Bool {
        do {
            let session = try await ffi_connect_account(accountId)
            sessions[accountId] = session
            return true
        } catch {
            return false
        }
    }

    func loadCachedMessages(accountId: String, mailboxHash: UInt64) async -> [MessageInfo] {
        guard let session = sessions[accountId] else { return [] }
        guard let cached = try? await session.load_cached_messages(mailboxHash) else { return [] }
        return Self.convertMessages(cached)
    }

    func fetchMessages(accountId: String, mailboxHash: UInt64) async throws -> [MessageInfo] {
        guard let session = sessions[accountId] else {
            throw MailStoreError.accountSessionMissing(accountId)
        }
        let result = try await session.fetch_messages(mailboxHash)
        return Self.convertMessages(result)
    }

    func fetchFoldersForAllAccounts() async -> [String: [FolderInfo]] {
        for account in accounts {
            guard let session = sessions[account.id] else { continue }
            if let folderList = try? await session.fetch_folders() {
                foldersByAccount[account.id] = Self.convertFolders(folderList, accountId: account.id)
            }
        }
        return foldersByAccount
    }

    func fetchFoldersForAllAccountsWithReconnect() async -> [String: [FolderInfo]] {
        for account in accounts {
            let session: FfiImapSession
            if let existing = sessions[account.id] {
                session = existing
            } else {
                guard let reconnected = try? await ffi_connect_account(account.id) else { continue }
                sessions[account.id] = reconnected
                session = reconnected
            }
            if let folderList = try? await session.fetch_folders() {
                foldersByAccount[account.id] = Self.convertFolders(folderList, accountId: account.id)
            }
        }
        return foldersByAccount
    }

    func waitForChanges() async throws -> String? {
        let snapshot = sessions
        guard !snapshot.isEmpty else { return nil }
        return try await withThrowingTaskGroup(of: String?.self) { group in
            for (accountId, session) in snapshot {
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
    }

    func snapshotUnreadBaseline() {
        var snapshot: [String: UInt32] = [:]
        for (accountId, folders) in foldersByAccount {
            for folder in folders {
                snapshot["\(folder.mailboxHash)-\(accountId)"] = folder.unreadCount
            }
        }
        unreadBaseline = snapshot
    }

    func unreadDeltaSinceBaseline() -> MailStoreUnreadDelta {
        var totalNew: UInt32 = 0
        var inboxNew: UInt32 = 0
        var totalInboxUnread = 0

        for (accountId, folders) in foldersByAccount {
            for folder in folders {
                let key = "\(folder.mailboxHash)-\(accountId)"
                let previous = unreadBaseline[key] ?? 0
                if folder.unreadCount > previous {
                    let delta = folder.unreadCount - previous
                    totalNew += delta
                    if folder.name.uppercased() == "INBOX" {
                        inboxNew += delta
                    }
                }
                if folder.name.uppercased() == "INBOX" {
                    totalInboxUnread += Int(folder.unreadCount)
                }
            }
        }

        return MailStoreUnreadDelta(
            totalNew: totalNew,
            inboxNew: inboxNew,
            totalInboxUnread: totalInboxUnread
        )
    }

    func applyUnreadDelta(accountId: String, mailboxHash: UInt64, delta: Int32) {
        guard var folders = foldersByAccount[accountId] else { return }
        guard let idx = folders.firstIndex(where: { $0.mailboxHash == mailboxHash }) else { return }
        let next = Int32(folders[idx].unreadCount) + delta
        folders[idx].unreadCount = UInt32(max(0, next))
        foldersByAccount[accountId] = folders
    }

    private func accountId(for mailboxHash: UInt64) -> String? {
        for (accountId, folders) in foldersByAccount {
            if folders.contains(where: { $0.mailboxHash == mailboxHash }) {
                return accountId
            }
        }
        return nil
    }

    private func sessionFor(mailboxHash: UInt64, accountHint: String?) -> FfiImapSession? {
        if let accountHint, let session = sessions[accountHint] {
            return session
        }
        if let accountId = accountId(for: mailboxHash), let session = sessions[accountId] {
            return session
        }
        return sessions.values.first
    }

    func fetchBody(
        accountHint: String?,
        mailboxHash: UInt64,
        envelopeHash: UInt64
    ) async throws -> MailStoreBodyPayload {
        guard let session = sessionFor(mailboxHash: mailboxHash, accountHint: accountHint) else {
            throw MailStoreError.noSession
        }
        let result = try await session.fetch_body(envelopeHash)
        return Self.convertBodyPayload(result)
    }

    func setFlag(
        accountHint: String?,
        mailboxHash: UInt64,
        envelopeHash: UInt64,
        flag: String,
        value: Bool
    ) async throws {
        guard let session = sessionFor(mailboxHash: mailboxHash, accountHint: accountHint) else {
            throw MailStoreError.noSession
        }
        try await session.set_flag(envelopeHash, mailboxHash, flag, value)
    }

    func moveMessage(
        accountId: String,
        envelopeHash: UInt64,
        sourceMailboxHash: UInt64,
        destinationMailboxHash: UInt64
    ) async throws {
        guard let session = sessions[accountId] else {
            throw MailStoreError.accountSessionMissing(accountId)
        }
        try await session.move_message(envelopeHash, sourceMailboxHash, destinationMailboxHash)
    }

    func search(query: String, accountHint: String?) async throws -> [MessageInfo] {
        let session: FfiImapSession?
        if let accountHint {
            session = sessions[accountHint]
        } else {
            session = sessions.values.first
        }
        guard let session else { throw MailStoreError.noSession }
        let result = try await session.search(query)
        return Self.convertMessages(result)
    }

    func sendMessage(
        accountHint: String?,
        to: String,
        subject: String,
        body: String,
        inReplyTo: String?,
        references: String?
    ) async throws {
        let session: FfiImapSession?
        if let accountHint {
            session = sessions[accountHint]
        } else {
            session = sessions.values.first
        }
        guard let session else { throw MailStoreError.noSession }
        try await session.send_message(to, subject, body, inReplyTo, references)
    }

    func sendMessageWithAttachments(
        accountHint: String?,
        to: String,
        subject: String,
        body: String,
        inReplyTo: String?,
        references: String?,
        attachments: [ComposeAttachment]
    ) async throws {
        let session: FfiImapSession?
        if let accountHint {
            session = sessions[accountHint]
        } else {
            session = sessions.values.first
        }
        guard let session else { throw MailStoreError.noSession }
        let ffiAtts = ffi_new_attachments()
        for att in attachments {
            let rustVec = RustVec<UInt8>()
            for byte in att.data {
                rustVec.push(value: byte)
            }
            ffiAtts.add(att.filename, att.mimeType, rustVec)
        }
        try await session.send_message_with_attachments(
            to, subject, body, inReplyTo, references, ffiAtts
        )
    }

    // MARK: - Conversions

    nonisolated private static func convertAccounts(_ list: FfiAccountList) -> [AccountInfo] {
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

    nonisolated private static func convertFolders(_ list: FfiFolderList, accountId: String) -> [FolderInfo] {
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

    nonisolated private static func folderSortKey(_ name: String) -> (Int, String) {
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

    nonisolated private static func convertMessages(_ list: FfiMessageList) -> [MessageInfo] {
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

    nonisolated private static func convertBodyPayload(_ result: FfiBodyResult) -> MailStoreBodyPayload {
        var attachments: [MailStoreAttachmentPayload] = []
        for i in 0..<result.attachment_count() {
            if let info = result.attachment_info_at(i) {
                let bytes = result.attachment_bytes_at(i)
                let data = Data(bytes: bytes.as_ptr(), count: bytes.count)
                attachments.append(MailStoreAttachmentPayload(
                    id: Int(i),
                    filename: info.filename.toString(),
                    mimeType: info.mime_type.toString(),
                    dataSize: info.data_size,
                    isImage: info.is_image,
                    data: data
                ))
            }
        }
        return MailStoreBodyPayload(
            markdown: result.body_markdown().toString(),
            plain: result.body_plain().toString(),
            attachments: attachments
        )
    }
}
