import XCTest

@testable import NeverlightMail

/// When an opened conversation is marked read (#325): core's choices across
/// the bridge, kept per device in UserDefaults.
final class MarkReadTests: XCTestCase {
    private func defaults() throws -> UserDefaults {
        let name = "MarkReadTests.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
        addTeardownBlock { defaults.removePersistentDomain(forName: name) }
        return defaults
    }

    func testTheChoicesAreCoresInOrder() {
        let choices = MarkReadPreferences.choices
        XCTAssertEqual(choices, [.Immediately, .After2s, .After5s, .After10s, .Never])
        XCTAssertEqual(ffi_mark_read_label(.Never).toString(), "Never (only by hand)")
    }

    func testNothingStoredIsCoresDefaultAndAChoiceIsKept() throws {
        let preferences = MarkReadPreferences(defaults: try defaults())
        XCTAssertEqual(preferences.choice, .After5s)
        preferences.choice = .Never
        XCTAssertEqual(preferences.choice, .Never)
        preferences.choice = .After2s
        XCTAssertEqual(preferences.choice, .After2s)
    }

    func testAnUnknownStoredKeyIsTheDefault() throws {
        let defaults = try defaults()
        defaults.set("30s", forKey: "markRead.choice")
        XCTAssertEqual(MarkReadPreferences(defaults: defaults).choice, .After5s)
    }

    func testTheWaitFollowsTheChoiceOnlyForUnreadRows() {
        XCTAssertEqual(MailState.markReadWait(.After5s, unreadCount: 1), .seconds(5))
        XCTAssertEqual(MailState.markReadWait(.After10s, unreadCount: 3), .seconds(10))
        XCTAssertEqual(MailState.markReadWait(.Immediately, unreadCount: 1), .zero)
        XCTAssertNil(MailState.markReadWait(.Never, unreadCount: 1))
        for choice in MarkReadPreferences.choices {
            XCTAssertNil(MailState.markReadWait(choice, unreadCount: 0))
        }
    }

    /// #327: the row stays unread, so the user is told why, and core's policy
    /// for the failure runs (here: no session, so reconnect).
    @MainActor
    func testAFailedMarkReadIsShownAndHandled() async {
        let state = MailState()
        let mail = message(unread: 1)
        state.messages = [mail]

        await state.markRead(mail)

        XCTAssertEqual(state.status, "Flag update failed: No active mail session for account a")
        XCTAssertNotNil(state.reconnectTasks["a"])
        XCTAssertEqual(state.messages.first?.isRead, false)
        state.cancelReconnectTasks()
    }

    @MainActor
    func testMarkReadLeavesAReadRowAlone() async {
        let state = MailState()
        let before = state.status
        await state.markRead(message(unread: 0))
        XCTAssertEqual(state.status, before, "a toggle would have tried to mark it unread")
        XCTAssertTrue(state.reconnectTasks.isEmpty)
    }

    private func message(unread: UInt32) -> MessageInfo {
        MessageInfo(
            id: "a-m", emailId: "m", subject: "s", from: "a@example.com", to: "b@example.com", date: "",
            isRead: unread == 0, isStarred: false, hasAttachments: false, messageCount: 1,
            unreadCount: unread, participants: "a", timestamp: 0, mailboxId: "inbox", accountId: "a",
            threadId: "m", messageId: nil, inReplyTo: nil)
    }
}
