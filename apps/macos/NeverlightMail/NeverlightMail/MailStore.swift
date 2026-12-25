import Foundation

actor MailStore {
    struct LaneState {
        var nextTicket: UInt64 = 0
        var servingTicket: UInt64 = 0
    }

    var sessions: [String: FfiJmapSession] = [:]
    var accounts: [AccountInfo] = []
    var foldersByAccount: [String: [FolderInfo]] = [:]
    /// Accounts removed in this run: work begun before keeps nothing of
    /// them. Their ids are never used again.
    var removedAccounts: Set<String> = []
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
    /// The sorting rules as last loaded or saved, and the account holding
    /// them (#339): what a save starts from.
    var loadedRules: FfiRules?
    var rulesHome: String?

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
        loadedRules = nil
        rulesHome = nil
    }

    /// Drop a removed account's session and everything read through it.
    func forget(_ accountId: String) {
        removedAccounts.insert(accountId)
        sessions[accountId] = nil
        accounts.removeAll { $0.id == accountId }
        foldersByAccount[accountId] = nil
        let itsMailboxes = mailboxKey(accountId: accountId, mailboxId: "")
        messagesByMailbox = messagesByMailbox.filter { !$0.key.hasPrefix(itsMailboxes) }
        hasMoreByMailbox = hasMoreByMailbox.filter { !$0.key.hasPrefix(itsMailboxes) }
        unreadBaseline = unreadBaseline.filter { !$0.key.hasSuffix("-\(accountId)") }
        reconnectAttempts[accountId] = nil
        lastError[accountId] = nil
        backfillTasks.removeValue(forKey: accountId)?.cancel()
        vacations[accountId] = nil
        if rulesHome == accountId {
            rulesHome = nil
            loadedRules = nil
        }
    }

    /// Keep a session just connected, unless its account was removed meanwhile.
    func keep(_ session: FfiJmapSession, for accountId: String) -> Bool {
        guard !removedAccounts.contains(accountId) else { return false }
        sessions[accountId] = session
        return true
    }

    func keep(_ folders: [FolderInfo], for accountId: String) {
        guard !removedAccounts.contains(accountId) else { return }
        foldersByAccount[accountId] = folders
    }

    func keep(_ rows: [MessageInfo], hasMore: Bool, accountId: String, mailboxId: String) {
        guard !removedAccounts.contains(accountId) else { return }
        let key = mailboxKey(accountId: accountId, mailboxId: mailboxId)
        messagesByMailbox[key] = rows
        hasMoreByMailbox[key] = hasMore
    }

    // MARK: - Private Helpers

    /// The message's account, or nil when its folder isn't listed there.
    /// Never looked up by mailbox ID alone: IDs are unique only within an
    /// account (#332).
    func accountId(for message: MessageInfo) -> String? {
        folder(of: message)?.accountId
    }

    func mailboxKey(accountId: String, mailboxId: String) -> String {
        "\(accountId)-\(mailboxId)"
    }

    func folder(of message: MessageInfo) -> FolderInfo? {
        foldersByAccount[message.accountId]?.first { $0.mailboxId == message.mailboxId }
    }

    /// Why `message` can't move to a folder of another account (#332), or
    /// nil when the account is its own.
    static func accountRefusal(_ message: MessageInfo, to destination: FolderInfo) -> String? {
        message.accountId == destination.accountId ? nil : "Cannot move messages between accounts"
    }

    /// Why `message` can't move to `destination` (Trash for a delete), or
    /// nil: another account's folder (#332), or the folders' rights (#103).
    /// An unknown folder is the server's to refuse.
    func moveRefusal(_ message: MessageInfo, to destination: FolderInfo) -> String? {
        if let refusal = Self.accountRefusal(message, to: destination) { return refusal }
        guard let source = folder(of: message) else { return nil }
        return ffi_move_refusal(source.rights, source.name, destination.rights, destination.name)?.toString()
    }

    func deleteRefusal(_ message: MessageInfo) -> String? {
        guard let trash = trashFolder(for: message) else { return nil }
        return moveRefusal(message, to: trash)
    }

    /// `flag` is "seen" or "flagged".
    func flagRefusal(_ message: MessageInfo, flag: String) -> String? {
        guard let source = folder(of: message) else { return nil }
        return ffi_flag_refusal(source.rights, source.name, flag)?.toString()
    }

    func trashFolder(for message: MessageInfo) -> FolderInfo? {
        guard let folders = foldersByAccount[message.accountId] else { return nil }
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
