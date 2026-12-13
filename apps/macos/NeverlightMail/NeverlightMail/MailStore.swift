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
    var hasMoreByMailbox: [String: Bool] = [:]
    var unreadBaseline: [String: UInt32] = [:]
    var reconnectAttempts: [String: UInt32] = [:]
    var lastError: [String: String] = [:]
    var folderSelectionGeneration: UInt64 = 0
    var messageSelectionGeneration: UInt64 = 0
    var searchGeneration: UInt64 = 0
    var operationGeneration: UInt64 = 0
    /// Core's refresh gate (#17): start, queue, throttle, stuck.
    let refreshGate = ffi_refresh_gate()
    /// When the running refresh started, for its duration.
    var refreshLastStartedAt: Date = .distantPast
    var refreshCompletionCount: UInt64 = 0
    /// Added to the gate's clock; tests move it to reach "stuck".
    var refreshClockOffset: TimeInterval = 0
    var mutationLane = LaneState()
    var flagLane = LaneState()
    var folderIntentTask: Task<Void, Never>?
    var messageIntentTask: Task<Void, Never>?
    var searchIntentTask: Task<Void, Never>?
    var refreshIntentTask: Task<Void, Never>?
    var lifecycleIntentTasks: [MailStoreLifecycleIntent: Task<Void, Never>] = [:]
    var backfillTasks: [String: Task<Void, Never>] = [:]
    var backfillPaused: Bool = false
    /// Each account's auto-reply as last read or saved: what a save starts from (#178).
    var vacations: [String: FfiVacation] = [:]

    // MARK: - Clear

    func clearAll() {
        cancelLifecycleIntentTasks()
        cancelMailboxIntentTasks()
        cancelBackfillTasks()
        sessions.removeAll()
        accounts = []
        foldersByAccount = [:]
        messagesByMailbox = [:]
        hasMoreByMailbox = [:]
        unreadBaseline = [:]
        reconnectAttempts = [:]
        lastError = [:]
        folderSelectionGeneration = 0
        messageSelectionGeneration = 0
        searchGeneration = 0
        operationGeneration &+= 1
        refreshGate.reset()
        refreshLastStartedAt = .distantPast
        refreshCompletionCount = 0
        mutationLane = LaneState()
        flagLane = LaneState()
        backfillPaused = false
        vacations = [:]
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

    func sessionFor(accountHint: String?) -> FfiJmapSession? {
        if let accountHint, let session = sessions[accountHint] {
            return session
        }
        return sessions.values.first
    }

    func folder(for mailboxId: String) -> FolderInfo? {
        guard let accountId = accountId(for: mailboxId) else { return nil }
        return foldersByAccount[accountId]?.first { $0.mailboxId == mailboxId }
    }

    /// Why the folders' rights refuse moving `message` to `destination`
    /// (Trash for a delete), or nil (#103). An unknown folder is the
    /// server's to refuse.
    func moveRefusal(_ message: MessageInfo, to destination: FolderInfo) -> String? {
        guard let source = folder(for: message.mailboxId) else { return nil }
        return ffi_move_refusal(source.rights, source.name, destination.rights, destination.name)?.toString()
    }

    func deleteRefusal(_ message: MessageInfo) -> String? {
        guard let trash = trashFolder(for: message.mailboxId) else { return nil }
        return moveRefusal(message, to: trash)
    }

    /// `flag` is "seen" or "flagged".
    func flagRefusal(_ message: MessageInfo, flag: String) -> String? {
        guard let source = folder(for: message.mailboxId) else { return nil }
        return ffi_flag_refusal(source.rights, source.name, flag)?.toString()
    }

    func trashFolder(for mailboxId: String) -> FolderInfo? {
        guard let accountId = accountId(for: mailboxId),
            let folders = foldersByAccount[accountId]
        else {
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
