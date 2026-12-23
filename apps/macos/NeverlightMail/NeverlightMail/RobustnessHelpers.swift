import Foundation

/// The refresh gate's answer (core policy, #17), with the ticket that ends
/// the refresh it starts.
enum RefreshRequestDecision: Equatable, Sendable {
    case startNow(ticket: UInt64)
    case queued
    case throttled(elapsed: TimeInterval)
    /// The running refresh was stuck: abandoned, and this one started.
    case restarted(ticket: UInt64)
}

enum RefreshAwaitPlanner {
    static func requiredCompletions(for decision: RefreshRequestDecision) -> UInt64 {
        switch decision {
        case .startNow, .restarted:
            return 1
        case .queued:
            return 2
        case .throttled:
            return 0
        }
    }
}

struct MessageActionGate: Sendable {
    private var inFlight: Set<String> = []

    mutating func begin(_ id: String) -> Bool {
        if inFlight.contains(id) {
            return false
        }
        inFlight.insert(id)
        return true
    }

    mutating func end(_ id: String) {
        inFlight.remove(id)
    }

    mutating func reset() {
        inFlight.removeAll()
    }
}

enum MailboxIntentAction: Sendable {
    case delete
    case move
    case toggleRead
    case toggleStar
}

enum MailboxIntentLane: Equatable, Sendable {
    case mutation
    case flag
}

enum MailboxIntentLanePlanner {
    static func lane(for action: MailboxIntentAction) -> MailboxIntentLane {
        switch action {
        case .delete, .move:
            return .mutation
        case .toggleRead, .toggleStar:
            return .flag
        }
    }
}

enum FolderSelectionResolver {
    static func resolve(_ folder: FolderInfo, foldersByAccount: [String: [FolderInfo]]) -> FolderInfo? {
        if let folders = foldersByAccount[folder.accountId],
            let canonical = folders.first(where: { $0.mailboxId == folder.mailboxId })
        {
            return canonical
        }
        for folders in foldersByAccount.values {
            if let canonical = folders.first(where: { $0.mailboxId == folder.mailboxId }) {
                return canonical
            }
        }
        return nil
    }
}

enum TocReconciler {
    static func signature(_ toc: [MessageInfo]) -> Set<String> {
        Set(toc.map { "\($0.mailboxId)-\($0.emailId)" })
    }

    static func didDrift(cached: [MessageInfo], live: [MessageInfo]) -> Bool {
        signature(cached) != signature(live)
    }

    static func resolvedSelection(currentSelectedId: String?, toc: [MessageInfo]) -> String? {
        guard let currentSelectedId else { return nil }
        return toc.contains(where: { $0.id == currentSelectedId }) ? currentSelectedId : nil
    }
}

/// What a change of the selected row means for the open conversation (#379).
enum ConversationUpdate: Equatable {
    /// Another conversation.
    case open
    /// The same one, with other emails: a reply arrived.
    case reload
    /// Only the row's flags changed, but some of its emails never loaded.
    case finishLoading
    /// Only the row's flags changed.
    case keep

    static func of(old: MessageInfo?, new: MessageInfo, shown: [ConversationEntry]) -> ConversationUpdate {
        guard let old, old.id == new.id else { return .open }
        guard old.emailId == new.emailId, old.messageCount == new.messageCount else { return .reload }
        let complete = !shown.isEmpty && shown.allSatisfy { $0.body != nil }
        return complete ? .keep : .finishLoading
    }
}

enum MessagePostcondition: Equatable, Sendable {
    case removed
    case stillPresent
}

enum MessagePostconditionEvaluator {
    static func evaluate(message: MessageInfo, sourceTOC: [MessageInfo]) -> MessagePostcondition {
        let present = sourceTOC.contains {
            $0.id == message.id || ($0.emailId == message.emailId && $0.mailboxId == message.mailboxId)
        }
        return present ? .stillPresent : .removed
    }
}

enum FocusedReconcilePlanner {
    static func plan(selected: FolderInfo?, inbox: FolderInfo?) -> [FolderInfo] {
        var result: [FolderInfo] = []
        if let selected {
            result.append(selected)
        }
        if let inbox {
            let isDuplicate = result.contains {
                $0.accountId == inbox.accountId && $0.mailboxId == inbox.mailboxId
            }
            if !isDuplicate {
                result.append(inbox)
            }
        }
        return result
    }

    /// After a push: the inbox only, and not when it's the selected folder,
    /// which the push's refresh reloads.
    static func afterPush(selected: FolderInfo?, inbox: FolderInfo?) -> [FolderInfo] {
        guard let inbox else { return [] }
        if let selected, selected.accountId == inbox.accountId, selected.mailboxId == inbox.mailboxId {
            return []
        }
        return [inbox]
    }
}

struct ActionErrorState: Equatable, Sendable {
    let title: String
    let message: String
    let isVisible: Bool
    let isRetryable: Bool
}

enum ActionErrorStateMachine {
    static func initial(defaultTitle: String) -> ActionErrorState {
        ActionErrorState(
            title: defaultTitle,
            message: "",
            isVisible: false,
            isRetryable: false
        )
    }

    static func present(
        current: ActionErrorState,
        title: String,
        message: String,
        retryable: Bool
    ) -> ActionErrorState {
        ActionErrorState(
            title: title.isEmpty ? current.title : title,
            message: message,
            isVisible: true,
            isRetryable: retryable
        )
    }

    static func beginRetry(current: ActionErrorState) -> ActionErrorState {
        ActionErrorState(
            title: current.title,
            message: "",
            isVisible: false,
            isRetryable: false
        )
    }

    static func clear(current: ActionErrorState) -> ActionErrorState {
        ActionErrorState(
            title: current.title,
            message: "",
            isVisible: false,
            isRetryable: false
        )
    }
}
