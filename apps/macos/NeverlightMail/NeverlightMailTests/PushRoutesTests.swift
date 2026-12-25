import XCTest

@testable import NeverlightMail

/// Whose a push is: the account whose key opened it, never one guessed from
/// what the notice says. Here two servers both call their account "1".
@MainActor
final class PushRoutesTests: XCTestCase {
    private let now = Date(timeIntervalSince1970: 1_800_000_000)
    private let install = PushKeys.generate()
    private let mail = #"{"@type":"StateChange","changed":{"1":{"EmailDelivery":"J1"}}}"#

    private func route(_ label: String?) -> PushRoute {
        PushRoute(PushKeys.generate(installId: install.installId), label: label)
    }

    private func check(_ app: String, server: String = "1") -> PushCheck {
        PushCheck(
            appAccountId: app, apiUrl: "https://\(app).example/api", accountId: server, inboxId: "inbox",
            authorization: "Bearer \(app)", validUntil: nil)
    }

    private func send(_ notice: String, to keys: PushKeys?) throws -> String {
        try pushed(Data(notice.utf8), to: XCTUnwrap(keys))
    }

    // MARK: - The extension

    func testAPushIsTheAccountsWhoseKeyOpensIt() throws {
        let routes = ["a": route("Home"), "b": route("Work")]
        let keyring = PushKeyring(shared: install, routes: routes)
        for id in ["a", "b"] {
            let opened = keyring.open(try send(mail, to: routes[id]?.keys(installId: install.installId)))
            XCTAssertEqual(opened?.account, id)
        }
        XCTAssertNil(keyring.open(try send(mail, to: .generate())), "a removed account's key")
    }

    /// Before the first launch after an update there are no routes, and every
    /// subscription still uses the shared key.
    func testAPushToTheSharedKeyIsNobodys() throws {
        for routes in [[:], ["a": route("Home")]] {
            let opened = PushKeyring(shared: install, routes: routes).open(try send(mail, to: install))
            XCTAssertNotNil(opened)
            XCTAssertNil(opened?.account)
        }

        let notice = PushNotice.newMail(states: ["1": "J1"])
        XCTAssertNil(PushRepeat.delivery(notice, account: nil), "replaces no banner")
        let before = ["a": InboxCheck.Seen(after: now, announced: ["m1"])]
        var seen = before
        let outcome = InboxCheck.check(
            notice, from: nil, checks: ["a": check("a")], accounts: [], seen: &seen, now: now
        ) { _ in
            XCTFail("no server is asked")
            return .failure(.init(reason: "-"))
        }
        XCTAssertEqual(outcome, .couldNotCheck("can't tell which account sent it"))
        XCTAssertEqual(seen, before)
    }

    /// A notice that also names an account shared with this one: only this
    /// one's server is asked, about its own.
    func testOnlyTheSendersServerIsAsked() {
        var asked: [String] = []
        var seen = ["1": InboxCheck.Seen(after: now, announced: []), "b": InboxCheck.Seen(after: now, announced: [])]
        let outcome = InboxCheck.check(
            .newMail(states: ["1": "J1", "shared": "J2"]), from: "a",
            checks: ["a": check("a"), "b": check("b", server: "shared")], accounts: ["a", "b"], seen: &seen, now: now
        ) { request in
            asked.append("\(request.url?.host() ?? "") \(request.value(forHTTPHeaderField: "Authorization") ?? "")")
            let answer: [String: Any] = [
                "methodResponses": [["Email/query", ["ids": []], "q"], ["Email/get", ["list": []], "g"]]
            ]
            return .success((try! JSONSerialization.data(withJSONObject: answer), 200))
        }
        XCTAssertEqual(outcome, .nothingNew)
        XCTAssertEqual(asked, ["a.example Bearer a"])
        XCTAssertEqual(Set(seen.keys), ["a", "b"], "none by a server's id")
    }

    func testNoServerIsAskedAboutAnAccountItDidntName() {
        var seen: [String: InboxCheck.Seen] = [:]
        let outcome = InboxCheck.check(
            .newMail(states: ["1": "J1"]), from: "a", checks: ["a": check("a", server: "old")], accounts: ["a"],
            seen: &seen, now: now
        ) { _ in
            XCTFail("no server is asked")
            return .failure(.init(reason: "-"))
        }
        XCTAssertEqual(outcome, .couldNotCheck("nothing shared for this account"))
    }

    func testTwoServersWithOneIdKeepTheirOwnChecks() {
        let (a, b) = (check("a"), check("b"))
        XCTAssertEqual(PushCheck.merged(previous: [:], fresh: [a, b], holding: ["a", "b"]), ["a": a, "b": b])
        XCTAssertEqual(
            PushCheck.merged(previous: ["a": a, "b": b], fresh: [b], holding: ["a", "b"]), ["a": a, "b": b],
            "a isn't connected now")
    }

    // MARK: - The app

    /// Routes kept in memory; `refuses` stands for a keychain that won't take them.
    private final class Kept: @unchecked Sendable {
        var routes: PushRoutes = [:]
        var refuses = false
        var identity: Result<PushKeys?, any Error> = .success(nil)
        var invalidated = 0

        var store: PushRouteStore {
            PushRouteStore(
                identity: { try self.identity.get() },
                read: { self.routes },
                write: { routes in
                    if self.refuses { throw CocoaError(.fileWriteUnknown) }
                    self.routes = routes
                },
                invalidate: {
                    self.routes = [:]
                    self.invalidated += 1
                })
        }
    }

    private func state(_ kept: Kept) throws -> MailState {
        let name = "push-routes-tests-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
        addTeardownBlock { defaults.removePersistentDomain(forName: name) }
        let state = MailState()
        state.pushPreferences = PushPreferences(defaults: defaults)
        state.pushRoutes = kept.store
        return state
    }

    /// After an update: the subscription an account verified was made with
    /// the shared key, so it isn't the one to keep.
    func testANewKeyReplacesTheOldSubscription() throws {
        let kept = Kept()
        let state = try state(kept)
        state.pushPreferences.verified = ["a": "s1", "away": "s2"]

        let keys = try state.pushKeysForSubscribing(["a", "b"], installId: "i")
        XCTAssertEqual(Set(keys.keys), ["a", "b"])
        XCTAssertNotEqual(keys["a"]?.p256dh, keys["b"]?.p256dh)
        XCTAssertEqual(keys["a"]?.deviceClientId, keys["b"]?.deviceClientId, "the server replaces its old one by this")
        XCTAssertEqual(state.pushPreferences.verified, ["away": "s2"])
        XCTAssertEqual(state.pushPreferences.holding, ["a", "away"], "its server still has the old one")

        state.pushPreferences.verified["a"] = "s3"
        let again = try state.pushKeysForSubscribing(["a", "b"], installId: "i")
        XCTAssertEqual(again["a"]?.p256dh, keys["a"]?.p256dh)
        XCTAssertEqual(state.pushPreferences.verified["a"], "s3", "made with this key: kept")
    }

    func testRoutesFollowTheAccountsHoldingASubscription() {
        let before = ["a": route("Home"), "away": route("Away"), "gone": route("Gone")]
        let after = before.kept(holding: ["a", "away", "new"], labels: ["a": "House"])
        XCTAssertEqual(after.mapValues(\.label), ["a": "House", "away": "Away"])
        XCTAssertEqual(after["a"]?.key, before["a"]?.key)
    }

    /// A removal that can't be written must not leave the account named, or
    /// its key and credential in use.
    func testAFailedWriteLeavesNoAccountRouted() async throws {
        let kept = Kept()
        kept.routes = ["gone": route("Gone")]
        kept.refuses = true
        let state = try state(kept)
        state.pushPreferences.choice = .on

        await state.publishPushRoutes()

        XCTAssertEqual(kept.routes, [:])
        XCTAssertGreaterThan(kept.invalidated, 0)
        guard case .failed = state.pushPhase else { return XCTFail("\(state.pushPhase)") }
        XCTAssertThrowsError(try state.pushKeysForSubscribing(["a"], installId: "i"), "no key a server could use")
    }

    func testANewCredentialGetsANewKey() async throws {
        let kept = Kept()
        kept.routes = ["a": route("Home")]
        let old = kept.routes["a"]?.key
        let state = try state(kept)
        state.pushPreferences.verified = ["a": "s1"]

        await state.newCredentialStored("a")
        XCTAssertEqual(kept.routes, [:])
        _ = try state.pushKeysForSubscribing(["a"], installId: "i")
        XCTAssertNotEqual(kept.routes["a"]?.key, old)
    }

    // MARK: - Verification codes

    /// Both servers call the new subscription "1". Neither account is
    /// connected here, so a code sent on shows as its account's failure.
    func testACodeGoesOnlyToTheServerItCameFrom() async throws {
        let codes = ["a", "b"].map { PushCode(accountId: $0, subscriptionId: "1", code: "code-\($0)") }
        for (first, second) in [(codes[0], codes[1]), (codes[1], codes[0])] {
            let state = try state(Kept())
            // The first comes before the subscribes have returned.
            await state.verifyPush(first)
            XCTAssertEqual(state.pushEarlyCodes, [first])
            XCTAssertTrue(state.pushAccounts.isEmpty)

            state.pushPreferences.record(["a": .awaitingVerification(id: "1"), "b": .awaitingVerification(id: "1")])
            XCTAssertEqual(state.pushPreferences.pending, ["a": "1", "b": "1"])
            XCTAssertEqual(state.pushPreferences.holding, ["a", "b"])
            await state.verifyPush(second)
            XCTAssertEqual(Set(state.pushAccounts.keys), [second.accountId])
            XCTAssertEqual(state.pushEarlyCodes, [first], "still its own account's")

            await state.verifyEarlyCodes()
            XCTAssertEqual(Set(state.pushAccounts.keys), ["a", "b"])
            XCTAssertEqual(state.pushEarlyCodes, [])
        }
    }

    func testACodeNobodyCanBeToldForIsDropped() throws {
        let sent = #"{"@type":"PushVerification","pushSubscriptionId":"1","verificationCode":"c"}"#
        let keyring = PushKeyring(shared: install, routes: ["a": route("Home")])
        XCTAssertNil(keyring.open(try send(sent, to: install))?.code)
        let own = keyring.open(try send(sent, to: keyring.routes["a"]?.keys(installId: install.installId)))
        XCTAssertEqual(own?.code, PushCode(accountId: "a", subscriptionId: "1", code: "c"))
    }

    // MARK: - Removing an account

    /// Keys that can't be read now may be readable later: the account's
    /// subscription, key and name would still be in use.
    func testAnUnreadableKeychainStopsARemovalUntilItRecovers() async throws {
        let kept = Kept()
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
        let kept = Kept()
        kept.identity = .failure(CocoaError(.fileReadUnknown))
        let failure = try await state(kept).removePushSubscription(accountId: "a")
        XCTAssertNil(failure)
    }
}
