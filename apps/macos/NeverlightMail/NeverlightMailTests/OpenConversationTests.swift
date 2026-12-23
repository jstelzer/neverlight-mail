import SwiftUI
import XCTest

@testable import NeverlightMail

/// The open conversation stays as it is when only its row's flags change (#379).
@MainActor
final class OpenConversationTests: XCTestCase {
    private func row(
        _ id: String = "1", email: String = "e1", emails: UInt32 = 1, unread: UInt32 = 1, starred: Bool = false
    ) -> MessageInfo {
        MessageInfo(
            id: id, emailId: email, subject: id, from: "a@example.com", to: "b@example.com", date: "",
            isRead: unread == 0, isStarred: starred, hasAttachments: false, messageCount: emails,
            unreadCount: unread, participants: "a", timestamp: 0, mailboxId: "inbox", accountId: "a",
            threadId: id, messageId: nil, inReplyTo: nil)
    }

    private func entry(_ row: MessageInfo, body: Bool = true) -> ConversationEntry {
        ConversationEntry(
            id: row.emailId, message: row,
            body: body ? MessageBody(markdown: "Hello", plain: "Hello", attachments: []) : nil,
            isSent: false, loaded: true)
    }

    private func opened(_ row: MessageInfo) -> MailState {
        let state = MailState()
        state.markReadChoice = .Never
        state.selectedFolder = FolderInfo(
            name: "Inbox", path: "Inbox", unreadCount: 0, totalCount: 0, mailboxId: "inbox", accountId: "a",
            role: nil, sortOrder: 0)
        state.messages = [row]
        state.selectedMessage = row
        state.conversation = [entry(row)]
        return state
    }

    func testOnlyAnotherConversationOpens() {
        let shown = [entry(row())]
        XCTAssertEqual(ConversationUpdate.of(old: nil, new: row(), shown: []), .open)
        XCTAssertEqual(ConversationUpdate.of(old: row(), new: row("2"), shown: shown), .open)
        XCTAssertEqual(ConversationUpdate.of(old: row(), new: row(unread: 0), shown: shown), .keep)
        XCTAssertEqual(ConversationUpdate.of(old: row(), new: row(starred: true), shown: shown), .keep)
    }

    func testAReplyLoadsItAgain() {
        let shown = [entry(row())]
        XCTAssertEqual(ConversationUpdate.of(old: row(), new: row(email: "e2", emails: 2), shown: shown), .reload)
        // One in another mailbox changes only the count.
        XCTAssertEqual(ConversationUpdate.of(old: row(), new: row(emails: 2), shown: shown), .reload)
    }

    func testWhatNeverLoadedIsLoadedOnAFlagChange() {
        let read = row(unread: 0)
        XCTAssertEqual(ConversationUpdate.of(old: row(), new: read, shown: []), .finishLoading)
        XCTAssertEqual(
            ConversationUpdate.of(old: row(), new: read, shown: [entry(row(), body: false)]), .finishLoading)
    }

    func testAReloadKeepsWhatIsShown() async {
        let state = opened(row())
        await state.reloadConversation(row(), opId: "test")
        XCTAssertEqual(state.conversation.map(\.id), ["e1"], "no session: the reload failed")
        XCTAssertNotNil(state.conversation.first?.body)
        XCTAssertFalse(state.isLoadingBody)
    }

    func testTheWaitEndsOnceReadAndMarkingUnreadStartsNone() async {
        let state = opened(row())
        state.markReadChoice = .After10s
        state.selectedRowChanged(from: row(), to: row(emails: 2))
        XCTAssertNotNil(state.autoReadTask)
        state.selectedRowChanged(from: row(), to: row(starred: true))
        XCTAssertNotNil(state.autoReadTask, "a star doesn't end it")
        state.selectedRowChanged(from: row(), to: row(unread: 0))
        XCTAssertNil(state.autoReadTask)
        state.selectedRowChanged(from: row(unread: 0), to: row())
        XCTAssertNil(state.autoReadTask)
    }

    /// Through the list itself, which is what sees the row change.
    func testMarkingReadInTheListLeavesTheConversationShown() async throws {
        let state = opened(row())
        let window = host(MessageListView(state: state))
        defer { close(window) }
        try await Task.sleep(for: .milliseconds(500))
        state.conversation = [entry(row())]

        let read = row(unread: 0)
        state.messages = [read]
        state.selectedMessage = read
        try await Task.sleep(for: .milliseconds(500))
        XCTAssertEqual(state.conversation.map(\.id), ["e1"])

        // The list is listening: another row does open.
        let other = row("2", email: "e2", unread: 0)
        state.messages = [read, other]
        state.selectedMessage = other
        try await Task.sleep(for: .milliseconds(500))
        XCTAssertTrue(state.conversation.isEmpty)
    }

    #if os(macOS)
    private func host(_ view: some View) -> NSWindow {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 400, height: 600), styleMask: [.borderless],
            backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: view)
        window.orderBack(nil)
        return window
    }

    private func close(_ window: NSWindow) { window.close() }
    #else
    private func host(_ view: some View) -> UIWindow {
        let scene = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first
        let window = scene.map { UIWindow(windowScene: $0) } ?? UIWindow()
        window.rootViewController = UIHostingController(rootView: view)
        window.isHidden = false
        return window
    }

    private func close(_ window: UIWindow) { window.isHidden = true }
    #endif
}
