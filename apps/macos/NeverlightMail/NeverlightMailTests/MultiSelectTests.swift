import XCTest

@testable import NeverlightMail

/// Several conversations selected, and acted on together (#333).
@MainActor
final class MultiSelectTests: XCTestCase {
    private func message(_ id: String, account: String = "a", unread: UInt32 = 1) -> MessageInfo {
        MessageInfo(
            id: id, emailId: id, subject: id, from: "a@example.com", to: "b@example.com", date: "",
            isRead: unread == 0, isStarred: false, hasAttachments: false, messageCount: 1,
            unreadCount: unread, participants: "a", timestamp: 0, mailboxId: "inbox", accountId: account,
            threadId: id, messageId: nil, inReplyTo: nil)
    }

    private func folder(_ id: String, account: String = "a") -> FolderInfo {
        FolderInfo(
            name: id, path: id, unreadCount: 0, totalCount: 0, mailboxId: id, accountId: account,
            role: nil, sortOrder: 0)
    }

    private func listed() -> MailState {
        let state = MailState()
        state.messages = ["1", "2", "3"].map { message($0) }
        return state
    }

    private let batch = BatchText(doing: "Moving", done: "Moved", reason: "test")

    func testOneSelectedIsOpenAndSeveralOpenNothing() async {
        let state = listed()
        state.select(["1"])
        XCTAssertEqual(state.selectedMessage?.id, "1")
        await state.selectMessage(message("1"))
        XCTAssertNotNil(state.autoReadTask, "one opened waits to be marked read")

        state.select(["1", "3"])
        XCTAssertNil(state.selectedMessage)
        XCTAssertNil(state.autoReadTask, "several mark nothing read")
        XCTAssertTrue(state.conversation.isEmpty)
        XCTAssertEqual(state.selectedRows.map(\.id), ["1", "3"])
        XCTAssertTrue(state.canTriage)

        // The first click's open, running late.
        await state.selectMessage(message("1"))
        XCTAssertEqual(state.selectedIds, ["1", "3"])
        XCTAssertNil(state.autoReadTask)

        state.select([])
        XCTAssertFalse(state.canTriage)
        state.cancelReconnectTasks()
    }

    func testTheOpenConversationIsTheOnlySelectedRow() {
        let state = listed()
        state.select(["1", "2"])
        state.selectedMessage = state.messages[2]
        XCTAssertEqual(state.selectedIds, ["3"])
        state.selectedMessage = nil
        XCTAssertTrue(state.selectedIds.isEmpty)
    }

    func testRowsGoneFromTheListLeaveTheSelection() {
        let state = listed()
        state.select(["1", "2", "3"])
        state.messages.removeFirst()
        XCTAssertEqual(state.selectedIds, ["2", "3"])
        state.messages.removeFirst()
        XCTAssertTrue(state.selectedIds.isEmpty, "the one left isn't opened")
    }

    func testADragCarriesTheSelectionOnlyFromASelectedRow() {
        let state = listed()
        state.select(["1", "2"])
        XCTAssertEqual(state.actionRows(for: state.messages[0]).map(\.id), ["1", "2"])
        XCTAssertEqual(state.actionRows(for: state.messages[2]).map(\.id), ["3"])
    }

    func testRowsDroppedTwiceCountOnce() {
        let drag = MessageDrag(messages: [message("1"), message("2")])
        XCTAssertEqual(MessageDrag.rows([drag, drag]).map(\.id), ["1", "2"])
    }

    func testADropWithAnotherAccountsConversationIsRefusedWhole() {
        let state = MailState()
        let rows = [message("1"), message("2", account: "b")]
        XCTAssertFalse(state.acceptDrop(of: rows, on: folder("work")))
        XCTAssertEqual(state.status, "Cannot move messages between accounts")
    }

    func testOneRefusedDoesntStopTheRestAndIsCounted() async {
        let state = listed()
        var tried: [String] = []
        await state.runBatch(state.messages, batch) { row in
            tried.append(row.id)
            if row.id == "2" { throw BatchRefusal(message: "No right") }
        }
        XCTAssertEqual(tried, ["1", "2", "3"])
        XCTAssertEqual(state.status, "1 of 3 conversations not changed: No right")
        XCTAssertTrue(state.showActionError)
        XCTAssertTrue(state.reconnectTasks.isEmpty)
    }

    func testALostSessionStopsOnlyItsOwnAccount() async {
        let state = MailState()
        var tried: [String] = []
        let rows = [message("1"), message("2"), message("3", account: "b")]
        await state.runBatch(rows, batch) { row in
            tried.append(row.id)
            if row.accountId == "a" { throw MailStoreError.accountSessionMissing("a") }
        }
        XCTAssertEqual(tried, ["1", "3"])
        XCTAssertTrue(state.actionErrorTitle.hasPrefix("2 of 3"), state.actionErrorTitle)
        XCTAssertNotNil(state.reconnectTasks["a"])
        XCTAssertNil(state.reconnectTasks["b"])
        state.cancelReconnectTasks()
    }

    func testAllChangedSaysHowMany() async {
        let state = listed()
        await state.runBatch(state.messages, batch) { _ in }
        XCTAssertEqual(state.status, "Moved: 3 conversations")
        XCTAssertFalse(state.showActionError)
    }
}
