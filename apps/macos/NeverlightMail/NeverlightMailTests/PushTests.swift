import CryptoKit
import XCTest

@testable import NeverlightMail

/// Push through the APNs relay (#311): decrypting what a server pushes, the
/// bridge types, and the bookkeeping kept between launches.
final class PushTests: XCTestCase {
    // RFC 8291 §5, checked against an independent decryptor.
    private let vectorPrivate = "q1dXpw3UpT5VOmu_cf_v6ih07Aems3njxI-JWgLcM94"
    private let vectorPublic =
        "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4"
    private let vectorAuth = "BTBZMqHH6r4Tts7J_aSIgg"
    private let vectorBody =
        "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN"

    private func vectorKey() throws -> P256.KeyAgreement.PrivateKey {
        try P256.KeyAgreement.PrivateKey(rawRepresentation: XCTUnwrap(Base64URL.decode(vectorPrivate)))
    }

    func testTheRFC8291VectorDecrypts() throws {
        let key = try vectorKey()
        XCTAssertEqual(Base64URL.encode(key.publicKey.x963Representation), vectorPublic)
        let plain = try WebPush.decrypt(
            XCTUnwrap(Base64URL.decode(vectorBody)), privateKey: key,
            authSecret: XCTUnwrap(Base64URL.decode(vectorAuth)))
        XCTAssertEqual(String(decoding: plain, as: UTF8.self), "When I grow up, I want to be a watermelon")
    }

    func testAChangedByteOrAnotherKeyFails() throws {
        var body = try XCTUnwrap(Base64URL.decode(vectorBody))
        body[body.count - 20] ^= 1
        let auth = try XCTUnwrap(Base64URL.decode(vectorAuth))
        XCTAssertThrowsError(try WebPush.decrypt(body, privateKey: vectorKey(), authSecret: auth))
        let original = try XCTUnwrap(Base64URL.decode(vectorBody))
        XCTAssertThrowsError(
            try WebPush.decrypt(original, privateKey: P256.KeyAgreement.PrivateKey(), authSecret: auth))
    }

    func testAShortBodyIsTruncated() {
        XCTAssertThrowsError(
            try WebPush.decrypt(
                Data(count: 30), privateKey: P256.KeyAgreement.PrivateKey(), authSecret: Data(count: 16))
        ) { error in
            XCTAssertEqual(error as? WebPush.Failure, .truncated)
        }
    }

    func testANewIdentityPublishesWhatASubscriptionSends() throws {
        let keys = PushKeys.generate()
        XCTAssertEqual(Base64URL.decode(keys.p256dh)?.count, 65)
        XCTAssertEqual(Base64URL.decode(keys.auth)?.count, 16)
        XCTAssertTrue(keys.deviceClientId.hasSuffix(keys.installId))
    }

    // MARK: - The bridge (#33)

    /// Diagnostics (#366): the server's list crosses whole, ours told apart.
    func testTheServersSubscriptionsCrossAndOursIsMarked() throws {
        let listed = MailStore.serverSubscriptions(ffi_fixture_subscription_list(), thisDevice: "neverlight-ios-1")
        XCTAssertEqual(listed.map(\.id), ["s1", "s2", "s3"])
        XCTAssertEqual(listed.map(\.whose), [.thisDevice, .anotherInstall, .anotherInstall])
        XCTAssertEqual(listed.map(\.host), ["apn.example", "relay.example:8443", ""])
        XCTAssertEqual(listed[0].expires, try Date("2026-12-25T00:00:00Z", strategy: .iso8601))
        XCTAssertNil(listed[1].expires)
        XCTAssertEqual(listed[0].types, ["EmailDelivery"])
        XCTAssertEqual(listed[1].types, ["EmailDelivery", "Mailbox"])
        XCTAssertNil(listed[2].types, "none listed: every type")
        let noKeys = MailStore.serverSubscriptions(ffi_fixture_subscription_list(), thisDevice: nil)
        XCTAssertEqual(Set(noKeys.map(\.whose)), [.anotherInstall])
        XCTAssertEqual(
            ServerSubscriptionsSection.describe(listed[2]), "Another install · everything")
        XCTAssertTrue(
            ServerSubscriptionsSection.describe(listed[0]).hasPrefix(
                "This device · via apn.example · EmailDelivery · until "))
    }

    /// #365: the credential the extension checks with crosses whole; an
    /// expiry is a date, none is none.
    func testTheAccessCrossesWithItsExpiry() throws {
        let sent = FfiPushAccess(
            api_url: RustString("https://api.example/jmap/"), account_id: RustString("u1"),
            authorization: RustString("Bearer gr\u{fc}\u{df}e"), valid_until: RustString("2026-12-23T01:00:00Z"))
        let access = MailStore.pushAccess(ffi_fixture_echo_push_access(sent))
        XCTAssertEqual(access.apiUrl, "https://api.example/jmap/")
        XCTAssertEqual(access.accountId, "u1")
        XCTAssertEqual(access.authorization, "Bearer gr\u{fc}\u{df}e")
        XCTAssertEqual(access.validUntil, try Date("2026-12-23T01:00:00Z", strategy: .iso8601))
        let forever = FfiPushAccess(
            api_url: RustString("a"), account_id: RustString("b"), authorization: RustString("c"), valid_until: nil)
        XCTAssertNil(MailStore.pushAccess(ffi_fixture_echo_push_access(forever)).validUntil)
    }

    /// #365: a reached account's check replaces its last; one not reached
    /// this time keeps its last while it holds a subscription; one that no
    /// longer does is dropped.
    func testChecksAreKeptForAccountsStillHoldingASubscription() {
        func check(_ app: String, _ server: String, _ token: String) -> PushCheck {
            PushCheck(
                appAccountId: app, apiUrl: "https://api.example/", accountId: server, inboxId: "inbox",
                authorization: "Bearer \(token)", validUntil: nil)
        }
        let previous = ["a": check("a", "u1", "old"), "b": check("b", "u2", "old"), "c": check("c", "u3", "old")]
        let merged = PushCheck.merged(previous: previous, fresh: [check("a", "u1", "new")], holding: ["a", "b"])
        XCTAssertEqual(merged, ["a": check("a", "u1", "new"), "b": check("b", "u2", "old")])
        XCTAssertEqual(PushCheck.merged(previous: previous, fresh: [], holding: []), [:], "push off: none")
    }

    func testASubscriptionCrossesInBothStates() {
        XCTAssertEqual(MailStore.pushState(ffi_fixture_subscribed(.Verified)), .subscribed(id: "sub-1"))
        XCTAssertEqual(
            MailStore.pushState(ffi_fixture_subscribed(.AwaitsVerification)), .awaitingVerification(id: "sub-1"))
    }

    func testAPushTargetCrossesBothWays() {
        let echoed = ffi_fixture_echo_push_target(
            FfiPushTarget(
                device_client_id: RustString("neverlight-ios-1"),
                url: RustString("https://apn.example/p/é"),
                p256dh: RustString("BPUB"),
                auth: RustString("AUTH")
            ))
        XCTAssertEqual(echoed.device_client_id.toString(), "neverlight-ios-1")
        XCTAssertEqual(echoed.url.toString(), "https://apn.example/p/é")
        XCTAssertEqual(echoed.p256dh.toString(), "BPUB")
        XCTAssertEqual(echoed.auth.toString(), "AUTH")
        XCTAssertEqual(ffi_fixture_echo_unsubscribed(FfiUnsubscribed(destroyed: 7)).destroyed, 7)
    }

    // MARK: - Bookkeeping

    private func preferences() throws -> PushPreferences {
        let name = "push-tests-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
        addTeardownBlock { defaults.removePersistentDomain(forName: name) }
        return PushPreferences(defaults: defaults)
    }

    func testOffUntilTurnedOn() throws {
        let prefs = try preferences()
        XCTAssertEqual(prefs.choice, .off)
        prefs.choice = .on
        XCTAssertEqual(prefs.choice, .on)
    }

    func testAnEndpointIsReusedOnlyForItsToken() throws {
        let prefs = try preferences()
        prefs.remember(endpoint: "https://apn.example/p/a", for: Data([1, 2]))
        XCTAssertEqual(prefs.endpoint(for: Data([1, 2])), "https://apn.example/p/a")
        XCTAssertNil(prefs.endpoint(for: Data([3])))
    }

    func testHoldingIsVerifiedAndPendingUntilForgotten() throws {
        let prefs = try preferences()
        prefs.verified = ["a": "s1"]
        prefs.pending = ["b": "s2", "a": "s3"]
        XCTAssertEqual(prefs.holding, ["a", "b"])
        prefs.forget(accountId: "a")
        XCTAssertEqual(prefs.holding, ["b"])
        XCTAssertEqual(prefs.pending, ["b": "s2"])
    }

    func testOnlyVerifiedAccountsArePushedAndOnlyWhileOn() throws {
        let prefs = try preferences()
        prefs.verified = ["a": "s1"]
        prefs.pending = ["b": "s2"]
        XCTAssertEqual(prefs.pushedAccounts, [], "off")
        prefs.choice = .on
        XCTAssertEqual(prefs.pushedAccounts, ["a"], "b's server pushes nothing until it's verified")
    }

    // MARK: - No duplicate banners

    private func inbox(_ account: String, unread: UInt32) -> FolderInfo {
        FolderInfo(
            name: "Inbox", path: "Inbox", unreadCount: unread, totalCount: 10, mailboxId: "in-\(account)",
            accountId: account, role: "inbox", sortOrder: 0)
    }

    /// A pushed account's new mail has the push's banner: the refresh's
    /// leaves it out, but its unread still counts toward the badge.
    func testThePushedAccountsNewMailIsLeftToThePush() {
        let folders = ["a": [inbox("a", unread: 5)], "b": [inbox("b", unread: 3)]]
        let baseline = ["in-a-a": 2, "in-b-b": 1] as [String: UInt32]
        let all = MailStore.unreadDelta(folders: folders, baseline: baseline, skipping: [])
        XCTAssertEqual([all.totalNew, all.inboxNew], [5, 5])
        let notPushed = MailStore.unreadDelta(folders: folders, baseline: baseline, skipping: ["a"])
        XCTAssertEqual([notPushed.totalNew, notPushed.inboxNew], [2, 2])
        XCTAssertEqual(notPushed.totalInboxUnread, 8)
        let none = MailStore.unreadDelta(folders: folders, baseline: baseline, skipping: ["a", "b"])
        XCTAssertEqual(none.totalNew, 0)
    }

    /// A reset leaves accounts it couldn't reach as holding a subscription,
    /// so turning off or subscribing again still reaches them.
    func testAResetsLeftoverAccountsAreHeldUntilTold() throws {
        let prefs = try preferences()
        prefs.leftover = ["c"]
        XCTAssertEqual(prefs.holding, ["c"])
        XCTAssertEqual(prefs.pushedAccounts, [], "a leftover subscription announces nothing")
        prefs.forget(accountId: "c")
        XCTAssertEqual(prefs.holding, [])
        prefs.leftover = ["c"]
        prefs.clear()
        XCTAssertEqual(prefs.leftover, [])
    }

    /// The new identity after a reset: new keys, the same install id, so a
    /// server's old subscription under it is replaced by the next subscribe.
    /// A subscribe pass reaches only connected accounts. One that held a
    /// subscription and wasn't reached, or failed, still holds it on its
    /// server: turning off must still tell that server.
    func testAnAccountTheSubscribeDidntReachStillHoldsItsSubscription() throws {
        let prefs = try preferences()
        prefs.record(["a": .subscribed(id: "s-a"), "b": .awaitingVerification(id: "s-b")])
        XCTAssertEqual(prefs.holding, ["a", "b"])

        // Next connect: "a" isn't connected, "b" failed, "c" is new.
        prefs.record(["b": .failed("server unreachable"), "c": .subscribed(id: "s-c")])
        XCTAssertEqual(prefs.holding, ["a", "b", "c"], "a and b still hold subscriptions on their servers")
        XCTAssertEqual(prefs.pushedAccounts, [], "push is off in this test")
        XCTAssertEqual(prefs.verified, ["c": "s-c"], "only a subscription this pass saw is announced by push")

        // "a" connects again and subscribes: it's verified, no longer left over.
        prefs.record(["a": .subscribed(id: "s-a2"), "b": .failed("still"), "c": .subscribed(id: "s-c")])
        XCTAssertEqual(prefs.holding, ["a", "b", "c"])
        XCTAssertEqual(prefs.leftover, ["b"])
    }

    func testAResetIdentityKeepsTheInstallId() {
        let old = PushKeys.generate()
        let new = PushKeys.generate(installId: old.installId)
        XCTAssertEqual(new.deviceClientId, old.deviceClientId)
        XCTAssertNotEqual(new.p256dh, old.p256dh)
        XCTAssertNotEqual(new.auth, old.auth)
    }

    /// v0.9.2 kept them by the subscription's id; one of an account's two is
    /// enough to know it holds one.
    func testWaitingSubscriptionsFromAnOlderVersionKeepTheirAccountsHeld() throws {
        let name = "push-tests-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
        addTeardownBlock { defaults.removePersistentDomain(forName: name) }
        defaults.set(["s1": "a", "s2": "a", "s3": "b"], forKey: "push.pending")
        let prefs = PushPreferences(defaults: defaults)
        XCTAssertEqual(prefs.holding, ["a", "b"])
        prefs.supersede(accountId: "a")
        XCTAssertEqual(prefs.pending, ["b": "s3"])
        XCTAssertEqual(prefs.holding, ["a", "b"])
    }

    func testClearingKeepsTheChoice() throws {
        let prefs = try preferences()
        prefs.choice = .on
        prefs.verified = ["acct": "s1"]
        prefs.pending = ["acct": "s2"]
        prefs.remember(endpoint: "https://apn.example/p/a", for: Data([1]))
        prefs.clear()
        XCTAssertEqual(prefs.choice, .on)
        XCTAssertEqual(prefs.verified, [:])
        XCTAssertEqual(prefs.pending, [:])
        XCTAssertNil(prefs.endpoint(for: Data([1])))
    }
}

/// A subscription belongs to the credential that made it (#366): a save
/// that signs in with another one removes it first.
final class PushCredentialTests: XCTestCase {
    private let saved = AccountSettings(
        id: "acct", label: "Work", jmapUrl: "https://mail.example/jmap", username: "me",
        emailAddresses: "me@example.com", auth: .token, historySync: .off)

    func testANewTokenOrAnotherServerReplacesTheCredential() {
        var other = saved
        XCTAssertEqual(MailState.credentialChange(from: saved, to: other, token: "new-token"), .replaced)
        other.jmapUrl = "https://other.example/jmap"
        XCTAssertEqual(MailState.credentialChange(from: saved, to: other, token: ""), .replaced)
        other = saved
        other.username = "someone-else"
        XCTAssertEqual(MailState.credentialChange(from: saved, to: other, token: ""), .replaced)
    }

    func testALabelOrAddressEditKeepsIt() {
        var edited = saved
        edited.label = "Personal"
        edited.emailAddresses = "me@example.com, alias@example.com"
        edited.historySync = .on(maxPerMailbox: 100)
        XCTAssertEqual(MailState.credentialChange(from: saved, to: edited, token: ""), .kept)
        XCTAssertEqual(MailState.credentialChange(from: nil, to: edited, token: "t"), .kept, "nothing saved yet")
    }

    func testAnOldSubscriptionLeftBehindSaysWhatToDo() {
        let text = MailState.oldSubscriptionLeft("not connected")
        XCTAssertTrue(text.contains("not connected"))
        XCTAssertTrue(text.contains("revoke the old sign-in"))
    }
}

/// A server pushes its code as soon as it makes the subscription, which
/// can be before the call that made it returns the id (#311).
@MainActor
final class PushVerificationOrderTests: XCTestCase {
    /// Turning push off waits for a subscribe under way, so it destroys
    /// what that subscribe made instead of racing it.
    func testPushStepsRunInOrder() async {
        let state = MailState()
        var order: [String] = []
        async let first: Void = state.inPushLane {
            try? await Task.sleep(for: .milliseconds(100))
            order.append("subscribe")
        }
        try? await Task.sleep(for: .milliseconds(10))
        await state.inPushLane { order.append("unsubscribe") }
        await first
        XCTAssertEqual(order, ["subscribe", "unsubscribe"])
    }

    func testACodeBeforeItsSubscriptionIsKept() async {
        let state = MailState()
        let code = PushCode(accountId: "a", subscriptionId: "sub-early", code: "1234")
        await state.verifyPush(code)
        XCTAssertEqual(state.pushEarlyCodes, [code])
    }
}
