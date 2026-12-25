import XCTest

@testable import NeverlightMail

/// The keychain, in memory. `refuses`: it won't store; `undeletable`: nor
/// delete.
final class KeptPush: @unchecked Sendable {
    var routes: PushRoutes = [:]
    var refuses = false
    var undeletable = false
    var identity: Result<PushKeys?, any Error> = .success(nil)
    var dropped: Set<String> = []

    private func stored() throws { if refuses { throw CocoaError(.fileWriteUnknown) } }
    private func deleted() throws { if undeletable { throw CocoaError(.fileWriteNoPermission) } }

    var store: PushRouteStore {
        PushRouteStore(
            identity: { try self.identity.get() },
            read: { self.routes },
            write: { routes in
                try self.stored()
                self.routes = routes
            },
            dropChecks: { accounts in
                try self.stored()
                self.dropped.formUnion(accounts)
            },
            invalidate: {
                try self.deleted()
                self.routes = [:]
            },
            wipe: { replacement in
                try self.deleted()
                self.routes = [:]
                self.identity = .success(replacement)
            })
    }

    func breaks(_ broken: Bool) { (refuses, undeletable) = (broken, broken) }
}

@MainActor
extension XCTestCase {
    /// The app after a restart: what it kept, and nothing in memory.
    func restarted(_ state: MailState, _ kept: KeptPush) -> MailState {
        let next = MailState()
        next.pushPreferences = state.pushPreferences
        next.pushRoutes = kept.store
        next.pushUnsubscriber = state.pushUnsubscriber
        return next
    }

    func state(_ kept: KeptPush) throws -> MailState {
        let name = "push-routes-tests-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
        addTeardownBlock { defaults.removePersistentDomain(forName: name) }
        let state = MailState()
        state.pushPreferences = PushPreferences(defaults: defaults)
        state.pushRoutes = kept.store
        return state
    }
}

/// Taking push away, with a keychain or a server that won't have it: what
/// isn't done is kept, and finished later.
@MainActor
final class PushRemovalTests: XCTestCase {
    private let install = PushKeys.generate()

    private func route(_ label: String?) -> PushRoute {
        PushRoute(PushKeys.generate(installId: install.installId), label: label)
    }

    // MARK: - Removing an account

    /// Keys that can't be read now may be readable later: the account's
    /// subscription, key and name would still be in use.
    func testAnUnreadableKeychainStopsARemovalUntilItRecovers() async throws {
        let kept = KeptPush()
        kept.routes = ["a": route("Home")]
        kept.identity = .failure(CocoaError(.fileReadUnknown))
        let state = try state(kept)
        state.pushPreferences.verified = ["a": "s1"]
        var destroyed: [String] = []
        state.pushUnsubscriber = { account, _ in destroyed.append(account) }

        let failure = await state.removePushSubscription(accountId: "a")
        XCTAssertNotNil(failure)
        XCTAssertEqual(state.pushPreferences.holding, ["a"])
        XCTAssertNotNil(kept.routes["a"])
        XCTAssertEqual(destroyed, [])

        kept.identity = .success(install)
        let again = await state.removePushSubscription(accountId: "a")
        XCTAssertNil(again)
        XCTAssertEqual(destroyed, ["a"])
        XCTAssertEqual(state.pushPreferences.holding, [])
        XCTAssertEqual(kept.routes, [:])
    }

    func testAnUnreadableKeychainStopsNoRemovalOfAnAccountWithoutPush() async throws {
        let kept = KeptPush()
        kept.identity = .failure(CocoaError(.fileReadUnknown))
        let failure = try await state(kept).removePushSubscription(accountId: "a")
        XCTAssertNil(failure)
    }

    /// The server was told; only the key wouldn't go. Finishing needs no
    /// session and doesn't tell it again.
    func testARemovalFinishesOfflineOnceItsServerWasTold() async throws {
        let kept = KeptPush()
        kept.routes = ["a": route("Home")]
        kept.identity = .success(install)
        kept.breaks(true)
        let state = try state(kept)
        state.pushPreferences.verified = ["a": "s1"]
        var told = 0
        state.pushUnsubscriber = { _, _ in told += 1 }

        let failure = await state.removePushSubscription(accountId: "a")
        XCTAssertNotNil(failure)
        XCTAssertEqual(state.pushPreferences.cleanup, ["a"])
        XCTAssertEqual(state.pushPreferences.holding, [], "its server has nothing left")

        let next = restarted(state, kept)
        next.pushUnsubscriber = { _, _ in throw MailStoreError.noSession }
        kept.breaks(false)
        let again = await next.removePushSubscription(accountId: "a")
        XCTAssertNil(again)
        XCTAssertEqual(told, 1)
        XCTAssertEqual(kept.routes, [:])
        XCTAssertEqual(kept.dropped, ["a"])
        XCTAssertEqual(next.pushPreferences.cleanup, [])
    }

    /// Whether it was destroyed isn't known: it's never skipped.
    func testARemovalWaitsForAServerThatWasntTold() async throws {
        let kept = KeptPush()
        kept.routes = ["a": route("Home")]
        kept.identity = .success(install)
        let state = try state(kept)
        state.pushPreferences.verified = ["a": "s1"]
        state.pushUnsubscriber = { _, _ in throw MailStoreError.noSession }
        for _ in 0..<2 {
            let failure = await state.removePushSubscription(accountId: "a")
            XCTAssertNotNil(failure)
            XCTAssertEqual(state.pushPreferences.holding, ["a"])
        }
    }

    // MARK: - Another credential

    /// Neither the old subscription nor its key would go: the old sign-in's
    /// pushes still open as this account's, so it isn't subscribed with that
    /// key, across restarts, until the key has gone.
    func testAnAccountIsPausedUntilItsOldKeyHasGone() async throws {
        let kept = KeptPush()
        kept.routes = ["a": route("Home"), "b": route("Work")]
        kept.identity = .success(install)
        kept.breaks(true)
        let old = kept.routes["a"]?.key
        let state = try state(kept)
        state.pushPreferences.choice = .on
        state.pushPreferences.verified = ["a": "s1", "b": "s2"]
        state.pushUnsubscriber = { _, _ in throw MailStoreError.noSession }

        let left = await state.releasePushSubscription(beforeReplacing: "a")
        XCTAssertNotNil(left)
        XCTAssertEqual(state.pushPreferences.holding, ["a", "b"], "a save that fails still knows it")
        XCTAssertEqual(state.pushPreferences.cleanup, ["a"], "nor is it lost if the app quits here")

        await state.newCredentialStored("a")
        XCTAssertEqual(state.pushPreferences.holding, ["b"])
        XCTAssertEqual(state.pushAccounts["a"], MailState.pushPaused)
        XCTAssertEqual(kept.routes["a"]?.key, old)

        let next = restarted(state, kept)
        let paused = try next.pushKeysForSubscribing(["a", "b"], installId: install.installId)
        XCTAssertEqual(Set(paused.keys), ["b"])
        XCTAssertEqual(next.pushPreferences.verified, ["b": "s2"], "b goes on")
        kept.identity = .failure(CocoaError(.fileReadUnknown))
        let removal = await next.removePushSubscription(accountId: "a")
        XCTAssertNotNil(removal, "its key is still there")

        kept.breaks(false)
        try next.finishPushCleanup()
        let keys = try next.pushKeysForSubscribing(["a", "b"], installId: install.installId)
        XCTAssertEqual(Set(keys.keys), ["a", "b"])
        XCTAssertNotEqual(kept.routes["a"]?.key, old)
    }

    /// The server rejected the token, so there's no session to unsubscribe
    /// with: the token typed instead must not go on with the old key.
    func testATokenTypedAtThePromptGetsANewKey() async throws {
        let kept = KeptPush()
        kept.routes = ["a": route("Home")]
        kept.identity = .success(install)
        let old = kept.routes["a"]?.key
        let state = try state(kept)
        state.pushPreferences.choice = .on
        state.pushPreferences.verified = ["a": "s1"]
        var asked: [String] = []
        state.pushUnsubscriber = { id, _ in
            asked.append(id)
            throw MailStoreError.noSession
        }
        (state.tokenPromptAccountId, state.tokenPromptUsername, state.tokenInput) = ("a", "me", "new")
        state.needsToken = true

        state.tokenStorer = { _, _, _ in throw CocoaError(.fileWriteUnknown) }
        do {
            _ = try await state.replaceToken()
            XCTFail("not stored")
        } catch {}
        XCTAssertTrue(state.needsToken)
        XCTAssertEqual(state.tokenInput, "new")
        XCTAssertEqual(state.pushPreferences.holding, ["a"], "still the old token's")

        var stored: [String] = []
        state.tokenStorer = { username, _, token in stored = [username, token] }
        let left = try await state.replaceToken()
        XCTAssertNotNil(left, "says the old sign-in may still push")
        XCTAssertEqual(stored, ["me", "new"])
        XCTAssertEqual(asked, ["a", "a"])
        XCTAssertFalse(state.needsToken)
        XCTAssertEqual(state.pushPreferences.holding, [])
        XCTAssertEqual(kept.routes, [:])
        _ = try state.pushKeysForSubscribing(["a"], installId: install.installId)
        XCTAssertNotEqual(kept.routes["a"]?.key, old)
    }

    /// Another account's prompt comes up while the first one's token is being
    /// stored: the token must not be left there to send to the other's server.
    func testATypedTokenDoesntCarryOverToAnotherAccountsPrompt() async throws {
        func prompt(_ state: MailState, _ id: String) {
            _ = state.promptForCredential(
                .TokenNeeded(
                    account_id: id.intoRustString(), username: id.intoRustString(),
                    jmap_url: "https://\(id).example/jmap".intoRustString()), opId: "t")
        }
        let kept = KeptPush()
        kept.identity = .success(install)
        let state = try state(kept)
        prompt(state, "a")
        state.tokenInput = "a's"
        prompt(state, "a")
        XCTAssertEqual(state.tokenInput, "a's", "the same prompt again")

        state.pushUnsubscriber = { _, _ in prompt(state, "b") }
        var stored: [String] = []
        state.tokenStorer = { stored = [$0, $1, $2] }
        _ = try await state.replaceToken()

        XCTAssertEqual(stored, ["a", "https://a.example/jmap", "a's"])
        XCTAssertEqual(state.tokenPromptAccountId, "b")
        XCTAssertEqual(state.tokenInput, "")
        XCTAssertTrue(state.needsToken, "b's prompt stays")
    }

    /// While the token is stored, the same account is asked about at another
    /// address, or the user types another token: neither is dismissed.
    func testAPromptChangedDuringTheSaveStays() async throws {
        let kept = KeptPush()
        kept.identity = .success(install)
        let state = try state(kept)
        state.tokenStorer = { _, _, _ in }
        let changes: [@MainActor () -> Void] = [
            {
                state.tokenPromptJmapUrl = "https://new.example/jmap"
                state.tokenInput = "later"
            },
            { state.tokenInput = "later" },
        ]
        for change in changes {
            (state.tokenPromptAccountId, state.tokenPromptJmapUrl) = ("a", "https://a.example/jmap")
            (state.tokenInput, state.needsToken) = ("first", true)
            state.pushUnsubscriber = { _, _ in change() }
            _ = try await state.replaceToken()
            XCTAssertTrue(state.needsToken)
            XCTAssertEqual(state.tokenInput, "later")
        }
    }

    // MARK: - Off and reset

    func testOffIsntDoneUntilTheKeysAreDeleted() async throws {
        let kept = KeptPush()
        kept.routes = ["a": route("Home")]
        kept.identity = .success(install)
        kept.breaks(true)
        let state = try state(kept)
        state.pushPreferences.verified = ["a": "s1"]
        state.pushUnsubscriber = { _, _ in }

        await state.removePushSubscriptions()
        guard case .failed = state.pushPhase else { return XCTFail("\(state.pushPhase)") }
        XCTAssertEqual(state.pushPreferences.cleanup, ["a"])

        kept.breaks(false)
        let next = restarted(state, kept)
        await next.startPushIfChosen()
        XCTAssertEqual(next.pushPhase, .off)
        XCTAssertEqual(kept.routes, [:])
        XCTAssertNil(try kept.identity.get())
        XCTAssertFalse(next.pushPreferences.wiping)
        XCTAssertEqual(next.pushPreferences.cleanup, [])
    }

    func testOffAndResetWithUnreadableKeysForgetNothing() async throws {
        let kept = KeptPush()
        kept.identity = .failure(CocoaError(.fileReadUnknown))
        let state = try state(kept)
        state.pushPreferences.verified = ["a": "s1"]
        state.pushUnsubscriber = { _, _ in XCTFail("no client id to tell a server") }
        for step in [state.removePushSubscriptions, state.resetPush] {
            await step()
            guard case .failed = state.pushPhase else { return XCTFail("\(state.pushPhase)") }
            XCTAssertEqual(state.pushPreferences.verified, ["a": "s1"])
        }
    }

    /// "a" is told, "b" can't be reached.
    func testAResetReusesNoKeyThatWouldntGo() async throws {
        let kept = KeptPush()
        kept.routes = ["a": route("Home"), "b": route("Work")]
        kept.identity = .success(install)
        kept.breaks(true)
        let state = try state(kept)
        state.pushPreferences.verified = ["a": "s1", "b": "s2"]
        state.pushUnsubscriber = { id, _ in if id == "b" { throw MailStoreError.noSession } }

        await state.resetPush()
        guard case .failed = state.pushPhase else { return XCTFail("\(state.pushPhase)") }
        XCTAssertEqual(state.pushPreferences.cleanup, ["a", "b"])
        XCTAssertEqual(state.pushPreferences.holding, ["b"])
        XCTAssertEqual(try state.pushKeysForSubscribing(["a", "b"], installId: install.installId).count, 0)

        kept.breaks(false)
        await state.resetPush()
        XCTAssertEqual(kept.routes, [:])
        let new = try XCTUnwrap(try kept.identity.get())
        XCTAssertEqual(new.installId, install.installId, "b's server knows its old one by this")
        XCTAssertNotEqual(new.p256dh, install.p256dh)
        XCTAssertEqual(state.pushPreferences.leftover, ["b"])
        XCTAssertEqual(state.pushPreferences.cleanup, [])
    }
}
