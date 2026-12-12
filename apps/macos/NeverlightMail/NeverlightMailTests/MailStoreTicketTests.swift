import XCTest

@testable import NeverlightMail

final class MailStoreTicketTests: XCTestCase {
    func testOperationTicketBecomesStaleAfterInvalidate() async {
        let store = MailStore()
        let ticket = await store.beginOperationTicket()
        let initiallyCurrent = await store.isCurrentOperationTicket(ticket)
        XCTAssertTrue(initiallyCurrent)

        await store.invalidateOperationGenerations()
        let staleAfterInvalidate = await store.isCurrentOperationTicket(ticket)
        XCTAssertFalse(staleAfterInvalidate)
    }

    func testFolderSelectionTicketSupersededByNextFolderSelection() async {
        let store = MailStore()
        let first = await store.beginFolderSelectionTicket()
        let firstCurrent = await store.isCurrentFolderSelectionTicket(first)
        XCTAssertTrue(firstCurrent)

        let second = await store.beginFolderSelectionTicket()
        let firstStale = await store.isCurrentFolderSelectionTicket(first)
        let secondCurrent = await store.isCurrentFolderSelectionTicket(second)
        XCTAssertFalse(firstStale)
        XCTAssertTrue(secondCurrent)
    }

    func testMessageSelectionTicketSupersededByNextMessageSelection() async {
        let store = MailStore()
        let first = await store.beginMessageSelectionTicket()
        let firstCurrent = await store.isCurrentMessageSelectionTicket(first)
        XCTAssertTrue(firstCurrent)

        let second = await store.beginMessageSelectionTicket()
        let firstStale = await store.isCurrentMessageSelectionTicket(first)
        let secondCurrent = await store.isCurrentMessageSelectionTicket(second)
        XCTAssertFalse(firstStale)
        XCTAssertTrue(secondCurrent)
    }

    func testSearchTicketSupersededByNextSearchGeneration() async {
        let store = MailStore()
        let first = await store.beginSearchTicket()
        let firstCurrent = await store.isCurrentSearchTicket(first)
        XCTAssertTrue(firstCurrent)

        _ = await store.beginSearchGeneration()
        let firstStale = await store.isCurrentSearchTicket(first)
        XCTAssertFalse(firstStale)
    }

    func testRefreshLaneCompletionRequiresTheRunningTicket() async {
        let store = MailStore()
        let decision = await store.requestRefreshDecision(force: false)
        guard case .startNow(let ticket) = decision else {
            return XCTFail("an idle lane starts: \(decision)")
        }

        let completedWrongTicket = await store.completeRefreshCycle(ticket: ticket + 1)
        XCTAssertFalse(completedWrongTicket)

        let laneStillRefreshing = await store.refreshLaneSnapshot()
        XCTAssertTrue(laneStillRefreshing.isRefreshing)
        let completions = laneStillRefreshing.completionCount

        let completedWithExpectedTicket = await store.completeRefreshCycle(ticket: ticket)
        XCTAssertFalse(completedWithExpectedTicket)
        let afterCount = (await store.refreshLaneSnapshot()).completionCount
        XCTAssertEqual(afterCount, completions + 1)
        let laneAfter = await store.refreshLaneSnapshot()
        XCTAssertFalse(laneAfter.isRefreshing)
        XCTAssertFalse(laneAfter.refreshPending)
    }
}
