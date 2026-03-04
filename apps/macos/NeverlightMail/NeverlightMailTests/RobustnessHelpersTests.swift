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

    func testTocReconcilerDetectsDriftAndStableSets() {
        let a = sampleMessage(id: "a", envelopeHash: 1, mailboxHash: 100)
        let b = sampleMessage(id: "b", envelopeHash: 2, mailboxHash: 100)
        let c = sampleMessage(id: "c", envelopeHash: 3, mailboxHash: 100)

        XCTAssertFalse(TocReconciler.didDrift(cached: [a, b], live: [b, a]))
        XCTAssertTrue(TocReconciler.didDrift(cached: [a, b], live: [a, c]))
    }

    func testTocReconcilerSelectionEvictsWhenMissing() {
        let a = sampleMessage(id: "a", envelopeHash: 1, mailboxHash: 100)
        let b = sampleMessage(id: "b", envelopeHash: 2, mailboxHash: 100)

        XCTAssertEqual(TocReconciler.resolvedSelection(currentSelectedId: "a", toc: [a, b]), "a")
        XCTAssertNil(TocReconciler.resolvedSelection(currentSelectedId: "z", toc: [a, b]))
        XCTAssertNil(TocReconciler.resolvedSelection(currentSelectedId: nil, toc: [a, b]))
    }

    func testMessagePostconditionEvaluatorDetectsStillPresentByIdAndHashes() {
        let target = sampleMessage(id: "target", envelopeHash: 11, mailboxHash: 222)
        let sameHashesDifferentId = sampleMessage(id: "other", envelopeHash: 11, mailboxHash: 222)
        let unrelated = sampleMessage(id: "u", envelopeHash: 99, mailboxHash: 333)

        XCTAssertEqual(
            MessagePostconditionEvaluator.evaluate(message: target, sourceTOC: [target, unrelated]),
            .stillPresent
        )
        XCTAssertEqual(
            MessagePostconditionEvaluator.evaluate(message: target, sourceTOC: [sameHashesDifferentId, unrelated]),
            .stillPresent
        )
        XCTAssertEqual(
            MessagePostconditionEvaluator.evaluate(message: target, sourceTOC: [unrelated]),
            .removed
        )
    }

    private func sampleMessage(id: String, envelopeHash: UInt64, mailboxHash: UInt64) -> MessageInfo {
        MessageInfo(
            id: id,
            uid: envelopeHash,
            subject: "s-\(id)",
            from: "from@example.com",
            to: "to@example.com",
            date: "2026-03-03",
            isRead: false,
            isStarred: false,
            hasAttachments: false,
            threadDepth: 0,
            timestamp: 0,
            envelopeHash: envelopeHash,
            mailboxHash: mailboxHash
        )
    }
}
