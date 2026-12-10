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

    func testRefreshAwaitPlannerCompletionCounts() {
        XCTAssertEqual(RefreshAwaitPlanner.requiredCompletions(for: .startNow), 1)
        XCTAssertEqual(RefreshAwaitPlanner.requiredCompletions(for: .queued), 2)
        XCTAssertEqual(
            RefreshAwaitPlanner.requiredCompletions(for: .throttled(elapsed: 0.2)),
            0
        )
    }

    func testMessageActionGateDedupesUntilEnded() {
        var gate = MessageActionGate()
        XCTAssertTrue(gate.begin("delete:abc"))
        XCTAssertFalse(gate.begin("delete:abc"))
        gate.end("delete:abc")
        XCTAssertTrue(gate.begin("delete:abc"))
    }

    func testMailboxIntentLanePlannerRoutesMutationAndFlags() {
        XCTAssertEqual(MailboxIntentLanePlanner.lane(for: .delete), .mutation)
        XCTAssertEqual(MailboxIntentLanePlanner.lane(for: .move), .mutation)
        XCTAssertEqual(MailboxIntentLanePlanner.lane(for: .toggleRead), .flag)
        XCTAssertEqual(MailboxIntentLanePlanner.lane(for: .toggleStar), .flag)
    }

    func testFolderSelectionResolverReturnsCanonicalAndHandlesMissing() {
        let selected = FolderInfo(
            name: "INBOX",
            path: "INBOX",
            unreadCount: 1,
            totalCount: 10,
            mailboxId: "42",
            accountId: "a1",
            role: nil,
            sortOrder: 0
        )
        let canonical = FolderInfo(
            name: "Inbox",
            path: "INBOX",
            unreadCount: 0,
            totalCount: 9,
            mailboxId: "42",
            accountId: "a1",
            role: nil,
            sortOrder: 0
        )
        let foldersByAccount = ["a1": [canonical]]
        let resolved = FolderSelectionResolver.resolve(selected, foldersByAccount: foldersByAccount)
        XCTAssertEqual(resolved?.id, canonical.id)
        XCTAssertEqual(resolved?.unreadCount, 0)

        let missing = FolderSelectionResolver.resolve(selected, foldersByAccount: [:])
        XCTAssertNil(missing)
    }

    func testFolderInfoEqualityUsesStableMailboxIdentity() {
        let original = FolderInfo(
            name: "INBOX",
            path: "INBOX",
            unreadCount: 1,
            totalCount: 10,
            mailboxId: "42",
            accountId: "a1",
            role: nil,
            sortOrder: 0
        )
        let updatedCounts = FolderInfo(
            name: "Inbox",
            path: "INBOX",
            unreadCount: 6,
            totalCount: 12,
            mailboxId: "42",
            accountId: "a1",
            role: nil,
            sortOrder: 0
        )
        XCTAssertEqual(original, updatedCounts)
        XCTAssertEqual(Set([original, updatedCounts]).count, 1)
    }

    func testTocReconcilerDetectsDriftAndStableSets() {
        let a = sampleMessage(id: "a", emailId: "1", mailboxId: "100")
        let b = sampleMessage(id: "b", emailId: "2", mailboxId: "100")
        let c = sampleMessage(id: "c", emailId: "3", mailboxId: "100")

        XCTAssertFalse(TocReconciler.didDrift(cached: [a, b], live: [b, a]))
        XCTAssertTrue(TocReconciler.didDrift(cached: [a, b], live: [a, c]))
    }

    func testTocReconcilerSelectionEvictsWhenMissing() {
        let a = sampleMessage(id: "a", emailId: "1", mailboxId: "100")
        let b = sampleMessage(id: "b", emailId: "2", mailboxId: "100")

        XCTAssertEqual(TocReconciler.resolvedSelection(currentSelectedId: "a", toc: [a, b]), "a")
        XCTAssertNil(TocReconciler.resolvedSelection(currentSelectedId: "z", toc: [a, b]))
        XCTAssertNil(TocReconciler.resolvedSelection(currentSelectedId: nil, toc: [a, b]))
    }

    func testMessagePostconditionEvaluatorDetectsStillPresentByIdOrEmailAndMailbox() {
        let target = sampleMessage(id: "target", emailId: "11", mailboxId: "222")
        let sameEmailDifferentId = sampleMessage(id: "other", emailId: "11", mailboxId: "222")
        let unrelated = sampleMessage(id: "u", emailId: "99", mailboxId: "333")

        XCTAssertEqual(
            MessagePostconditionEvaluator.evaluate(message: target, sourceTOC: [target, unrelated]),
            .stillPresent
        )
        XCTAssertEqual(
            MessagePostconditionEvaluator.evaluate(message: target, sourceTOC: [sameEmailDifferentId, unrelated]),
            .stillPresent
        )
        XCTAssertEqual(
            MessagePostconditionEvaluator.evaluate(message: target, sourceTOC: [unrelated]),
            .removed
        )
    }

    func testFocusedReconcilePlannerOrdersAndDedupes() {
        let selected = FolderInfo(
            name: "INBOX",
            path: "INBOX",
            unreadCount: 0,
            totalCount: 1,
            mailboxId: "10",
            accountId: "a1",
            role: nil,
            sortOrder: 0
        )
        let sameInbox = FolderInfo(
            name: "Inbox",
            path: "INBOX",
            unreadCount: 3,
            totalCount: 3,
            mailboxId: "10",
            accountId: "a1",
            role: nil,
            sortOrder: 0
        )
        let otherInbox = FolderInfo(
            name: "INBOX",
            path: "INBOX",
            unreadCount: 0,
            totalCount: 2,
            mailboxId: "20",
            accountId: "a2",
            role: nil,
            sortOrder: 0
        )

        XCTAssertEqual(FocusedReconcilePlanner.plan(selected: nil, inbox: nil).count, 0)
        XCTAssertEqual(FocusedReconcilePlanner.plan(selected: nil, inbox: otherInbox).map(\.id), [otherInbox.id])
        XCTAssertEqual(FocusedReconcilePlanner.plan(selected: selected, inbox: sameInbox).map(\.id), [selected.id])
        XCTAssertEqual(
            FocusedReconcilePlanner.plan(selected: selected, inbox: otherInbox).map(\.id),
            [selected.id, otherInbox.id]
        )
    }

    func testActionErrorStateMachinePresentRetryClearTransitions() {
        let initial = ActionErrorStateMachine.initial(defaultTitle: "Action Failed")
        XCTAssertFalse(initial.isVisible)
        XCTAssertFalse(initial.isRetryable)
        XCTAssertEqual(initial.title, "Action Failed")

        let presented = ActionErrorStateMachine.present(
            current: initial,
            title: "Delete failed",
            message: "boom",
            retryable: true
        )
        XCTAssertTrue(presented.isVisible)
        XCTAssertTrue(presented.isRetryable)
        XCTAssertEqual(presented.title, "Delete failed")
        XCTAssertEqual(presented.message, "boom")

        let retrying = ActionErrorStateMachine.beginRetry(current: presented)
        XCTAssertFalse(retrying.isVisible)
        XCTAssertFalse(retrying.isRetryable)
        XCTAssertEqual(retrying.title, "Delete failed")
        XCTAssertEqual(retrying.message, "")

        let presentedNoRetry = ActionErrorStateMachine.present(
            current: retrying,
            title: "",
            message: "non-retry",
            retryable: false
        )
        XCTAssertEqual(presentedNoRetry.title, "Delete failed")
        XCTAssertTrue(presentedNoRetry.isVisible)
        XCTAssertFalse(presentedNoRetry.isRetryable)

        let cleared = ActionErrorStateMachine.clear(current: presentedNoRetry)
        XCTAssertFalse(cleared.isVisible)
        XCTAssertFalse(cleared.isRetryable)
        XCTAssertEqual(cleared.message, "")
    }

    private func sampleMessage(id: String, emailId: String, mailboxId: String) -> MessageInfo {
        MessageInfo(
            id: id,
            emailId: emailId,
            subject: "s-\(id)",
            from: "from@example.com",
            to: "to@example.com",
            date: "2026-03-03",
            isRead: false,
            isStarred: false,
            hasAttachments: false,
            messageCount: 1,
            unreadCount: 1,
            participants: "from@example.com",
            timestamp: 0,
            mailboxId: mailboxId,
            accountId: "a1",
            threadId: nil,
            messageId: nil,
            inReplyTo: nil
        )
    }
}
