import XCTest

@testable import NeverlightMail

/// Push across the bridge (#253, #254): a wait's change crosses with its
/// account, kind, count and message, and becomes the news the idle loop
/// acts on. The waiting itself is tested in Rust (`bridge/push_tests.rs`).
final class FfiPushBoundaryTests: XCTestCase {
    func testAPushChangeCrosses() throws {
        let change = ffi_fixture_push_change()
        XCTAssertEqual(change.account_id.toString(), "acct")
        XCTAssertEqual(change.types.toString(), "Email,Mailbox")
        XCTAssertEqual(change.count, 3)
        XCTAssertEqual(change.message.toString(), "refused")
        guard case .Reconnect = change.kind else { return XCTFail("the fixture isn't Reconnect") }

        let news = try XCTUnwrap(MailStore.pushNews(change, from: ffi_push_waiter()))
        XCTAssertEqual(news.accountId, "acct")
        XCTAssertEqual(news.count, 3)
        XCTAssertEqual(news.kind, .reconnect(message: "refused"))
        // A waiter without that account ignores it.
        news.handled()
    }

    func testNothingIsNoNews() {
        var change = ffi_fixture_push_change()
        change.kind = .Nothing
        XCTAssertNil(MailStore.pushNews(change, from: ffi_push_waiter()))
        change.kind = .Changed
        XCTAssertEqual(MailStore.pushNews(change, from: ffi_push_waiter())?.kind, .changed(types: "Email,Mailbox"))
        change.kind = .Poll
        XCTAssertEqual(MailStore.pushNews(change, from: ffi_push_waiter())?.kind, .poll(message: "refused"))
    }
}
