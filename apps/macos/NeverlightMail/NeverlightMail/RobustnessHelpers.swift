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
