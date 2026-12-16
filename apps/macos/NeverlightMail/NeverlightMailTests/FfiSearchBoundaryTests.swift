import XCTest

@testable import NeverlightMail

/// Search (#222) across the bridge: core's merged rows, their snippets with
/// what matched, where the servers stand and what failed.
final class FfiSearchBoundaryTests: XCTestCase {
    private let unicode = "Grüße 📬 — ünïcode"

    func testRowsAreCoresMerge() throws {
        let search = ffi_fixture_search()
        let projection = MailStore.searchProjection(search, labels: ["other": "Other"], searchedFrom: "acct")
        XCTAssertEqual(projection.messages.map(\.emailId), ["e3", "e2", "e1"])
        let first = try XCTUnwrap(projection.snippets[projection.messages[0].id])
        XCTAssertEqual(first.subject.map { String($0.characters) }, "the \(unicode)")
        XCTAssertEqual(first.preview.map { String($0.characters) }, "key")
        XCTAssertNil(first.account, "the account searched from carries no label")
        let cached = try XCTUnwrap(projection.snippets[projection.messages[1].id])
        XCTAssertNil(cached.subject)
        XCTAssertNil(cached.preview)
    }

    func testMatchesAreBold() throws {
        let projection = MailStore.searchProjection(ffi_fixture_search(), labels: [:], searchedFrom: "acct")
        let subject = try XCTUnwrap(projection.snippets[projection.messages[0].id]?.subject)
        let bold = subject.runs.filter {
            $0[AttributeScopes.FoundationAttributes.InlinePresentationIntentAttribute.self] == .stronglyEmphasized
        }
        XCTAssertEqual(bold.map { String(subject[$0.range].characters) }, [unicode])
    }

    func testServersStateFailuresAndMore() throws {
        let search = ffi_fixture_search()
        let projection = MailStore.searchProjection(search, labels: [:], searchedFrom: "acct")
        guard case .Answered = projection.state else { return XCTFail("answered") }
        XCTAssertEqual(projection.failures.map(\.account), ["other"])
        guard case .PromptCredentials = try XCTUnwrap(projection.failures.first).response else {
            return XCTFail("a rejected credential asks to sign in")
        }
        XCTAssertTrue(projection.more)
        XCTAssertEqual(projection.suggestion, "keys")
        XCTAssertEqual(MailStore.searchMoreAccounts(search), ["acct"])
    }

    func testCoverageUntilAServerAnswers() throws {
        let some = try XCTUnwrap(MailStore.searchCoverage(.NotAsked, rows: 3))
        XCTAssertTrue(some.contains("this device") && some.contains("opened"), some)
        XCTAssertTrue(some.contains("search the server"), some)
        let none = try XCTUnwrap(MailStore.searchCoverage(.NotAsked, rows: 0))
        XCTAssertTrue(none.hasPrefix("No matches on this device"), none)
        XCTAssertEqual(MailStore.searchCoverage(.Asking, rows: 2), "Searching the server…")
        XCTAssertNil(MailStore.searchCoverage(.Answered, rows: 0))
    }
}
