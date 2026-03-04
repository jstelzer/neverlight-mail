import XCTest
@testable import NeverlightMail

final class RobustnessHelpersTests: XCTestCase {
    func testRefreshPolicyQueuesWhenAlreadyRefreshing() {
        let decision = RefreshPolicy.decideRequest(
            isRefreshing: true,
            force: false,
            lastStartedAt: .distantPast,
            minInterval: 1.5,
            now: Date()
        )
        XCTAssertEqual(decision, .queued)
    }

    func testRefreshPolicyThrottlesWithinInterval() {
        let now = Date()
        let decision = RefreshPolicy.decideRequest(
            isRefreshing: false,
            force: false,
            lastStartedAt: now.addingTimeInterval(-0.3),
            minInterval: 1.5,
            now: now
        )
        guard case .throttled(let elapsed) = decision else {
            XCTFail("Expected throttled decision")
            return
        }
        XCTAssertLessThan(elapsed, 1.5)
    }

    func testRefreshPolicyForceBypassesThrottle() {
        let now = Date()
        let decision = RefreshPolicy.decideRequest(
            isRefreshing: false,
            force: true,
            lastStartedAt: now,
            minInterval: 60,
            now: now
        )
        XCTAssertEqual(decision, .startNow)
    }

    func testMessageActionGateDedupesUntilEnded() {
        var gate = MessageActionGate()
        XCTAssertTrue(gate.begin("delete:abc"))
        XCTAssertFalse(gate.begin("delete:abc"))
        gate.end("delete:abc")
        XCTAssertTrue(gate.begin("delete:abc"))
    }

    func testFolderSelectionResolverReturnsCanonicalAndHandlesMissing() {
        let selected = FolderInfo(
            name: "INBOX",
            path: "INBOX",
            unreadCount: 1,
            totalCount: 10,
            mailboxHash: 42,
            accountId: "a1"
        )
        let canonical = FolderInfo(
            name: "Inbox",
            path: "INBOX",
            unreadCount: 0,
            totalCount: 9,
            mailboxHash: 42,
            accountId: "a1"
        )
        let foldersByAccount = ["a1": [canonical]]
        let resolved = FolderSelectionResolver.resolve(selected, foldersByAccount: foldersByAccount)
        XCTAssertEqual(resolved?.id, canonical.id)
        XCTAssertEqual(resolved?.unreadCount, 0)

        let missing = FolderSelectionResolver.resolve(selected, foldersByAccount: [:])
        XCTAssertNil(missing)
    }
}
