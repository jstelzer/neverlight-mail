import XCTest

@testable import NeverlightMail

/// One account's mail stays its own: every account here has an email "e1".
@MainActor
final class AccountIsolationTests: XCTestCase {
    /// A session no test may use: any call on it would crash. It stands for
    /// an account that must get no requests.
    private func untouchable() -> FfiJmapSession {
        let session = FfiJmapSession(ptr: UnsafeMutableRawPointer(bitPattern: 8)!)
        session.isOwned = false
        return session
    }

    func testABodyIsNeverAskedOfAnotherAccount() async {
        let store = MailStore()
        await store.setSession(untouchable(), of: "b")

        do {
            _ = try await store.fetchBody(accountId: "a", emailId: "e1")
            XCTFail("account a has no session")
        } catch MailStoreError.accountSessionMissing(let account) {
            XCTAssertEqual(account, "a")
        } catch {
            XCTFail("\(error)")
        }
    }

    // MARK: - Removing an account

    private func account(_ id: String) -> AccountInfo {
        AccountInfo(
            id: id, label: id, jmapUrl: "https://\(id).example/session", username: id, email: "\(id)@example.com",
            senderAddresses: [])
    }

    private func inbox(_ account: String, unread: UInt32 = 3) -> FolderInfo {
        FolderInfo(
            name: "Inbox", path: "Inbox", unreadCount: unread, totalCount: unread, mailboxId: "inbox",
            accountId: account, role: "inbox", sortOrder: 0)
    }

    private func row(_ account: String) -> MessageInfo {
        MessageInfo(
            id: "\(account)-inbox-t1", emailId: "e1", subject: "\(account)'s secret", from: "x@example.com",
            to: "\(account)@example.com", date: "", isRead: false, isStarred: false, hasAttachments: false,
            messageCount: 1, unreadCount: 1, participants: "x", timestamp: 0, mailboxId: "inbox",
            accountId: account, threadId: "t1", messageId: nil, inReplyTo: nil)
    }

    /// Connected to `ids`, with the first one's conversation open.
    private func connected(_ ids: [String]) async -> MailState {
        let state = MailState()
        state.markReadChoice = .Never
        for id in ids {
            await state.store.setSession(untouchable(), of: id)
            await state.store.keep([inbox(id)], for: id)
            await state.store.keep([row(id)], hasMore: true, accountId: id, mailboxId: "inbox")
            state.foldersByAccount[id] = [inbox(id)]
        }
        await state.store.setAccounts(ids.map(account))
        state.accounts = ids.map(account)
        let open = row(ids[0])
        state.selectedFolder = inbox(ids[0])
        state.messages = [open]
        state.hasMoreThreads = true
        state.selectedMessage = open
        state.conversation = [
            ConversationEntry(
                id: "e1", message: open, body: MessageBody(markdown: "secret", plain: "secret", attachments: []),
                isSent: false, loaded: true)
        ]
        return state
    }

    func testRemovingTheLastAccountLeavesNothingOnScreen() async {
        let state = await connected(["a"])
        state.composeAccountId = "a"
        state.composeDraftId = "d1"
        state.isComposing = true
        XCTAssertEqual(state.totalInboxUnread(), 3)

        await state.forgetAccount("a")

        XCTAssertTrue(state.accounts.isEmpty)
        XCTAssertTrue(state.messages.isEmpty)
        XCTAssertTrue(state.conversation.isEmpty)
        XCTAssertNil(state.selectedMessage)
        XCTAssertNil(state.selectedFolder)
        XCTAssertFalse(state.hasMoreThreads)
        XCTAssertFalse(state.isComposing)
        XCTAssertNil(state.composeDraftId, "closing compose saves no draft to it")
        XCTAssertEqual(state.totalInboxUnread(), 0)
        let sessions = await state.store.sessionCount()
        let rows = await state.store.mailboxMessages(accountId: "a", mailboxId: "inbox")
        XCTAssertEqual(sessions, 0)
        XCTAssertTrue(rows.isEmpty)
    }

    func testRemovingOneAccountKeepsTheOther() async {
        let state = await connected(["b", "a"])
        await state.store.snapshotUnreadBaseline()
        await state.store.keep([inbox("b", unread: 4)], for: "b")

        await state.forgetAccount("a")

        XCTAssertEqual(state.accounts.map(\.id), ["b"])
        XCTAssertEqual(state.messages.map(\.accountId), ["b"])
        XCTAssertEqual(state.conversation.count, 1)
        XCTAssertEqual(state.selectedFolder?.accountId, "b")
        let kept = await state.store.hasSession("b")
        let gone = await state.store.hasSession("a")
        XCTAssertTrue(kept)
        XCTAssertFalse(gone)
        let news = await state.store.unreadDeltaSinceBaseline(skipping: [])
        XCTAssertEqual(news.inboxNew, 1, "mail that came for b is still news")
    }

    func testWorkUnderWayBringsNothingBack() async {
        let state = await connected(["a"])
        let ticket = await state.store.beginMessageSelectionTicket()
        let late = MailboxSnapshot(
            accounts: [account("a")], foldersByAccount: ["a": [inbox("a")]], messages: [],
            selectedFolder: inbox("a"), selectedMessage: nil, phase: .idle, status: "")

        await state.forgetAccount("a")

        // A connect, a folder fetch and a list read that end only now.
        let session = await state.store.keep(untouchable(), for: "a")
        await state.store.keep([inbox("a")], for: "a")
        await state.store.keep([row("a")], hasMore: false, accountId: "a", mailboxId: "inbox")
        await state.store.upsertMessageInMailbox(accountId: "a", mailboxId: "inbox", message: row("a"))
        state.apply(snapshot: late)
        await state.dropSessionAndScheduleReconnect("a", reason: "test")

        XCTAssertFalse(session)
        let sessions = await state.store.sessionCount()
        let folders = await state.store.foldersSnapshot()
        let rows = await state.store.mailboxMessages(accountId: "a", mailboxId: "inbox")
        let current = await state.store.isCurrentMessageSelectionTicket(ticket)
        XCTAssertEqual(sessions, 0)
        XCTAssertTrue(folders.isEmpty)
        XCTAssertTrue(rows.isEmpty)
        XCTAssertFalse(current)
        XCTAssertTrue(state.accounts.isEmpty)
        XCTAssertTrue(state.foldersByAccount.isEmpty)
        XCTAssertNil(state.selectedFolder)
        XCTAssertTrue(state.reconnectTasks.isEmpty, "never connected again")
    }
}

extension MailStore {
    func setSession(_ session: FfiJmapSession, of accountId: String) {
        sessions[accountId] = session
    }

    func setAccounts(_ list: [AccountInfo]) {
        accounts = list
    }
}
