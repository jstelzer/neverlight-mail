import XCTest

@testable import NeverlightMail

/// Contacts (#179) across the bridge: each contact crosses with its name and
/// address, and the rules for the entry being typed, filling one in and
/// matching come from core.
final class FfiContactsBoundaryTests: XCTestCase {
    private let unicode = "Grüße 📬 — ünïcode"

    func testContactsCross() throws {
        let list = ffi_fixture_contacts()
        XCTAssertEqual(list.contact_count(), 3)
        let ada = try XCTUnwrap(list.contact_at(0))
        XCTAssertEqual(ada.name.toString(), "Ada Lovelace")
        XCTAssertEqual(ada.email.toString(), "ada@example.com")
        XCTAssertNil(list.contact_at(3))

        let contacts = MailStore.contacts(list)
        XCTAssertEqual(contacts.map(\.name), ["Ada Lovelace", unicode, ""])
        XCTAssertEqual(
            contacts.map(\.email), ["ada@example.com", "grusse@example.com", "nameless@example.com"])
    }

    func testTypingAndCompletingAreCores() {
        let ada = Contact(name: "Lovelace, Ada", email: "ada@example.com")
        XCTAssertEqual(MailStore.typing("bob@example.com, lov"), "lov")
        XCTAssertEqual(
            MailStore.complete("bob@example.com, lov", with: ada),
            "bob@example.com, \"Lovelace, Ada\" <ada@example.com>, ")
        XCTAssertEqual(ada.recipient, "\"Lovelace, Ada\" <ada@example.com>")
        let nameless = Contact(name: "", email: "nameless@example.com")
        XCTAssertEqual(nameless.recipient, "nameless@example.com")
    }

    func testMatchingIsCores() {
        let ada = Contact(name: "Lovelace, Ada", email: "ada@example.com")
        XCTAssertTrue(ada.matches("ada"))
        XCTAssertTrue(ada.matches("LOV"))
        XCTAssertTrue(ada.matches(""))
        XCTAssertFalse(ada.matches("example"))
    }

    func testSuggestionsShowUnderTheirFieldOnly() {
        let ada = Contact(name: "Ada", email: "ada@example.com")
        let suggestions = ComposeSuggestions(field: .cc, asked: 1, shown: [ada])
        XCTAssertEqual(suggestions.under(.cc), [ada])
        XCTAssertEqual(suggestions.under(.to), [])
    }

    func testRepeatedHandoffs() {
        for _ in 0..<500 {
            _ = ffi_fixture_contacts().contact_at(1)?.name.toString()
            _ = MailStore.complete("a", with: Contact(name: unicode, email: "u@x.example"))
        }
    }
}
