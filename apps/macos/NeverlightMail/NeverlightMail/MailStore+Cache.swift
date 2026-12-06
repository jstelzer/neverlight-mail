import Foundation

extension MailStore {
    func loadCachedMessages(accountId: String, mailboxId: String) async -> [MessageInfo] {
        guard let session = sessions[accountId] else { return [] }
        guard let cached = try? await session.load_cached_messages(mailboxId) else { return [] }
        let messages = Self.convertMessages(cached)
        messagesByMailbox[mailboxKey(accountId: accountId, mailboxId: mailboxId)] = messages
        return messages
    }

    func fetchMessages(accountId: String, mailboxId: String) async throws -> [MessageInfo] {
        guard let session = sessions[accountId] else {
            throw MailStoreError.accountSessionMissing(accountId)
        }
        let result = try await session.fetch_messages(mailboxId)
        let messages = Self.convertMessages(result)
        messagesByMailbox[mailboxKey(accountId: accountId, mailboxId: mailboxId)] = messages
        reconcileFolderUnreadCount(
            accountId: accountId,
            mailboxId: mailboxId,
            unreadCount: unreadCount(from: messages)
        )
        return messages
    }

    func mailboxMessages(accountId: String, mailboxId: String) -> [MessageInfo] {
        messagesByMailbox[mailboxKey(accountId: accountId, mailboxId: mailboxId)] ?? []
    }

    func mailboxSnapshot(accountId: String, mailboxId: String) -> MailboxTocSnapshot {
        MailboxTocSnapshot(
            accountId: accountId,
            mailboxId: mailboxId,
            messages: mailboxMessages(accountId: accountId, mailboxId: mailboxId)
        )
    }

    func replaceMailboxMessages(accountId: String, mailboxId: String, messages: [MessageInfo]) {
        messagesByMailbox[mailboxKey(accountId: accountId, mailboxId: mailboxId)] = messages
    }

    func removeMessageFromMailbox(accountId: String, mailboxId: String, messageId: String) {
        let key = mailboxKey(accountId: accountId, mailboxId: mailboxId)
        guard var current = messagesByMailbox[key] else { return }
        current.removeAll { $0.id == messageId }
        messagesByMailbox[key] = current
    }

    func upsertMessageInMailbox(accountId: String, mailboxId: String, message: MessageInfo) {
        let key = mailboxKey(accountId: accountId, mailboxId: mailboxId)
        var current = messagesByMailbox[key] ?? []
        if let idx = current.firstIndex(where: { $0.id == message.id }) {
            current[idx] = message
        } else {
            current.append(message)
        }
        messagesByMailbox[key] = current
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
            let session: FfiJmapSession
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

    func waitForChanges() async throws -> (accountId: String, changedTypes: String)? {
        let snapshot = sessions
        guard !snapshot.isEmpty else { return nil }
        return try await withThrowingTaskGroup(of: (String, String)?.self) { group in
            for (accountId, session) in snapshot {
                group.addTask {
                    let changedTypes = try await session.wait_for_changes().toString()
                    if changedTypes.isEmpty { return nil }
                    return (accountId, changedTypes)
                }
            }
            var result: (String, String)?
            while let next = try await group.next() {
                if let pair = next {
                    result = pair
                    group.cancelAll()
                    break
                }
            }
            return result
        }
    }

    func snapshotUnreadBaseline() {
        var snapshot: [String: UInt32] = [:]
        for (accountId, folders) in foldersByAccount {
            for folder in folders {
                snapshot["\(folder.mailboxId)-\(accountId)"] = folder.unreadCount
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
                let key = "\(folder.mailboxId)-\(accountId)"
                let previous = unreadBaseline[key] ?? 0
                if folder.unreadCount > previous {
                    let delta = folder.unreadCount - previous
                    totalNew += delta
                    if folder.role == "inbox" || folder.name.uppercased() == "INBOX" {
                        inboxNew += delta
                    }
                }
                if folder.role == "inbox" || folder.name.uppercased() == "INBOX" {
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

    func applyUnreadDelta(accountId: String, mailboxId: String, delta: Int32) {
        guard var folders = foldersByAccount[accountId] else { return }
        guard let idx = folders.firstIndex(where: { $0.mailboxId == mailboxId }) else { return }
        let next = Int32(folders[idx].unreadCount) + delta
        folders[idx].unreadCount = UInt32(max(0, next))
        foldersByAccount[accountId] = folders
    }

    func foldersSnapshot() -> [String: [FolderInfo]] {
        foldersByAccount
    }

    func accountIdForMailbox(_ mailboxId: String) -> String? {
        accountId(for: mailboxId)
    }
}
