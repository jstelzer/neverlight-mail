import XCTest

@testable import NeverlightMail

/// Whose a push is when two servers use the same account id: a notice says
/// only that id.
final class PushedAccountsTests: XCTestCase {
    private let now = Date(timeIntervalSince1970: 1_800_000_000)
    private let notice = PushNotice.newMail(states: ["1": "J1"])

    private func pushed(_ ids: [String: String?]) -> PushedAccounts {
        PushedAccounts(byId: ids.mapValues { PushedAccount(serverId: $0, label: "label") })
    }

    private func check(_ app: String, server: String = "1") -> PushCheck {
        PushCheck(
            appAccountId: app, apiUrl: "https://\(app).example/api", accountId: server, inboxId: "inbox",
            authorization: "Bearer \(app)", validUntil: nil)
    }

    func testTwoServersWithOneIdKeepTheirOwnChecks() {
        let (a, b) = (check("a"), check("b"))
        for fresh in [[a, b], [b, a]] {
            XCTAssertEqual(PushCheck.merged(previous: [:], fresh: fresh, holding: ["a", "b"]), ["a": a, "b": b])
        }
        XCTAssertEqual(
            PushCheck.merged(previous: ["a": a, "b": b], fresh: [b], holding: ["a", "b"]), ["a": a, "b": b],
            "a isn't connected now")
    }

    func testANoticeEitherCouldHaveSentIsNobodys() {
        let accounts = pushed(["a": "1", "b": "1"])
        XCTAssertEqual(accounts.source("1"), .unclear)

        let banner = PushBanner(notice, accounts: accounts)
        XCTAssertEqual([banner.title, banner.thread], ["Neverlight Mail", "new-mail"])
        XCTAssertNil(PushRepeat.delivery(notice, accounts: accounts), "replaces no banner")

        let before = ["a": InboxCheck.Seen(after: now, announced: ["m1"])]
        var seen = before
        let outcomes = InboxCheck.each(
            notice, of: accounts, checks: ["a": check("a"), "b": check("b")], seen: &seen, now: now
        ) { _ in
            XCTFail("no server is asked")
            return .failure(.init(reason: "-"))
        }
        XCTAssertEqual(outcomes.map(\.outcome), [.couldNotCheck("more than one account could have sent it")])
        XCTAssertEqual(seen, before)
    }

    /// The same delivery state on both: each is its own delivery.
    func testANoticeOnlyOneCouldHaveSentAsksOnlyItsServer() {
        let accounts = pushed(["a": "1", "b": "2"])
        var asked: [String] = []
        var seen = ["1": InboxCheck.Seen(after: now, announced: []), "b": InboxCheck.Seen(after: now, announced: [])]
        let outcomes = InboxCheck.each(
            notice, of: accounts, checks: ["a": check("a"), "b": check("b", server: "2")], seen: &seen, now: now
        ) { request in
            asked.append(
                "\(request.url?.host() ?? "") \(request.value(forHTTPHeaderField: "Authorization") ?? "")")
            let answer: [String: Any] = ["methodResponses": [["Email/query", ["ids": []], "q"], ["Email/get", ["list": []], "g"]]]
            return .success((try! JSONSerialization.data(withJSONObject: answer), 200))
        }
        XCTAssertEqual(outcomes.map(\.outcome), [.nothingNew])
        XCTAssertEqual(asked, ["a.example Bearer a"])
        XCTAssertEqual(Set(seen.keys), ["a", "b"], "none by a server's id")
        XCTAssertEqual(PushRepeat.delivery(notice, accounts: accounts), "a@J1")
        XCTAssertEqual(PushRepeat.delivery(.newMail(states: ["2": "J1"]), accounts: accounts), "b@J1")
    }

    func testAnAccountNotConnectedStillCounts() {
        let before = pushed(["a": "1", "b": "1", "gone": "7"])
        let after = PushedAccounts.merged(
            previous: before, holding: ["a", "b"], serverIds: ["b": "1"], labels: ["b": "Work"])
        XCTAssertEqual(after.source("1"), .unclear)
        XCTAssertEqual(after.byId["b"]?.label, "Work")
        XCTAssertEqual(after.byId["a"]?.label, "label", "as last known")
        XCTAssertNil(after.byId["gone"])

        // Its server's id was never learned: it could be any.
        let unknown = PushedAccounts.merged(
            previous: pushed([:]), holding: ["a", "b"], serverIds: ["b": "1"], labels: [:])
        XCTAssertEqual(unknown.source("1"), .unclear)
        XCTAssertEqual(pushed(["b": "1"]).source("9"), .unknown)
    }

    /// A check shared before the account's id on its server changed.
    func testAStaleCheckIsntUsed() {
        var seen: [String: InboxCheck.Seen] = [:]
        let outcomes = InboxCheck.each(
            notice, of: pushed(["a": "1"]), checks: ["a": check("a", server: "old")], seen: &seen, now: now
        ) { _ in
            XCTFail("no server is asked")
            return .failure(.init(reason: "-"))
        }
        XCTAssertEqual(outcomes.map(\.outcome), [.couldNotCheck("nothing shared for this account")])
    }

    /// After an update, pushes come before the app is opened.
    func testWhatAnOlderVersionSharedStillNamesTheAccount() throws {
        let old = try JSONEncoder().encode(["1": "Personal"])
        let accounts = PushKeychain.pushedAccounts(old, checks: ["a": check("a")])
        XCTAssertEqual(accounts, PushedAccounts(byId: ["a": PushedAccount(serverId: "1", label: "Personal")]))
        let new = try JSONEncoder().encode(accounts.byId)
        XCTAssertEqual(PushKeychain.pushedAccounts(new, checks: [:]), accounts)
    }
}
