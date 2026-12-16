import XCTest

@testable import NeverlightMail

/// Masked Email (#177) across the bridge: each address crosses with its
/// state and what to call it, states go both ways, and a message's
/// recipients come back parsed by core. An edit (#250): what it starts
/// from, and what an address is for after one.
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

    func testAnAddressCrossesWithWhatAnEditStartsFrom() throws {
        let addresses = MailStore.maskedAddresses(ffi_fixture_masked_emails())
        XCTAssertEqual(addresses.map(\.typedSite), ["shop.example", "", "", "new.example"])
        XCTAssertEqual(addresses.map(\.note), [unicode, unicode, "", ""])
    }

    func testAnEditsPurposeCrossesAndReplacesOnlyTheSiteAndNote() throws {
        let purpose = MailStore.maskedPurpose(ffi_fixture_masked_purpose())
        XCTAssertEqual(
            purpose,
            MaskedPurpose(
                site: "intranet.example:8080", typedSite: "http://intranet.example:8080", note: unicode))

        let shop = try XCTUnwrap(MailStore.maskedAddresses(ffi_fixture_masked_emails()).first)
        let edited = shop.with(purpose)
        XCTAssertEqual(
            [edited.site, edited.typedSite, edited.note],
            ["intranet.example:8080", "http://intranet.example:8080", unicode])
        XCTAssertEqual([edited.id, edited.email], [shop.id, shop.email])
        XCTAssertEqual(edited.state, shop.state)
    }

    @MainActor
    func testAnEditStartsFromTheAddressAndAFailedSaveKeepsWhatWasTyped() async throws {
        let state = MailState()
        let shop = try XCTUnwrap(MailStore.maskedAddresses(ffi_fixture_masked_emails()).first)
        state.maskedByAccount["a"] = .known([shop])
        state.openMaskedEmails("a")

        state.startMaskedEdit(shop)
        XCTAssertEqual(state.maskedEmailSheet?.editing, MaskedEdit(id: "shop", site: "shop.example", note: unicode))

        state.maskedEmailSheet?.editing?.note = "Typed"
        // No session for the account: the save fails.
        let saved = await state.saveMaskedEdit()
        XCTAssertFalse(saved)
        XCTAssertEqual(state.maskedEmailSheet?.editing?.note, "Typed")
        XCTAssertEqual(state.maskedEmailSheet?.work, .idle)
        XCTAssertTrue(state.maskedEmailSheet?.error?.hasPrefix("Couldn't save it: ") ?? false)
        XCTAssertEqual(state.maskedByAccount["a"]?.list, [shop])

        state.cancelMaskedEdit()
        XCTAssertNil(state.maskedEmailSheet?.editing)
    }

    /// #256: a read sent before a change, landing after it, doesn't undo
    /// it; a read sent after the last change replaces the list.
    @MainActor
    func testAReadSentBeforeAChangeDoesntUndoIt() throws {
        let state = MailState()
        let before = MailStore.maskedAddresses(ffi_fixture_masked_emails())
        state.maskedByAccount["a"] = .known(before)
        let read = state.maskedReadGuard("a").reading()

        var changed = before
        changed[0].state = .disabled
        state.maskedChanged("a", to: changed)
        state.applyMaskedRead("a", read: read, list: before)
        XCTAssertEqual(state.maskedByAccount["a"]?.list, changed)

        let newer = Array(before.prefix(1))
        state.applyMaskedRead("a", read: state.maskedReadGuard("a").reading(), list: newer)
        XCTAssertEqual(state.maskedByAccount["a"]?.list, newer)
    }

    func testRepeatedHandoffs() {
        for _ in 0..<500 {
            _ = ffi_fixture_masked_emails().masked_at(0)?.site?.toString()
            _ = ffi_fixture_masked_purpose().typed_site.toString()
            _ = ffi_recipients(RustString("a@x.example"), RustString("")).count
        }
    }
}
