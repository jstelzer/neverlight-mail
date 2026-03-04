import XCTest
@testable import NeverlightMail

@MainActor
final class MailStateBehaviorTests: XCTestCase {
    func testRequestRefreshAndWaitReturnsWhenThrottled() async {
        let state = MailState()
        state._debugSetRefreshState(
            isRefreshing: false,
            refreshPending: false,
            lastStartedAt: Date()
        )

        let start = Date()
        await state.requestRefreshAndWait(force: false)
        let elapsed = Date().timeIntervalSince(start)

        XCTAssertLessThan(elapsed, 0.2)
    }

    func testRequestRefreshAndWaitQueuedNeedsTwoCompletions() async {
        let state = MailState()
        state._debugSetRefreshState(
            isRefreshing: true,
            refreshPending: false,
            lastStartedAt: .distantPast
        )
        let completion = CompletionFlag()

        Task {
            await state.requestRefreshAndWait(force: false)
            await completion.markDone()
        }

        try? await Task.sleep(for: .milliseconds(80))
        let doneAfterStart = await completion.isDone()
        XCTAssertFalse(doneAfterStart)

        state._debugIncrementRefreshCompletion()
        try? await Task.sleep(for: .milliseconds(80))
        let doneAfterOneCompletion = await completion.isDone()
        XCTAssertFalse(doneAfterOneCompletion)

        state._debugIncrementRefreshCompletion()
        try? await Task.sleep(for: .milliseconds(80))
        let doneAfterTwoCompletions = await completion.isDone()
        XCTAssertTrue(doneAfterTwoCompletions)
    }

    func testRefreshWatchdogStuckAndClear() async {
        let state = MailState()
        state._debugSetRefreshWatchdogThreshold(seconds: 0.05)
        state._debugTriggerRefreshWatchdog(opId: "refresh-watchdog-test")

        try? await Task.sleep(for: .milliseconds(120))
        XCTAssertTrue(state.diagnosticsRefreshStuck)
        XCTAssertEqual(state.diagnosticsRefreshStuckCount, 1)

        state._debugClearRefreshWatchdog()
        XCTAssertFalse(state.diagnosticsRefreshStuck)
        XCTAssertFalse(state.diagnosticsIsRefreshing)
    }
}

private actor CompletionFlag {
    private var done = false

    func markDone() {
        done = true
    }

    func isDone() -> Bool {
        done
    }
}
