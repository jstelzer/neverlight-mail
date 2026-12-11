import XCTest

@testable import NeverlightMail

/// The outbox list's words for each state (#11).
final class OutboxTests: XCTestCase {
    func testEachStateSaysWhereTheMessageStands() {
        XCTAssertEqual(
            OutboxListView.status(.queued(attempts: 0, nextAttemptAt: nil, lastError: nil)), "Waiting to send")
        let retrying = OutboxListView.status(
            .queued(attempts: 2, nextAttemptAt: Date(timeIntervalSince1970: 1_700_000_000), lastError: "offline"))
        XCTAssertTrue(retrying.hasPrefix("Retrying at "), retrying)
        XCTAssertTrue(retrying.hasSuffix(": offline"), retrying)
        XCTAssertEqual(OutboxListView.status(.sending), "Sending…")
        XCTAssertEqual(OutboxListView.status(.failed(attempts: 1, error: "refused")), "Not sent: refused")
    }
}
