import XCTest

@testable import NeverlightMail

/// The sidebar's health badge says what's wrong now: a reconnect that
/// worked doesn't keep it on Warn for the rest of the session.
final class DiagnosticsHealthTests: XCTestCase {
    func testAllWellIsGood() {
        XCTAssertEqual(DiagnosticsHealth(.init()), .good)
    }

    func testAReconnectWaitingOrRetryingWarns() {
        XCTAssertEqual(DiagnosticsHealth(.init(reconnecting: 1)), .warn)
    }

    func testEachCurrentProblemWarns() {
        XCTAssertEqual(DiagnosticsHealth(.init(refreshStuck: true)), .warn)
        XCTAssertEqual(DiagnosticsHealth(.init(refreshPending: true)), .warn)
        XCTAssertEqual(DiagnosticsHealth(.init(pushAvailable: false)), .warn)
        XCTAssertEqual(DiagnosticsHealth(.init(notificationsDenied: true)), .warn)
    }

    func testAFailureIsBadWhateverElse() {
        XCTAssertEqual(DiagnosticsHealth(.init(failed: true, reconnecting: 2)), .bad)
    }
}
