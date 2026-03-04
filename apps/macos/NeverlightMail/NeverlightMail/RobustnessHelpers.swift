import Foundation

enum RefreshRequestDecision: Equatable, Sendable {
    case startNow
    case queued
    case throttled(elapsed: TimeInterval)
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
