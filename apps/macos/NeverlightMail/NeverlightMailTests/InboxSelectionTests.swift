import XCTest

@testable import NeverlightMail

@MainActor
final class InboxSelectionTests: XCTestCase {
    private func folder(_ name: String, account: String, role: String?, unread: UInt32) -> FolderInfo {
        FolderInfo(
            name: name, path: name, unreadCount: unread, totalCount: unread,
            mailboxId: name, accountId: account, role: role, sortOrder: 1)
    }

    func testTheRoleWinsOverTheEnglishNameInSelectionAndBadges() {
        let state = MailState()
        let localized = folder("Posteingang", account: "a", role: "inbox", unread: 3)
        let named = folder("Inbox", account: "a", role: nil, unread: 12)
        let other = folder("Inbox", account: "b", role: "inbox", unread: 1)
        state.foldersByAccount = ["a": [named, localized], "b": [other]]
        state.selectedFolder = other

        XCTAssertEqual(state.inboxFolder(preferredAccountId: "a"), localized)
        XCTAssertEqual(state.totalInboxUnread(), 4)
        let delta = MailStore.unreadDelta(folders: state.foldersByAccount, baseline: [:], skipping: [])
        XCTAssertEqual(delta.totalInboxUnread, 4)
        XCTAssertEqual(delta.inboxNew, 4)
    }

    func testAnExplicitAccountNeverFallsBackToAnotherAccount() {
        let state = MailState()
        let other = folder("INBOX", account: "b", role: nil, unread: 1)
        state.foldersByAccount = ["a": [folder("Inbox", account: "a", role: "archive", unread: 2)], "b": [other]]
        state.selectedFolder = other
        XCTAssertNil(state.inboxFolder(preferredAccountId: "a"))
        XCTAssertNil(state.inboxFolder(preferredAccountId: "missing"))
        XCTAssertEqual(state.inboxFolder(), other)
        XCTAssertEqual(state.totalInboxUnread(), 1)
    }

    func testHostedUnitTestsUseTheEmptyApp() {
        XCTAssertTrue(MailLaunch.isUnitTest)
    }
}
