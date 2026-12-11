import Foundation

extension MailStore {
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
}
