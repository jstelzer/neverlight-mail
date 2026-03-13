import Foundation

actor MailStore {
    struct LaneState {
        var nextTicket: UInt64 = 0
        var servingTicket: UInt64 = 0
    }

    var sessions: [String: FfiJmapSession] = [:]
    var accounts: [AccountInfo] = []
    var foldersByAccount: [String: [FolderInfo]] = [:]
    var messagesByMailbox: [String: [MessageInfo]] = [:]
    var unreadBaseline: [String: UInt32] = [:]
    var reconnectAttempts: [String: UInt32] = [:]
    var lastError: [String: String] = [:]
    var folderSelectionGeneration: UInt64 = 0
    var messageSelectionGeneration: UInt64 = 0
    var searchGeneration: UInt64 = 0
    var operationGeneration: UInt64 = 0
    var refreshIsRefreshing = false
    var refreshPending = false
    var refreshLastStartedAt: Date = .distantPast
    var refreshCompletionCount: UInt64 = 0
    let refreshMinInterval: TimeInterval = 1.5
    var mutationLane = LaneState()
    var flagLane = LaneState()
    private var folderIntentTask: Task<Void, Never>?
    private var messageIntentTask: Task<Void, Never>?
    private var searchIntentTask: Task<Void, Never>?
    private var refreshIntentTask: Task<Void, Never>?
    private var lifecycleIntentTasks: [MailStoreLifecycleIntent: Task<Void, Never>] = [:]
    var backfillTasks: [String: Task<Void, Never>] = [:]
    var backfillPaused: Bool = false
    var backfillProgress: [String: (position: UInt32, total: UInt32)] = [:]

    // MARK: - Clear

    func clearAll() {
        cancelLifecycleIntentTasks()
        cancelMailboxIntentTasks()
        cancelBackfillTasks()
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
        backfillProgress = [:]
        backfillPaused = false
    }

    // MARK: - Lane Scheduling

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

    // MARK: - Lane Serialization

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

    // MARK: - Generation / Ticket Management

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

    // MARK: - Refresh Policy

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

    // MARK: - Backfill

    struct BackfillEvent: Sendable {
        enum Kind: Sendable {
            case started(mailboxCount: Int)
            case batch(mailboxId: String, fetched: UInt32, position: UInt32, total: UInt32, completed: Bool)
            case roundComplete(remaining: Int, totalFetched: UInt32)
            case error(mailboxId: String, message: String)
            case finished
            case paused
            case resumed
        }
        let accountId: String
        let kind: Kind
    }

    func startBackfill(accountId: String, onEvent: @escaping @MainActor @Sendable (BackfillEvent) async -> Void) {
        backfillTasks[accountId]?.cancel()
        backfillTasks[accountId] = Task {
            guard let session = sessions[accountId] else { return }
            let allMailboxIds = (foldersByAccount[accountId] ?? []).map(\.mailboxId)
            guard !allMailboxIds.isEmpty else { return }

            await onEvent(BackfillEvent(accountId: accountId, kind: .started(mailboxCount: allMailboxIds.count)))

            // Track which folders are done so we don't re-query them
            var completedMailboxes: Set<String> = []

            while !Task.isCancelled {
                if backfillPaused {
                    await onEvent(BackfillEvent(accountId: accountId, kind: .paused))
                    while backfillPaused, !Task.isCancelled {
                        try? await Task.sleep(for: .milliseconds(500))
                    }
                    guard !Task.isCancelled else { break }
                    await onEvent(BackfillEvent(accountId: accountId, kind: .resumed))
                }

                // Work list: all folders that aren't done yet
                let workList = allMailboxIds.filter { !completedMailboxes.contains($0) }
                if workList.isEmpty { break }

                var roundFetched: UInt32 = 0
                var anyIncomplete = false

                for mailboxId in workList {
                    guard !Task.isCancelled, !backfillPaused else { break }
                    do {
                        let result = try await session.backfill_batch(mailboxId)
                        let mid = result.mailbox_id.toString()
                        let position = result.position
                        let total = result.total
                        let fetched = result.fetched
                        roundFetched += fetched

                        await onEvent(BackfillEvent(accountId: accountId, kind: .batch(
                            mailboxId: mid, fetched: fetched, position: position, total: total, completed: result.completed
                        )))

                        if result.completed {
                            completedMailboxes.insert(mid)
                            backfillProgress.removeValue(forKey: mid)
                        } else {
                            backfillProgress[mid] = (position: position, total: total)
                            anyIncomplete = true
                        }
                    } catch {
                        let msg = storeErrorMessage(error)
                        await onEvent(BackfillEvent(accountId: accountId, kind: .error(mailboxId: mailboxId, message: msg)))
                        // Mark as completed to avoid retrying broken folders forever
                        completedMailboxes.insert(mailboxId)
                    }
                }

                let remaining = allMailboxIds.count - completedMailboxes.count
                await onEvent(BackfillEvent(accountId: accountId, kind: .roundComplete(remaining: remaining, totalFetched: roundFetched)))

                if !anyIncomplete { break }
                try? await Task.sleep(for: .seconds(2))
            }

            backfillProgress = [:]
            await onEvent(BackfillEvent(accountId: accountId, kind: .finished))
            backfillTasks.removeValue(forKey: accountId)
        }
    }

    func pauseBackfill() {
        backfillPaused = true
    }

    func resumeBackfill() {
        backfillPaused = false
    }

    func cancelBackfillTasks() {
        for task in backfillTasks.values {
            task.cancel()
        }
        backfillTasks.removeAll()
        backfillProgress = [:]
        backfillPaused = false
    }

    func isBackfillRunning() -> Bool {
        !backfillTasks.isEmpty
    }

    func backfillTaskCount() -> Int {
        backfillTasks.count
    }

    // MARK: - Private Helpers

    func accountId(for mailboxId: String) -> String? {
        for (accountId, folders) in foldersByAccount {
            if folders.contains(where: { $0.mailboxId == mailboxId }) {
                return accountId
            }
        }
        return nil
    }

    func mailboxKey(accountId: String, mailboxId: String) -> String {
        "\(accountId)-\(mailboxId)"
    }

    func unreadCount(from messages: [MessageInfo]) -> UInt32 {
        let count = messages.reduce(into: 0) { partial, message in
            if !message.isRead {
                partial += 1
            }
        }
        return UInt32(clamping: count)
    }

    func reconcileFolderUnreadCount(accountId: String, mailboxId: String, unreadCount: UInt32) {
        guard var folders = foldersByAccount[accountId] else { return }
        guard let idx = folders.firstIndex(where: { $0.mailboxId == mailboxId }) else { return }
        folders[idx].unreadCount = unreadCount
        foldersByAccount[accountId] = folders
    }

    func sessionFor(accountHint: String?) -> FfiJmapSession? {
        if let accountHint, let session = sessions[accountHint] {
            return session
        }
        return sessions.values.first
    }

    func trashFolder(for mailboxId: String) -> FolderInfo? {
        guard let accountId = accountId(for: mailboxId),
              let folders = foldersByAccount[accountId] else {
            return nil
        }
        return folders.first { $0.role == "trash" }
            ?? folders.first { folder in
                let upper = folder.name.uppercased()
                return upper == "TRASH" || upper == "DELETED ITEMS"
            }
    }

    func verifyMessageRemovedPostcondition(
        message: MessageInfo,
        sourceAccountId: String?
    ) async -> MailStoreMutationPostcondition {
        guard let sourceAccountId else { return .skippedNoSourceAccount }
        try? await Task.sleep(for: .milliseconds(200))
        do {
            let sourceTOC = try await fetchMessages(
                accountId: sourceAccountId,
                mailboxId: message.mailboxId
            )
            return MessagePostconditionEvaluator.evaluate(message: message, sourceTOC: sourceTOC) == .removed
                ? .removed
                : .stillPresent
        } catch {
            return .checkFailed
        }
    }
}
