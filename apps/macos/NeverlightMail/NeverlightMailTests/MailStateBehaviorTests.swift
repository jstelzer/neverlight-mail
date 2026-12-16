import XCTest

@testable import NeverlightMail

@MainActor
final class MailStateBehaviorTests: XCTestCase {
    /// Poll until `condition` holds or `timeout` passes. Waits on async work
    /// without a fixed sleep, which flakes on a loaded CI runner.
    private func waitUntil(
        timeout: Duration = .seconds(5),
        _ condition: () async -> Bool
    ) async -> Bool {
        let clock = ContinuousClock()
        let deadline = clock.now + timeout
        while clock.now < deadline {
            if await condition() { return true }
            try? await Task.sleep(for: .milliseconds(10))
        }
        return await condition()
    }

    func testTokenNeededPromptsForTheAccount() {
        let state = MailState()
        let error = FfiError.TokenNeeded(
            account_id: "acct-1".intoRustString(),
            username: "me@example.com".intoRustString(),
            jmap_url: "https://api.fastmail.com/jmap/session".intoRustString()
        )

        XCTAssertTrue(state.promptForCredential(error, opId: "t"))
        XCTAssertTrue(state.needsToken)
        XCTAssertEqual(state.tokenPromptAccountId, "acct-1")
        XCTAssertEqual(state.tokenPromptUsername, "me@example.com")
        XCTAssertEqual(state.tokenPromptJmapUrl, "https://api.fastmail.com/jmap/session")
    }

    func testOtherErrorsDoNotPrompt() {
        let state = MailState()
        let offline = FfiError.RetryLater(message: "Couldn't reach the server".intoRustString())
        XCTAssertFalse(state.promptForCredential(offline, opId: "t"))
        XCTAssertFalse(state.promptForCredential(nil, opId: "t"))
        XCTAssertFalse(state.needsToken)
        XCTAssertFalse(state.needsOAuthReauth)
        XCTAssertEqual(errorMessage(offline), "Couldn't reach the server")
    }

    /// A throttled request starts no refresh, so it mustn't wait for one: none
    /// will ever complete here. The test waits for it to return, not for a
    /// time limit, which a loaded CI runner missed (0.40 s against 0.2 s).
    func testRequestRefreshAndWaitReturnsWhenThrottled() async {
        let state = MailState()
        await state._debugSetRefreshLane(.justRan)
        let before = await state.store.refreshLaneSnapshot()
        let completion = CompletionFlag()

        Task {
            await state.requestRefreshAndWait(force: false)
            await completion.markDone()
        }

        let returned = await waitUntil { await completion.isDone() }
        XCTAssertTrue(returned, "a throttled request waited for a refresh")
        let after = await state.store.refreshLaneSnapshot()
        XCTAssertFalse(after.isRefreshing, "a throttled request started a refresh")
        XCTAssertEqual(after.completionCount, before.completionCount)
    }

    func testRequestRefreshAndWaitQueuedNeedsTwoCompletions() async {
        let state = MailState()
        await state._debugSetRefreshLane(.running)
        let completion = CompletionFlag()

        Task {
            await state.requestRefreshAndWait(force: false)
            await completion.markDone()
        }

        try? await Task.sleep(for: .milliseconds(80))
        let doneAfterStart = await completion.isDone()
        XCTAssertFalse(doneAfterStart)

        await state._debugIncrementRefreshCompletion()
        try? await Task.sleep(for: .milliseconds(80))
        let doneAfterOneCompletion = await completion.isDone()
        XCTAssertFalse(doneAfterOneCompletion)

        await state._debugIncrementRefreshCompletion()
        let doneAfterTwoCompletions = await waitUntil { await completion.isDone() }
        XCTAssertTrue(doneAfterTwoCompletions)
    }

    func testRefreshWatchdogStuckAndClear() async {
        let state = MailState()
        await state._debugTriggerStuckRefresh(checkAfter: 0.05, opId: "refresh-watchdog-test")

        // Wait for the watchdog to fire, force-clear, and the recovery refresh
        // to finish.
        let recovered = await waitUntil {
            state.diagnosticsRefreshStuckCount == 1
                && !state.diagnosticsRefreshStuck
                && !state.diagnosticsIsRefreshing
        }
        XCTAssertTrue(recovered, "watchdog didn't fire and recover within the deadline")
        // Stuck was detected (count incremented) and auto-cleared by recovery refresh
        XCTAssertEqual(state.diagnosticsRefreshStuckCount, 1)
        XCTAssertFalse(state.diagnosticsRefreshStuck, "Stuck auto-clears after force-clear recovery refresh")
        XCTAssertFalse(state.diagnosticsIsRefreshing)
    }

    func testRefreshEvictsSelectedFolderWhenCanonicalFolderMissing() async {
        let state = MailState()
        let staleFolder = FolderInfo(
            name: "Inbox",
            path: "INBOX",
            unreadCount: 1,
            totalCount: 1,
            mailboxId: "42",
            accountId: "account-1",
            role: nil,
            sortOrder: 0
        )
        let message = MessageInfo(
            id: "account-1-42-100",
            emailId: "100",
            subject: "subject",
            from: "from@example.com",
            to: "to@example.com",
            date: "2026-03-04",
            isRead: false,
            isStarred: false,
            hasAttachments: false,
            messageCount: 1,
            unreadCount: 1,
            participants: "from@example.com",
            timestamp: 1,
            mailboxId: "42",
            accountId: "account-1",
            threadId: nil,
            messageId: nil,
            inReplyTo: nil
        )
        state.selectedFolder = staleFolder
        state.selectedMessage = message
        state.messages = [message]
        state.conversation = [
            ConversationEntry(id: message.emailId, message: message, body: nil, isSent: false, loaded: false)
        ]

        await state.refresh(opId: "refresh-missing-folder-test")

        XCTAssertNil(state.selectedFolder)
        XCTAssertNil(state.selectedMessage)
        XCTAssertTrue(state.conversation.isEmpty)
        XCTAssertTrue(state.messages.isEmpty)
        XCTAssertEqual(state.mailboxPhase, .error)
        XCTAssertEqual(state.status, "Error: Selected folder no longer exists on server")
    }

    func testCanonicalFolderEnforcementEvictsStaleSelectionAndViewport() async {
        let state = MailState()
        let staleFolder = FolderInfo(
            name: "Inbox",
            path: "INBOX",
            unreadCount: 2,
            totalCount: 2,
            mailboxId: "7",
            accountId: "account-x",
            role: nil,
            sortOrder: 0
        )
        let message = MessageInfo(
            id: "account-x-7-10",
            emailId: "10",
            subject: "subject",
            from: "from@example.com",
            to: "to@example.com",
            date: "2026-03-04",
            isRead: false,
            isStarred: false,
            hasAttachments: false,
            messageCount: 1,
            unreadCount: 1,
            participants: "from@example.com",
            timestamp: 1,
            mailboxId: "7",
            accountId: "account-x",
            threadId: nil,
            messageId: nil,
            inReplyTo: nil
        )
        state.selectedFolder = staleFolder
        state.selectedMessage = message
        state.messages = [message]
        state.conversation = [
            ConversationEntry(id: message.emailId, message: message, body: nil, isSent: false, loaded: false)
        ]

        let retained = state._debugEnforceSelectedFolderCanonicalOrEvict(source: "test", opId: "evict-test")

        XCTAssertFalse(retained)
        XCTAssertNil(state.selectedFolder)
        XCTAssertNil(state.selectedMessage)
        XCTAssertTrue(state.conversation.isEmpty)
        XCTAssertTrue(state.messages.isEmpty)
        XCTAssertEqual(state.mailboxPhase, .error)
        XCTAssertEqual(state.status, "Error: Selected folder no longer exists on server")
    }
}

private actor CompletionFlag {
    private var done = false

    func markDone() {
        done = true
    }

    func isDone() -> Bool {
        done
    }
}
