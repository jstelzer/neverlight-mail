import XCTest

@testable import NeverlightMail

/// Core's policy (#17) across the bridge: the failure table, each FfiError's
/// recovery, and the refresh gate. The decisions are tested in core; these
/// check that every case crosses both ways.
final class FfiPolicyBoundaryTests: XCTestCase {
    /// Core's failure policy (#17) through the bridge: every Recovery × Doing
    /// crosses in and its Response crosses back.
    func testFailurePolicyCrossesBothWays() {
        let recoveries: [(FfiRecovery, String)] = [
            (.Reconnect, "Reconnect"), (.RetryLater, "RetryLater"),
            (.NeedsCredentials, "NeedsCredentials"), (.Resync, "Resync"), (.Permanent, "Permanent"),
        ]
        let doings: [(FfiDoing, String)] = [(.Connect, "Connect"), (.Sync, "Sync"), (.Action, "Action")]
        let expected: [String: [String]] = [
            "Reconnect": ["Reconnect", "Reconnect", "Reconnect"],
            "RetryLater": ["Reconnect", "RetryLater", "Report"],
            "NeedsCredentials": ["PromptCredentials", "PromptCredentials", "PromptCredentials"],
            "Resync": ["Reconnect", "Resync", "Resync"],
            "Permanent": ["Report", "Report", "Report"],
        ]
        for (recovery, recoveryName) in recoveries {
            for (index, (doing, doingName)) in doings.enumerated() {
                XCTAssertEqual(
                    responseName(ffi_respond(recovery, doing)), expected[recoveryName]?[index],
                    "\(recoveryName) while \(doingName)")
            }
        }
        XCTAssertEqual((1...5).map { ffi_reconnect_delay($0) }, [5, 15, 30, 60, 60])
        XCTAssertEqual(ffi_poll_interval_secs(), 60)
        XCTAssertEqual(ffi_push_reprobe_after_secs(), 15 * 60)
    }

    private func responseName(_ response: FfiResponse) -> String {
        switch response {
        case .Reconnect: return "Reconnect"
        case .PromptCredentials: return "PromptCredentials"
        case .Resync: return "Resync"
        case .RetryLater: return "RetryLater"
        case .Report: return "Report"
        }
    }

    /// Core's sync retries (#146) through the bridge: the wait backs off, only
    /// the latest ticket is due, and a sync that worked cancels it.
    func testSyncRetryCrossesBothWays() {
        let retries = ffi_sync_retry()
        let first = retries.failed()
        XCTAssertEqual(first.after_secs, 5)
        XCTAssertTrue(retries.due(first.ticket))
        let second = retries.failed()
        XCTAssertEqual(second.after_secs, 15)
        XCTAssertFalse(retries.due(first.ticket))
        XCTAssertTrue(retries.due(second.ticket))
        retries.succeeded()
        XCTAssertFalse(retries.due(second.ticket))
        XCTAssertEqual(retries.failed().after_secs, 5)
    }

    /// Core's refresh gate (#17) through the bridge: start, queue, finish with
    /// the ticket, throttle, stuck.
    func testRefreshGateCrossesBothWays() {
        let gate = ffi_refresh_gate()
        let stuckAfter = ffi_refresh_stuck_after_secs()
        XCTAssertEqual(stuckAfter, 90)
        guard case .Start(let ticket) = gate.request(.Routine, 100) else {
            return XCTFail("an idle gate starts")
        }
        XCTAssertEqual(gate.running(), ticket)
        guard case .Queued = gate.request(.Forced, 101) else { return XCTFail("a running gate queues") }
        XCTAssertTrue(gate.is_queued())
        XCTAssertFalse(gate.is_stuck(100 + stuckAfter - 1))
        XCTAssertTrue(gate.is_stuck(100 + stuckAfter))
        guard case .Stale = gate.finish(ticket + 1) else { return XCTFail("another ticket is stale") }
        guard case .RunQueued = gate.finish(ticket) else { return XCTFail("the queued one runs") }
        XCTAssertNil(gate.running())
        guard case .Start(let next) = gate.request(.Forced, 101) else { return XCTFail("forced starts") }
        guard case .Done = gate.finish(next) else { return XCTFail("done") }
        guard case .Throttled(let sinceLastMs) = gate.request(.Routine, 101.5) else {
            return XCTFail("a routine request right after is throttled")
        }
        XCTAssertEqual(sinceLastMs, 500)
        guard case .Start(let stuck) = gate.request(.Forced, 200) else { return XCTFail("forced starts") }
        guard case .Restart(let abandoned, _) = gate.request(.Routine, 200 + stuckAfter) else {
            return XCTFail("a stuck refresh restarts")
        }
        XCTAssertEqual(abandoned, stuck)
    }

    /// Every FfiError case says what kind of failure it is.
    func testEveryErrorCaseHasARecovery() {
        let message = "m".intoRustString()
        func kind(_ error: FfiError) -> FfiRecovery { error.recovery }
        guard case .NeedsCredentials = kind(.NeedsSetup) else { return XCTFail("NeedsSetup") }
        guard case .NeedsCredentials = kind(.NeedsCredentials(message: "m".intoRustString())) else {
            return XCTFail("NeedsCredentials")
        }
        guard case .Reconnect = kind(.Reconnect(message: message)) else { return XCTFail("Reconnect") }
        guard case .Permanent = kind(.Failed(message: "m".intoRustString())) else { return XCTFail("Failed") }
    }
}
