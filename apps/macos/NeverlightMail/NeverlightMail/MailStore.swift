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

struct MailStoreRefreshLaneSnapshot: Sendable {
    let isRefreshing: Bool
    let refreshPending: Bool
    let lastStartedAt: Date
    let completionCount: UInt64
}

struct MailboxTocSnapshot: Sendable {
    let accountId: String
    let mailboxHash: UInt64
    let messages: [MessageInfo]
}

struct MailStoreFolderSelectionTicket: Sendable {
    let laneGeneration: UInt64
    let operationGeneration: UInt64
}

struct MailStoreMessageSelectionTicket: Sendable {
    let laneGeneration: UInt64
    let operationGeneration: UInt64
}

struct MailStoreSearchTicket: Sendable {
    let laneGeneration: UInt64
    let operationGeneration: UInt64
}

struct MailStoreOperationTicket: Sendable {
    let generation: UInt64
}

enum MailStoreLifecycleIntent: Sendable {
    case scenePhase
    case reconnect
    case submitSetup
    case submitPassword
    case sendCompose
    case refreshDiagnostics
}

enum MailStoreMutationAction: String, Sendable {
    case move
    case delete
}

enum MailStoreMutationPostcondition: Sendable {
    case skippedNoSourceAccount
    case removed
    case stillPresent
    case checkFailed
}

struct MailStoreMutationResult: Sendable {
    let action: MailStoreMutationAction
    let sourceAccountId: String?
    let sourceMailboxHash: UInt64
    let destinationAccountId: String?
    let destinationMailboxHash: UInt64?
    let destinationFolderName: String?
    let postcondition: MailStoreMutationPostcondition
}

struct MailStoreFlagMutationResult: Sendable {
    let sourceAccountId: String?
    let mailboxHash: UInt64
    let updatedMessage: MessageInfo
}

struct MailStoreOptimisticDeleteContext: Sendable {
    let sourceAccountId: String?
    let sourceMailboxHash: UInt64
    let message: MessageInfo
    let unreadAdjusted: Bool
}

actor MailStore {
    private struct LaneState {
        var nextTicket: UInt64 = 0
        var servingTicket: UInt64 = 0
    }

    private var sessions: [String: FfiImapSession] = [:]
    private var accounts: [AccountInfo] = []
    private var foldersByAccount: [String: [FolderInfo]] = [:]
    private var messagesByMailbox: [String: [MessageInfo]] = [:]
    private var unreadBaseline: [String: UInt32] = [:]
    private(set) var reconnectAttempts: [String: UInt32] = [:]
    private(set) var lastError: [String: String] = [:]
    private var folderSelectionGeneration: UInt64 = 0
    private var messageSelectionGeneration: UInt64 = 0
    private var searchGeneration: UInt64 = 0
    private var operationGeneration: UInt64 = 0
    private var refreshIsRefreshing = false
    private var refreshPending = false
    private var refreshLastStartedAt: Date = .distantPast
    private var refreshCompletionCount: UInt64 = 0
    private let refreshMinInterval: TimeInterval = 1.5
    private var mutationLane = LaneState()
    private var flagLane = LaneState()
    private var folderIntentTask: Task<Void, Never>?
    private var messageIntentTask: Task<Void, Never>?
    private var searchIntentTask: Task<Void, Never>?
    private var refreshIntentTask: Task<Void, Never>?
    private var lifecycleIntentTasks: [MailStoreLifecycleIntent: Task<Void, Never>] = [:]

    func clearAll() {
        cancelLifecycleIntentTasks()
        cancelMailboxIntentTasks()
        sessions.removeAll()
        accounts = []
        foldersByAccount = [:]
        messagesByMailbox = [:]
        unreadBaseline = [:]
        reconnectAttempts = [:]
        lastError = [:]
        folderSelectionGeneration = 0
        messageSelectionGeneration = 0
        searchGeneration = 0
        operationGeneration &+= 1
        refreshIsRefreshing = false
        refreshPending = false
        refreshLastStartedAt = .distantPast
        refreshCompletionCount = 0
        mutationLane = LaneState()
        flagLane = LaneState()
    }

    func scheduleLatestFolderIntent(
        _ operation: @escaping @MainActor @Sendable () async -> Void
    ) {
        folderIntentTask?.cancel()
        folderIntentTask = Task { @MainActor in
            guard !Task.isCancelled else { return }
            await operation()
        }
    }

    func scheduleLatestMessageIntent(
        _ operation: @escaping @MainActor @Sendable () async -> Void
    ) {
        messageIntentTask?.cancel()
        messageIntentTask = Task { @MainActor in
            guard !Task.isCancelled else { return }
            await operation()
        }
    }

    func scheduleLatestSearchIntent(
        _ operation: @escaping @MainActor @Sendable () async -> Void
    ) {
        searchIntentTask?.cancel()
        searchIntentTask = Task { @MainActor in
            guard !Task.isCancelled else { return }
            await operation()
        }
    }

    func scheduleLatestRefreshIntent(
        _ operation: @escaping @MainActor @Sendable () async -> Void
    ) {
        refreshIntentTask?.cancel()
        refreshIntentTask = Task { @MainActor in
            guard !Task.isCancelled else { return }
            await operation()
        }
    }

    func scheduleLatestLifecycleIntent(
        _ intent: MailStoreLifecycleIntent,
        _ operation: @escaping @MainActor @Sendable () async -> Void
    ) {
        lifecycleIntentTasks[intent]?.cancel()
        lifecycleIntentTasks[intent] = Task { @MainActor in
            guard !Task.isCancelled else { return }
            await operation()
        }
    }

    func cancelFolderIntentTask() {
        folderIntentTask?.cancel()
        folderIntentTask = nil
    }

    func cancelSearchIntentTask() {
        searchIntentTask?.cancel()
        searchIntentTask = nil
    }

    func cancelMailboxIntentTasks() {
        folderIntentTask?.cancel()
        folderIntentTask = nil
        messageIntentTask?.cancel()
        messageIntentTask = nil
        searchIntentTask?.cancel()
        searchIntentTask = nil
        refreshIntentTask?.cancel()
        refreshIntentTask = nil
    }

    func cancelLifecycleIntentTasks() {
        for task in lifecycleIntentTasks.values {
            task.cancel()
        }
        lifecycleIntentTasks.removeAll()
    }

    func withMutationLane<T: Sendable>(
        _ operation: @Sendable () async throws -> T
    ) async throws -> T {
        let ticket = mutationLane.nextTicket &+ 1
        mutationLane.nextTicket = ticket
        while mutationLane.servingTicket &+ 1 != ticket {
            try Task.checkCancellation()
            try await Task.sleep(for: .milliseconds(2))
        }
        defer { mutationLane.servingTicket = ticket }
        return try await operation()
    }

    func withFlagLane<T: Sendable>(
        _ operation: @Sendable () async throws -> T
    ) async throws -> T {
        let ticket = flagLane.nextTicket &+ 1
        flagLane.nextTicket = ticket
        while flagLane.servingTicket &+ 1 != ticket {
            try Task.checkCancellation()
            try await Task.sleep(for: .milliseconds(2))
        }
        defer { flagLane.servingTicket = ticket }
        return try await operation()
    }

    func beginFolderSelectionGeneration() -> UInt64 {
        folderSelectionGeneration &+= 1
        return folderSelectionGeneration
    }

    func isCurrentFolderSelectionGeneration(_ generation: UInt64) -> Bool {
        generation == folderSelectionGeneration
    }

    func beginMessageSelectionGeneration() -> UInt64 {
        messageSelectionGeneration &+= 1
        return messageSelectionGeneration
    }

    func isCurrentMessageSelectionGeneration(_ generation: UInt64) -> Bool {
        generation == messageSelectionGeneration
    }

    func beginSearchGeneration() -> UInt64 {
        searchGeneration &+= 1
        return searchGeneration
    }

    func isCurrentSearchGeneration(_ generation: UInt64) -> Bool {
        generation == searchGeneration
    }

    func invalidateOperationGenerations() {
        folderSelectionGeneration &+= 1
        messageSelectionGeneration &+= 1
        searchGeneration &+= 1
        operationGeneration &+= 1
    }

    private func isCurrentOperationGeneration(_ generation: UInt64) -> Bool {
        generation == operationGeneration
    }

    func beginOperationTicket() -> MailStoreOperationTicket {
        MailStoreOperationTicket(generation: operationGeneration)
    }

    func isCurrentOperationTicket(_ ticket: MailStoreOperationTicket) -> Bool {
        isCurrentOperationGeneration(ticket.generation)
    }

    func beginFolderSelectionTicket() -> MailStoreFolderSelectionTicket {
        MailStoreFolderSelectionTicket(
            laneGeneration: beginFolderSelectionGeneration(),
            operationGeneration: operationGeneration
        )
    }

    func isCurrentFolderSelectionTicket(_ ticket: MailStoreFolderSelectionTicket) -> Bool {
        isCurrentFolderSelectionGeneration(ticket.laneGeneration)
            && isCurrentOperationGeneration(ticket.operationGeneration)
    }

    func beginMessageSelectionTicket() -> MailStoreMessageSelectionTicket {
        MailStoreMessageSelectionTicket(
            laneGeneration: beginMessageSelectionGeneration(),
            operationGeneration: operationGeneration
        )
    }

    func isCurrentMessageSelectionTicket(_ ticket: MailStoreMessageSelectionTicket) -> Bool {
        isCurrentMessageSelectionGeneration(ticket.laneGeneration)
            && isCurrentOperationGeneration(ticket.operationGeneration)
    }

    func beginSearchTicket() -> MailStoreSearchTicket {
        MailStoreSearchTicket(
            laneGeneration: beginSearchGeneration(),
            operationGeneration: operationGeneration
        )
    }

    func isCurrentSearchTicket(_ ticket: MailStoreSearchTicket) -> Bool {
        isCurrentSearchGeneration(ticket.laneGeneration)
            && isCurrentOperationGeneration(ticket.operationGeneration)
    }

    func requestRefreshDecision(force: Bool, now: Date) -> RefreshRequestDecision {
        let decision = RefreshPolicy.decideRequest(
            isRefreshing: refreshIsRefreshing,
            force: force,
            lastStartedAt: refreshLastStartedAt,
            minInterval: refreshMinInterval,
            now: now
        )
        switch decision {
        case .queued:
            refreshPending = true
        case .startNow:
            refreshIsRefreshing = true
            refreshLastStartedAt = now
        case .throttled:
            break
        }
        return decision
    }

    func completeRefreshCycle(startedAt: Date) -> Bool {
        guard refreshIsRefreshing, refreshLastStartedAt == startedAt else {
            return false
        }
        refreshIsRefreshing = false
        let runQueuedRefresh = refreshPending
        refreshPending = false
        refreshCompletionCount &+= 1
        return runQueuedRefresh
    }

    func refreshLaneSnapshot() -> MailStoreRefreshLaneSnapshot {
        MailStoreRefreshLaneSnapshot(
            isRefreshing: refreshIsRefreshing,
            refreshPending: refreshPending,
            lastStartedAt: refreshLastStartedAt,
            completionCount: refreshCompletionCount
        )
    }

    func resetRefreshLane() {
        refreshIsRefreshing = false
        refreshPending = false
        refreshLastStartedAt = .distantPast
        refreshCompletionCount = 0
    }

#if DEBUG
    func debugSetRefreshLaneState(isRefreshing: Bool, refreshPending: Bool, lastStartedAt: Date) {
        refreshIsRefreshing = isRefreshing
        self.refreshPending = refreshPending
        refreshLastStartedAt = lastStartedAt
    }

    func debugIncrementRefreshCompletionCount() {
        refreshCompletionCount &+= 1
    }
#endif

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
            reconnectAttempts[accountId] = 0
            lastError.removeValue(forKey: accountId)
            return true
        } catch {
            reconnectAttempts[accountId] = (reconnectAttempts[accountId] ?? 0) + 1
            lastError[accountId] = storeErrorMessage(error)
            return false
        }
    }

    @discardableResult
    func dropSession(_ accountId: String) -> String? {
        guard sessions.removeValue(forKey: accountId) != nil else { return nil }
        let label = accounts.first(where: { $0.id == accountId })?.label
        return label ?? accountId
    }

    func hasSession(_ accountId: String) -> Bool {
        sessions[accountId] != nil
    }

    func reconnectBackoff(_ accountId: String) -> TimeInterval {
        let attempts = reconnectAttempts[accountId] ?? 0
        switch attempts {
        case 0: return 5
        case 1: return 15
        case 2: return 30
        default: return 60
        }
    }

    func forceResetRefreshLane() -> UInt64 {
        refreshIsRefreshing = false
        refreshPending = false
        operationGeneration &+= 1
        return operationGeneration
    }

    func loadCachedMessages(accountId: String, mailboxHash: UInt64) async -> [MessageInfo] {
        guard let session = sessions[accountId] else { return [] }
        guard let cached = try? await session.load_cached_messages(mailboxHash) else { return [] }
        let messages = Self.convertMessages(cached)
        messagesByMailbox[mailboxKey(accountId: accountId, mailboxHash: mailboxHash)] = messages
        return messages
    }

    func fetchMessages(accountId: String, mailboxHash: UInt64) async throws -> [MessageInfo] {
        guard let session = sessions[accountId] else {
            throw MailStoreError.accountSessionMissing(accountId)
        }
        let result = try await session.fetch_messages(mailboxHash)
        let messages = Self.convertMessages(result)
        messagesByMailbox[mailboxKey(accountId: accountId, mailboxHash: mailboxHash)] = messages
        reconcileFolderUnreadCount(
            accountId: accountId,
            mailboxHash: mailboxHash,
            unreadCount: unreadCount(from: messages)
        )
        return messages
    }

    func mailboxMessages(accountId: String, mailboxHash: UInt64) -> [MessageInfo] {
        messagesByMailbox[mailboxKey(accountId: accountId, mailboxHash: mailboxHash)] ?? []
    }

    func mailboxSnapshot(accountId: String, mailboxHash: UInt64) -> MailboxTocSnapshot {
        MailboxTocSnapshot(
            accountId: accountId,
            mailboxHash: mailboxHash,
            messages: mailboxMessages(accountId: accountId, mailboxHash: mailboxHash)
        )
    }

    func replaceMailboxMessages(accountId: String, mailboxHash: UInt64, messages: [MessageInfo]) {
        messagesByMailbox[mailboxKey(accountId: accountId, mailboxHash: mailboxHash)] = messages
    }

    func removeMessageFromMailbox(accountId: String, mailboxHash: UInt64, messageId: String) {
        let key = mailboxKey(accountId: accountId, mailboxHash: mailboxHash)
        guard var current = messagesByMailbox[key] else { return }
        current.removeAll { $0.id == messageId }
        messagesByMailbox[key] = current
    }

    func upsertMessageInMailbox(accountId: String, mailboxHash: UInt64, message: MessageInfo) {
        let key = mailboxKey(accountId: accountId, mailboxHash: mailboxHash)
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

    func foldersSnapshot() -> [String: [FolderInfo]] {
        foldersByAccount
    }

    func accountIdForMailbox(_ mailboxHash: UInt64) -> String? {
        accountId(for: mailboxHash)
    }

    private func accountId(for mailboxHash: UInt64) -> String? {
        for (accountId, folders) in foldersByAccount {
            if folders.contains(where: { $0.mailboxHash == mailboxHash }) {
                return accountId
            }
        }
        return nil
    }

    private func mailboxKey(accountId: String, mailboxHash: UInt64) -> String {
        "\(accountId)-\(mailboxHash)"
    }

    private func unreadCount(from messages: [MessageInfo]) -> UInt32 {
        let count = messages.reduce(into: 0) { partial, message in
            if !message.isRead {
                partial += 1
            }
        }
        return UInt32(clamping: count)
    }

    private func reconcileFolderUnreadCount(accountId: String, mailboxHash: UInt64, unreadCount: UInt32) {
        guard var folders = foldersByAccount[accountId] else { return }
        guard let idx = folders.firstIndex(where: { $0.mailboxHash == mailboxHash }) else { return }
        folders[idx].unreadCount = unreadCount
        foldersByAccount[accountId] = folders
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

    func mutateMove(
        message: MessageInfo,
        destination: FolderInfo,
        applyLocalMutation: Bool = true
    ) async throws -> MailStoreMutationResult {
        let sourceAccountId = accountId(for: message.mailboxHash)
        try await moveMessage(
            accountId: destination.accountId,
            envelopeHash: message.envelopeHash,
            sourceMailboxHash: message.mailboxHash,
            destinationMailboxHash: destination.mailboxHash
        )
        if applyLocalMutation {
            if let sourceAccountId {
                removeMessageFromMailbox(
                    accountId: sourceAccountId,
                    mailboxHash: message.mailboxHash,
                    messageId: message.id
                )
            }
            if !message.isRead {
                if let sourceAccountId {
                    applyUnreadDelta(accountId: sourceAccountId, mailboxHash: message.mailboxHash, delta: -1)
                }
                applyUnreadDelta(accountId: destination.accountId, mailboxHash: destination.mailboxHash, delta: 1)
            }
        }
        let postcondition = await verifyMessageRemovedPostcondition(
            message: message,
            sourceAccountId: sourceAccountId
        )
        return MailStoreMutationResult(
            action: .move,
            sourceAccountId: sourceAccountId,
            sourceMailboxHash: message.mailboxHash,
            destinationAccountId: destination.accountId,
            destinationMailboxHash: destination.mailboxHash,
            destinationFolderName: destination.name,
            postcondition: postcondition
        )
    }

    func mutateDelete(message: MessageInfo, applyLocalMutation: Bool = true) async throws -> MailStoreMutationResult {
        if let trash = trashFolder(for: message.mailboxHash), message.mailboxHash != trash.mailboxHash {
            let moved = try await mutateMove(
                message: message,
                destination: trash,
                applyLocalMutation: applyLocalMutation
            )
            return MailStoreMutationResult(
                action: .delete,
                sourceAccountId: moved.sourceAccountId,
                sourceMailboxHash: moved.sourceMailboxHash,
                destinationAccountId: moved.destinationAccountId,
                destinationMailboxHash: moved.destinationMailboxHash,
                destinationFolderName: moved.destinationFolderName,
                postcondition: moved.postcondition
            )
        }

        let sourceAccountId = accountId(for: message.mailboxHash)
        try await setFlag(
            accountHint: sourceAccountId,
            mailboxHash: message.mailboxHash,
            envelopeHash: message.envelopeHash,
            flag: "deleted",
            value: true
        )
        if applyLocalMutation {
            if let sourceAccountId {
                removeMessageFromMailbox(
                    accountId: sourceAccountId,
                    mailboxHash: message.mailboxHash,
                    messageId: message.id
                )
            }
            if !message.isRead, let sourceAccountId {
                applyUnreadDelta(accountId: sourceAccountId, mailboxHash: message.mailboxHash, delta: -1)
            }
        }
        let postcondition = await verifyMessageRemovedPostcondition(
            message: message,
            sourceAccountId: sourceAccountId
        )
        return MailStoreMutationResult(
            action: .delete,
            sourceAccountId: sourceAccountId,
            sourceMailboxHash: message.mailboxHash,
            destinationAccountId: nil,
            destinationMailboxHash: nil,
            destinationFolderName: nil,
            postcondition: postcondition
        )
    }

    func beginOptimisticDelete(message: MessageInfo) -> MailStoreOptimisticDeleteContext {
        let sourceAccountId = accountId(for: message.mailboxHash)
        let unreadAdjusted = !message.isRead && sourceAccountId != nil
        if let sourceAccountId {
            removeMessageFromMailbox(
                accountId: sourceAccountId,
                mailboxHash: message.mailboxHash,
                messageId: message.id
            )
            if unreadAdjusted {
                applyUnreadDelta(accountId: sourceAccountId, mailboxHash: message.mailboxHash, delta: -1)
            }
        }
        return MailStoreOptimisticDeleteContext(
            sourceAccountId: sourceAccountId,
            sourceMailboxHash: message.mailboxHash,
            message: message,
            unreadAdjusted: unreadAdjusted
        )
    }

    func rollbackOptimisticDelete(_ context: MailStoreOptimisticDeleteContext) {
        guard let sourceAccountId = context.sourceAccountId else { return }
        upsertMessageInMailbox(
            accountId: sourceAccountId,
            mailboxHash: context.sourceMailboxHash,
            message: context.message
        )
        if context.unreadAdjusted {
            applyUnreadDelta(accountId: sourceAccountId, mailboxHash: context.sourceMailboxHash, delta: 1)
        }
    }

    func mutateToggleRead(message: MessageInfo) async throws -> MailStoreFlagMutationResult {
        let sourceAccountId = accountId(for: message.mailboxHash)
        let newValue = !message.isRead
        try await setFlag(
            accountHint: sourceAccountId,
            mailboxHash: message.mailboxHash,
            envelopeHash: message.envelopeHash,
            flag: "seen",
            value: newValue
        )
        let updated = MessageInfo(
            id: message.id,
            uid: message.uid,
            subject: message.subject,
            from: message.from,
            to: message.to,
            date: message.date,
            isRead: newValue,
            isStarred: message.isStarred,
            hasAttachments: message.hasAttachments,
            threadDepth: message.threadDepth,
            timestamp: message.timestamp,
            envelopeHash: message.envelopeHash,
            mailboxHash: message.mailboxHash
        )
        if let sourceAccountId {
            upsertMessageInMailbox(
                accountId: sourceAccountId,
                mailboxHash: message.mailboxHash,
                message: updated
            )
            applyUnreadDelta(
                accountId: sourceAccountId,
                mailboxHash: message.mailboxHash,
                delta: newValue ? -1 : 1
            )
        }
        return MailStoreFlagMutationResult(
            sourceAccountId: sourceAccountId,
            mailboxHash: message.mailboxHash,
            updatedMessage: updated
        )
    }

    func mutateToggleStar(message: MessageInfo) async throws -> MailStoreFlagMutationResult {
        let sourceAccountId = accountId(for: message.mailboxHash)
        let newValue = !message.isStarred
        try await setFlag(
            accountHint: sourceAccountId,
            mailboxHash: message.mailboxHash,
            envelopeHash: message.envelopeHash,
            flag: "flagged",
            value: newValue
        )
        let updated = MessageInfo(
            id: message.id,
            uid: message.uid,
            subject: message.subject,
            from: message.from,
            to: message.to,
            date: message.date,
            isRead: message.isRead,
            isStarred: newValue,
            hasAttachments: message.hasAttachments,
            threadDepth: message.threadDepth,
            timestamp: message.timestamp,
            envelopeHash: message.envelopeHash,
            mailboxHash: message.mailboxHash
        )
        if let sourceAccountId {
            upsertMessageInMailbox(
                accountId: sourceAccountId,
                mailboxHash: message.mailboxHash,
                message: updated
            )
        }
        return MailStoreFlagMutationResult(
            sourceAccountId: sourceAccountId,
            mailboxHash: message.mailboxHash,
            updatedMessage: updated
        )
    }

    private func trashFolder(for mailboxHash: UInt64) -> FolderInfo? {
        guard let accountId = accountId(for: mailboxHash),
              let folders = foldersByAccount[accountId] else {
            return nil
        }
        return folders.first { folder in
            let upper = folder.name.uppercased()
            return upper == "TRASH" || upper == "DELETED ITEMS" || upper == "[GMAIL]/TRASH"
        }
    }

    private func verifyMessageRemovedPostcondition(
        message: MessageInfo,
        sourceAccountId: String?
    ) async -> MailStoreMutationPostcondition {
        guard let sourceAccountId else { return .skippedNoSourceAccount }
        try? await Task.sleep(for: .milliseconds(200))
        do {
            let sourceTOC = try await fetchMessages(
                accountId: sourceAccountId,
                mailboxHash: message.mailboxHash
            )
            return MessagePostconditionEvaluator.evaluate(message: message, sourceTOC: sourceTOC) == .removed
                ? .removed
                : .stillPresent
        } catch {
            return .checkFailed
        }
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
