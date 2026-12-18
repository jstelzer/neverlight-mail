import Foundation

extension MailStore {
    /// Rows a first-page load asks for: a page, or as many as are already
    /// listed so a refresh doesn't shrink the list.
    private func firstPageLimit(key: String) -> UInt32 {
        max(ffi_thread_page_size(), UInt32(clamping: messagesByMailbox[key]?.count ?? 0))
    }

    /// The first page of the mailbox's thread list from the cache only, for
    /// instant display.
    func loadCachedMessages(accountId: String, mailboxId: String) async -> [MessageInfo] {
        guard let session = sessions[accountId] else { return [] }
        let key = mailboxKey(accountId: accountId, mailboxId: mailboxId)
        guard let cached = try? await session.cached_threads(mailboxId, firstPageLimit(key: key)) else {
            return []
        }
        let rows = Self.convertThreads(cached)
        messagesByMailbox[key] = rows
        hasMoreByMailbox[key] = cached.has_more()
        return rows
    }

    /// Sync the account's email changes, then the first page of the
    /// mailbox's thread list (fetched from the server as needed).
    func fetchMessages(accountId: String, mailboxId: String) async throws -> [MessageInfo] {
        guard let session = sessions[accountId] else {
            throw MailStoreError.accountSessionMissing(accountId)
        }
        let key = mailboxKey(accountId: accountId, mailboxId: mailboxId)
        try await session.sync_email_changes()
        let page = try await session.threads_first_page(mailboxId, firstPageLimit(key: key))
        let rows = Self.convertThreads(page)
        messagesByMailbox[key] = rows
        hasMoreByMailbox[key] = page.has_more()
        return rows
    }

    /// Append the page after the mailbox's last row. A thread that got new
    /// mail meanwhile can come back in it: the listed row stays.
    func loadMoreThreads(accountId: String, mailboxId: String) async throws {
        guard let session = sessions[accountId] else {
            throw MailStoreError.accountSessionMissing(accountId)
        }
        let key = mailboxKey(accountId: accountId, mailboxId: mailboxId)
        guard hasMoreByMailbox[key] == true, let last = messagesByMailbox[key]?.last else { return }
        let page = try await session.threads_page_after(mailboxId, last.timestamp, last.threadKey)
        // The list may have been replaced meanwhile; append only where it
        // still ends at the cursor.
        guard messagesByMailbox[key]?.last?.id == last.id else { return }
        let listed = Set(messagesByMailbox[key]?.map(\.id) ?? [])
        let fresh = Self.convertThreads(page).filter { !listed.contains($0.id) }
        messagesByMailbox[key, default: []].append(contentsOf: fresh)
        hasMoreByMailbox[key] = page.has_more()
    }

    func mailboxMessages(accountId: String, mailboxId: String) -> [MessageInfo] {
        messagesByMailbox[mailboxKey(accountId: accountId, mailboxId: mailboxId)] ?? []
    }

    func mailboxSnapshot(accountId: String, mailboxId: String) -> MailboxTocSnapshot {
        let key = mailboxKey(accountId: accountId, mailboxId: mailboxId)
        return MailboxTocSnapshot(
            accountId: accountId,
            mailboxId: mailboxId,
            messages: messagesByMailbox[key] ?? [],
            hasMore: hasMoreByMailbox[key] ?? false
        )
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

    /// The folders of `accountId`, or of every account when nil, connecting
    /// an account that has no session. The accounts are fetched at once, so
    /// one slow server doesn't hold the others' counts back.
    func fetchFoldersWithReconnect(only accountId: String? = nil) async -> [String: [FolderInfo]] {
        let wanted = accounts.filter { accountId == nil || $0.id == accountId }
        let fetched = await withTaskGroup(of: FetchedFolders.self) { group in
            for account in wanted {
                let id = account.id
                let existing = sessions[id]
                group.addTask {
                    let session: FfiJmapSession
                    if let existing {
                        session = existing
                    } else {
                        guard let connected = try? await ffi_connect_account(id) else {
                            return FetchedFolders(accountId: id, connected: nil, folders: nil)
                        }
                        session = connected
                    }
                    let folders = (try? await session.fetch_folders()).map {
                        Self.convertFolders($0, accountId: id)
                    }
                    return FetchedFolders(
                        accountId: id, connected: existing == nil ? session : nil, folders: folders)
                }
            }
            var all: [FetchedFolders] = []
            for await one in group {
                all.append(one)
            }
            return all
        }
        for one in fetched {
            // A session made meanwhile (a reconnect) wins over this one.
            if let connected = one.connected, sessions[one.accountId] == nil {
                sessions[one.accountId] = connected
            }
            if let folders = one.folders {
                foldersByAccount[one.accountId] = folders
            }
        }
        return foldersByAccount
    }

    /// One account's part of `fetchFoldersWithReconnect`.
    struct FetchedFolders: Sendable {
        let accountId: String
        /// A session this fetch connected, to keep.
        let connected: FfiJmapSession?
        let folders: [FolderInfo]?
    }

    /// The first account with unhandled push, or nil after five quiet
    /// minutes. One wait in Rust over every session's (#253): a bridge call
    /// can't be cancelled, so a wait per account held one account's change
    /// until every other account's wait ended.
    func waitForChanges() async -> PushNews? {
        let snapshot = sessions
        guard !snapshot.isEmpty else { return nil }
        let waiter = ffi_push_waiter()
        for session in snapshot.values {
            waiter.watch(session)
        }
        do {
            return Self.pushNews(try await waiter.wait(), from: waiter)
        } catch {
            // A bug in the wait (#283): poll, as when a server has no push,
            // rather than wait again at once.
            return PushNews(accountId: "", kind: .poll(message: errorMessage(error)), count: 0, waiter: waiter)
        }
    }

    nonisolated static func pushNews(_ change: FfiPushChange, from waiter: FfiPushWaiter) -> PushNews? {
        let kind: PushNews.Kind
        switch change.kind {
        case .Nothing:
            return nil
        case .Changed:
            kind = .changed(types: change.types.toString())
        case .Reconnect:
            kind = .reconnect(message: change.message.toString())
        case .Poll:
            kind = .poll(message: change.message.toString())
        }
        return PushNews(accountId: change.account_id.toString(), kind: kind, count: change.count, waiter: waiter)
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

    /// New unread mail since the baseline, but none in `pushed`: accounts
    /// whose server pushes new mail, which has its own banner (#311).
    func unreadDeltaSinceBaseline(skipping pushed: Set<String>) -> MailStoreUnreadDelta {
        Self.unreadDelta(folders: foldersByAccount, baseline: unreadBaseline, skipping: pushed)
    }

    /// `baseline` is keyed "mailboxId-accountId". The badge's inbox total
    /// counts every account; the new mail, every account but `pushed`.
    nonisolated static func unreadDelta(
        folders: [String: [FolderInfo]], baseline: [String: UInt32], skipping pushed: Set<String>
    ) -> MailStoreUnreadDelta {
        var totalNew: UInt32 = 0
        var inboxNew: UInt32 = 0
        var totalInboxUnread = 0
        for (accountId, accountFolders) in folders {
            for folder in accountFolders {
                let isInbox = folder.role == "inbox" || folder.name.uppercased() == "INBOX"
                if isInbox { totalInboxUnread += Int(folder.unreadCount) }
                let previous = baseline["\(folder.mailboxId)-\(accountId)"] ?? 0
                guard !pushed.contains(accountId), folder.unreadCount > previous else { continue }
                let delta = folder.unreadCount - previous
                totalNew += delta
                if isInbox { inboxNew += delta }
            }
        }
        return MailStoreUnreadDelta(totalNew: totalNew, inboxNew: inboxNew, totalInboxUnread: totalInboxUnread)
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
