import Foundation

enum RefreshRequestDecision: Equatable, Sendable {
    case startNow
    case queued
    case throttled(elapsed: TimeInterval)
}

enum RefreshAwaitPlanner {
    static func requiredCompletions(for decision: RefreshRequestDecision) -> UInt64 {
        switch decision {
        case .startNow:
            return 1
        case .queued:
            return 2
        case .throttled:
            return 0
        }
    }
}

enum RefreshPolicy {
    static func decideRequest(
        isRefreshing: Bool,
        force: Bool,
        lastStartedAt: Date,
        minInterval: TimeInterval,
        now: Date
    ) -> RefreshRequestDecision {
        if isRefreshing {
            return .queued
        }
        if !force {
            let elapsed = now.timeIntervalSince(lastStartedAt)
            if elapsed < minInterval {
                return .throttled(elapsed: elapsed)
            }
        }
        return .startNow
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
           let canonical = folders.first(where: { $0.mailboxHash == folder.mailboxHash }) {
            return canonical
        }
        for folders in foldersByAccount.values {
            if let canonical = folders.first(where: { $0.mailboxHash == folder.mailboxHash }) {
                return canonical
            }
        }
        return nil
    }
}

enum TocReconciler {
    static func signature(_ toc: [MessageInfo]) -> Set<String> {
        Set(toc.map { "\($0.mailboxHash)-\($0.envelopeHash)" })
    }

    static func didDrift(cached: [MessageInfo], live: [MessageInfo]) -> Bool {
        signature(cached) != signature(live)
    }

    static func resolvedSelection(currentSelectedId: String?, toc: [MessageInfo]) -> String? {
        guard let currentSelectedId else { return nil }
        return toc.contains(where: { $0.id == currentSelectedId }) ? currentSelectedId : nil
    }
}

enum MessagePostcondition: Equatable, Sendable {
    case removed
    case stillPresent
}

enum MessagePostconditionEvaluator {
    static func evaluate(message: MessageInfo, sourceTOC: [MessageInfo]) -> MessagePostcondition {
        let present = sourceTOC.contains {
            $0.id == message.id ||
            ($0.envelopeHash == message.envelopeHash && $0.mailboxHash == message.mailboxHash)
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
                $0.accountId == inbox.accountId && $0.mailboxHash == inbox.mailboxHash
            }
            if !isDuplicate {
                result.append(inbox)
            }
        }
        return result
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
