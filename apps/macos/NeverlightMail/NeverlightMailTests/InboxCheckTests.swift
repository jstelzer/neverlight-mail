import XCTest

@testable import NeverlightMail

/// The notification extension's check (#365): loud only for new, unread
/// Inbox mail; silent for mail filed elsewhere and for a check that couldn't
/// be made.
final class InboxCheckTests: XCTestCase {
    private let now = Date(timeIntervalSince1970: 1_800_000_000)

    private func check(validUntil: Date? = nil, apiUrl: String = "https://api.example/jmap/") -> PushCheck {
        PushCheck(
            appAccountId: "app-1", apiUrl: apiUrl, accountId: "u1", inboxId: "inbox-1",
            authorization: "Bearer t", validUntil: validUntil)
    }

    private func answer(_ emails: [(String, Date)]) -> Data {
        let list = emails.map { ["id": $0.0, "receivedAt": $0.1.formatted(.iso8601)] }
        let body: [String: Any] = [
            "methodResponses": [
                ["Email/query", ["ids": emails.map(\.0)], "q"],
                ["Email/get", ["list": list], "g"],
            ]
        ]
        return try! JSONSerialization.data(withJSONObject: body)
    }

    func testNewUnreadInboxMailSoundsAndIsRemembered() throws {
        var sent: URLRequest?
        let (outcome, seen) = InboxCheck.run(check(), seen: nil, now: now) { request in
            sent = request
            return .success((self.answer([("m1", self.now - 5)]), 200))
        }
        XCTAssertEqual(outcome, .newInboxMail(1))
        XCTAssertEqual(outcome.level(.silent), .active)
        XCTAssertEqual(seen, InboxCheck.Seen(after: now - 5, announced: ["m1"]))

        let request = try XCTUnwrap(sent)
        XCTAssertEqual(request.url?.absoluteString, "https://api.example/jmap/")
        XCTAssertEqual(request.value(forHTTPHeaderField: "Authorization"), "Bearer t")
        let body = try XCTUnwrap(
            JSONSerialization.jsonObject(with: XCTUnwrap(request.httpBody)) as? [String: Any])
        let calls = try XCTUnwrap(body["methodCalls"] as? [[Any]])
        let query = try XCTUnwrap(calls[0][1] as? [String: Any])
        let filter = try XCTUnwrap(query["filter"] as? [String: Any])
        XCTAssertEqual(query["accountId"] as? String, "u1")
        XCTAssertEqual(filter["inMailbox"] as? String, "inbox-1")
        XCTAssertEqual(filter["notKeyword"] as? String, "$seen")
        XCTAssertEqual(filter["after"] as? String, (now - InboxCheck.firstLook).formatted(.iso8601))
    }

    func testNothingNewInTheInboxIsSilent() {
        let (outcome, seen) = InboxCheck.run(check(), seen: nil, now: now) { _ in .success((self.answer([]), 200)) }
        XCTAssertEqual(outcome, .nothingNew)
        XCTAssertEqual(outcome.level(.silent), .passive)
        XCTAssertEqual(seen?.announced, [])
    }

    func testMailAlreadyAnnouncedIsntNewAgain() {
        let before = InboxCheck.Seen(after: now - 30, announced: ["m1"])
        var sentAfter: String?
        let (outcome, seen) = InboxCheck.run(check(), seen: before, now: now) { request in
            let body = try? JSONSerialization.jsonObject(with: request.httpBody ?? Data()) as? [String: Any]
            let query = ((body?["methodCalls"] as? [[Any]])?[0][1]) as? [String: Any]
            sentAfter = (query?["filter"] as? [String: Any])?["after"] as? String
            return .success((self.answer([("m1", self.now - 30), ("m2", self.now - 2)]), 200))
        }
        XCTAssertEqual(sentAfter, (now - 30 - InboxCheck.slack).formatted(.iso8601), "looks back a little")
        XCTAssertEqual(outcome, .newInboxMail(1))
        XCTAssertEqual(seen, InboxCheck.Seen(after: now - 2, announced: ["m1", "m2"]))
    }

    func testOnlyTheLastAnnouncedAreRemembered() {
        let many = (0..<InboxCheck.remembered).map { "old\($0)" }
        let (_, seen) = InboxCheck.decide(
            [InboxCheck.Found(id: "new", receivedAt: now)], seen: .init(after: now - 60, announced: many), now: now)
        XCTAssertEqual(seen.announced.count, InboxCheck.remembered)
        XCTAssertEqual(seen.announced.last, "new")
        XCTAssertFalse(seen.announced.contains("old0"))
    }

    /// Each way a check can't be made is silent and remembers nothing.
    func testACheckThatCantBeMadeIsSilentAndKeepsNothing() {
        let never: InboxCheck.Fetch = { _ in
            XCTFail("no request")
            return .failure(.init(reason: "-"))
        }
        let cases: [(PushCheck?, InboxCheck.Fetch, String)] = [
            (nil, never, "nothing shared for this account"),
            (check(validUntil: now - 1), never, "the access token expired"),
            (check(apiUrl: "http://api.example/jmap/"), never, "not an https server"),
            (check(), { _ in .failure(.init(reason: "offline")) }, "offline"),
            (check(), { _ in .success((Data(), 401)) }, "HTTP 401"),
            (check(), { _ in .success((Data("nope".utf8), 200)) }, "an unreadable answer"),
            (
                check(),
                { _ in
                    .success(
                        (
                            try! JSONSerialization.data(withJSONObject: [
                                "methodResponses": [["error", ["type": "accountNotFound"], "q"]]
                            ]), 200
                        ))
                }, "the server refused it (accountNotFound)"
            ),
        ]
        for (shared, fetch, reason) in cases {
            let (outcome, seen) = InboxCheck.run(shared, seen: nil, now: now, fetch: fetch)
            XCTAssertEqual(outcome, .couldNotCheck(reason))
            XCTAssertEqual(outcome.level(.silent), .passive)
            XCTAssertNil(seen)
        }
    }

    /// The user's choice decides only a check that couldn't be made; it's
    /// silent until they choose, and kept by name.
    func testTheChoiceDecidesOnlyAFailedCheck() throws {
        XCTAssertEqual(InboxCheck.Outcome.couldNotCheck("x").level(.silent), .passive)
        XCTAssertEqual(InboxCheck.Outcome.couldNotCheck("x").level(.sound), .active)
        XCTAssertEqual(InboxCheck.Outcome.nothingNew.level(.sound), .passive, "filed mail stays silent")
        XCTAssertEqual(InboxCheck.Outcome.newInboxMail(1).level(.silent), .active)

        let suite = "InboxCheckTests.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let preferences = PushPreferences(defaults: defaults)
        XCTAssertEqual(preferences.whenUnchecked, .silent)
        preferences.whenUnchecked = .sound
        preferences.clear()
        XCTAssertEqual(PushPreferences(defaults: defaults).whenUnchecked, .sound, "a reset keeps it")
    }

    func testATokenStillValidIsUsed() {
        let (outcome, _) = InboxCheck.run(check(validUntil: now + 60), seen: nil, now: now) { _ in
            .success((self.answer([("m1", self.now)]), 200))
        }
        XCTAssertEqual(outcome, .newInboxMail(1))
    }

    func testSeveralAccountsSoundIfAnyHasNewInboxMail() {
        XCTAssertEqual(InboxCheck.combined([.nothingNew, .newInboxMail(2), .couldNotCheck("x")]), .newInboxMail(2))
        XCTAssertEqual(InboxCheck.combined([.nothingNew, .couldNotCheck("x")]), .couldNotCheck("x"))
        XCTAssertEqual(InboxCheck.combined([.nothingNew, .nothingNew]), .nothingNew)
    }
}
