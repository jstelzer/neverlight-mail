import XCTest

@testable import NeverlightMail

/// Trusted senders (#215): core's list and decision across the bridge, each
/// account's list kept per device.
@MainActor
final class TrustedSendersTests: XCTestCase {
    private func preferences() throws -> TrustPreferences {
        let name = "TrustedSendersTests.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
        addTeardownBlock { defaults.removePersistentDomain(forName: name) }
        return TrustPreferences(defaults: defaults)
    }

    private func state() throws -> MailState {
        let state = MailState()
        state.trustPreferences = try preferences()
        return state
    }

    private func message(from: String, account: String = "a") -> MessageInfo {
        MessageInfo(
            id: "\(account)-M1", emailId: "M1", subject: "Sale", from: from,
            to: "me@example.com", date: "", isRead: true, isStarred: false, hasAttachments: false,
            messageCount: 1, unreadCount: 0, participants: "a", timestamp: 0, mailboxId: "inbox",
            accountId: account, threadId: "M1", messageId: nil, inReplyTo: nil)
    }

    func testLevelsCrossTheBridge() {
        for trust in SenderTrust.allCases {
            XCTAssertEqual(SenderTrust(trust.ffi), trust)
        }
    }

    func testATrustIsKeptPerAccountAndMatchesTheExactAddress() throws {
        let state = try state()
        let shop = message(from: "Shop <News@Shop.Example>")
        XCTAssertEqual(state.senderTrust(for: shop), .none)
        XCTAssertEqual(state.senderAddress(of: shop), "news@shop.example")

        state.setTrust(.originalAndRemote, for: "news@shop.example", accountId: "a")
        XCTAssertEqual(state.senderTrust(for: shop), .originalAndRemote)
        XCTAssertEqual(state.senderTrust(for: message(from: "other@shop.example")), .none)
        XCTAssertEqual(state.senderTrust(for: message(from: "news@shop.example", account: "b")), .none)
        XCTAssertEqual(state.trustedAddresses("a"), ["news@shop.example"])
        // Kept: a new state on the same store reads it back.
        let again = MailState()
        again.trustPreferences = state.trustPreferences
        XCTAssertEqual(again.senderTrust(for: shop), .originalAndRemote)

        state.setTrust(.none, for: "news@shop.example", accountId: "a")
        XCTAssertEqual(state.senderTrust(for: shop), .none)
        XCTAssertTrue(state.trustedAddresses("a").isEmpty)
    }

    func testAnUntrustedSendersMessageFetchesNothing() throws {
        let state = try state()
        state.requestInlineOriginal(message(from: "news@shop.example"))
        XCTAssertNil(state.inlineOriginal(for: message(from: "news@shop.example")))
    }

    func testCoreDecidesOnTheFetchedOriginal() {
        let original = ffi_fixture_original_from_shop()
        let list = ffi_trust_set("", "news@shop.example", .Original).toString()
        guard case .ShowOriginal = original.trust_decision(list) else {
            return XCTFail("a pass for the From's domain shows the original")
        }
        let remote = ffi_trust_set(list, "news@shop.example", .OriginalAndRemote).toString()
        guard case .ShowWithRemote = original.trust_decision(remote) else {
            return XCTFail("at the remote level, with remote content")
        }
        guard case .NotTrusted = original.trust_decision("") else {
            return XCTFail("an empty list trusts no one")
        }
    }

    func testTheTextIsTheReadersChoiceWhileOpen() throws {
        let state = try state()
        let shop = message(from: "news@shop.example")
        state.showAsText(shop)
        guard case .asText = state.inlineOriginal(for: shop) else {
            return XCTFail("shown as text")
        }
        // A trust change decides again: the choice was for this opening only.
        state.setTrust(.original, for: "news@shop.example", accountId: "a")
        XCTAssertNil(state.inlineOriginal(for: shop))
    }

    func testALoadStartedUnderAnEarlierTrustDoesntLand() async throws {
        let state = try state()
        let shop = message(from: "news@shop.example")
        state.conversation = [ConversationEntry(id: "M1", message: shop, body: nil, isSent: false, loaded: true)]
        state.setTrust(.originalAndRemote, for: "news@shop.example", accountId: "a")
        state.inlineOriginals = [:]
        let (gate, release) = AsyncStream<Void>.makeStream()
        let early = state.requestInlineOriginal(shop) { _ in
            for await _ in gate { break }
            return .asked("decided under the earlier trust")
        }
        // Lowered meanwhile: a new load starts (here it fails: no session).
        state.setTrust(.original, for: "news@shop.example", accountId: "a")
        release.yield()
        await early?.value
        if case .asked(let why) = state.inlineOriginal(for: shop) {
            XCTFail("the earlier load landed: \(why)")
        }
    }
}
