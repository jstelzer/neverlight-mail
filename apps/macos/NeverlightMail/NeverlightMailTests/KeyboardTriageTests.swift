import XCTest

@testable import NeverlightMail

/// The keyboard triage commands (#12).
@MainActor
final class KeyboardTriageTests: XCTestCase {
    private func message(_ id: String) -> MessageInfo {
        MessageInfo(
            id: id, emailId: id, subject: id, from: "a@example.com", to: "b@example.com", date: "",
            isRead: false, isStarred: false, hasAttachments: false, messageCount: 1, unreadCount: 1,
            participants: "a", timestamp: 0, mailboxId: "inbox", accountId: "acct", threadId: id,
            messageId: nil, inReplyTo: nil)
    }

    func testNextAndPreviousStepThroughTheListAndStopAtItsEnds() {
        let state = MailState()
        state.messages = ["1", "2", "3"].map(message)
        state.selectAdjacentMessage(.next)
        XCTAssertEqual(state.selectedMessage?.id, "1", "nothing selected: the first")
        state.selectAdjacentMessage(.next)
        state.selectAdjacentMessage(.next)
        state.selectAdjacentMessage(.next)
        XCTAssertEqual(state.selectedMessage?.id, "3", "stays on the last")
        state.selectAdjacentMessage(.previous)
        XCTAssertEqual(state.selectedMessage?.id, "2")
    }

    func testTriageNeedsASelectionAndNoCompose() {
        let state = MailState()
        XCTAssertFalse(state.canTriage)
        state.selectedMessage = message("1")
        XCTAssertTrue(state.canTriage)
        state.isComposing = true
        XCTAssertFalse(state.canTriage, "compose's keys are compose's")
    }

    func testArchiveWithoutAnArchiveFolderSaysSo() {
        let state = MailState()
        // A folder named Archive without the role isn't the archive.
        state.foldersByAccount["acct"] = [
            FolderInfo(
                name: "Archive", path: "Archive", unreadCount: 0, totalCount: 0, mailboxId: "m1",
                accountId: "acct", role: nil, sortOrder: 0)
        ]
        state.requestArchiveMessage(message("1"))
        XCTAssertEqual(state.status, "This account has no Archive folder")
    }
}
