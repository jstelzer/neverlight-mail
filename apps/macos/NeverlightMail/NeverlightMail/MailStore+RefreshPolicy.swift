import Foundation

extension MailStore {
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
}
