import Foundation

extension MailStore {
    // MARK: - Refresh lane: core's gate (#17); the store keeps the tickets.

    /// The gate's clock: monotonic seconds.
    func refreshNow() -> Double {
        ProcessInfo.processInfo.systemUptime + refreshClockOffset
    }

    func requestRefreshDecision(force: Bool) -> RefreshRequestDecision {
        switch refreshGate.request(force ? .Forced : .Routine, refreshNow()) {
        case .Start(let ticket):
            refreshLastStartedAt = Date()
            return .startNow(ticket: ticket)
        case .Queued:
            return .queued
        case .Throttled(let sinceLastMs):
            return .throttled(elapsed: TimeInterval(sinceLastMs) / 1000)
        case .Restart(_, let ticket):
            // Results of the abandoned refresh are stale from here.
            operationGeneration &+= 1
            refreshLastStartedAt = Date()
            return .restarted(ticket: ticket)
        }
    }

    /// End refresh `ticket`. True if one was asked for while it ran.
    func completeRefreshCycle(ticket: UInt64?) -> Bool {
        guard let ticket else { return false }
        switch refreshGate.finish(ticket) {
        case .Done:
            refreshCompletionCount &+= 1
            return false
        case .RunQueued:
            refreshCompletionCount &+= 1
            return true
        case .Stale:
            return false
        }
    }

    /// Whether refresh `ticket` is still running and past its time.
    func refreshIsStuck(ticket: UInt64) -> Bool {
        refreshGate.running() == ticket && refreshGate.is_stuck(refreshNow())
    }

    func refreshLaneSnapshot() -> MailStoreRefreshLaneSnapshot {
        MailStoreRefreshLaneSnapshot(
            runningTicket: refreshGate.running(),
            refreshPending: refreshGate.is_queued(),
            lastStartedAt: refreshLastStartedAt,
            completionCount: refreshCompletionCount
        )
    }

    func resetRefreshLane() {
        refreshGate.reset()
        refreshLastStartedAt = .distantPast
        refreshCompletionCount = 0
    }

    #if DEBUG
    /// Put the lane in a state for a test, through the gate.
    func debugSetRefreshLane(_ lane: DebugRefreshLane) {
        resetRefreshLane()
        guard case .startNow(let ticket) = requestRefreshDecision(force: true) else { return }
        if case .justRan = lane {
            _ = refreshGate.finish(ticket)
        }
    }

    func debugAdvanceRefreshClock(by seconds: TimeInterval) {
        refreshClockOffset += seconds
    }

    func debugIncrementRefreshCompletionCount() {
        refreshCompletionCount &+= 1
    }
    #endif
}

#if DEBUG
enum DebugRefreshLane {
    /// One is running.
    case running
    /// One just started and finished: a routine request is throttled.
    case justRan
}
#endif
