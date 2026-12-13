import XCTest

@testable import NeverlightMail

/// Masked Email (#177) across the bridge: each address crosses with its
/// state and what to call it, states go both ways, and a message's
/// recipients come back parsed by core.
final class FfiMaskedEmailBoundaryTests: XCTestCase {
    private let unicode = "Grüße 📬 — ünïcode"

    func testMaskedAddressesCross() throws {
        let list = ffi_fixture_masked_emails()
        XCTAssertEqual(list.masked_count(), 4)
        let shop = try XCTUnwrap(list.masked_at(0))
        XCTAssertEqual(shop.id.toString(), "shop")
        XCTAssertEqual(shop.email.toString(), "shop@fastmail.example")
        XCTAssertEqual(shop.site?.toString(), "shop.example")
        XCTAssertEqual(shop.description.toString(), unicode)
        guard case .Enabled = shop.state else { return XCTFail("shop isn't Enabled") }
        XCTAssertNil(list.masked_at(4))

        let addresses = MailStore.maskedAddresses(list)
        XCTAssertEqual(addresses.map(\.id), ["shop", "note", "bare", "new"])
        XCTAssertEqual(addresses.map(\.state), [.enabled, .disabled, .deleted, .pending])
        // No site: the note names it; neither: nil.
        XCTAssertEqual(addresses.map(\.site), ["shop.example", unicode, nil, "new.example"])
    }

    func testStatesGoBothWays() {
        for state in [MaskedAddressState.pending, .enabled, .disabled, .deleted] {
            XCTAssertEqual(MailStore.maskedState(MailStore.ffiState(state)), state)
        }
    }

    func testRecipientsComeFromCore() {
        let recipients = ffi_recipients(
            RustString("Shop <A@x.example>, b@x.example"), RustString("\(unicode) <c@x.example>"))
        XCTAssertEqual(recipients.map { $0.as_str().toString() }, ["A@x.example", "b@x.example", "c@x.example"])
    }

    func testTheSheetListsTheHighlightedAddressFirstThenWhatStillGetsMail() {
        let list = MailStore.maskedAddresses(ffi_fixture_masked_emails())
        XCTAssertEqual(MaskedEmailView.ordered(list, first: nil).map(\.id), ["new", "shop", "note", "bare"])
        XCTAssertEqual(MaskedEmailView.ordered(list, first: "bare").map(\.id), ["bare", "new", "shop", "note"])
    }

    func testRepeatedHandoffs() {
        for _ in 0..<500 {
            _ = ffi_fixture_masked_emails().masked_at(0)?.site?.toString()
            _ = ffi_recipients(RustString("a@x.example"), RustString("")).count
        }
    }
}
