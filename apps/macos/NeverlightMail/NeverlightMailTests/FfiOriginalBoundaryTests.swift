import XCTest

@testable import NeverlightMail

/// The original HTML (#35) across the bridge: the HTML and each part's
/// content-id, type and bytes, and the other two kinds.
final class FfiOriginalBoundaryTests: XCTestCase {
    private let unicode = "Grüße 📬 — ünïcode"

    func testHTMLCrossesWithItsParts() throws {
        guard case .html(let html, let parts) = MailStore.original(ffi_fixture_original()) else {
            return XCTFail("expected HTML")
        }
        XCTAssertTrue(html.contains("<p>\(unicode)</p>"))
        XCTAssertTrue(html.contains("cid:logo@shop.example"))
        XCTAssertEqual(Set(parts.keys), ["logo@shop.example", unicode])
        XCTAssertEqual(parts["logo@shop.example"]?.mimeType, "image/png")
        XCTAssertEqual(parts["logo@shop.example"]?.data, Data([0x89, 0x50, 0x4E, 0x47]))
        XCTAssertEqual(parts[unicode]?.data, Data("GIF89a".utf8))
    }

    func testTheOtherKindsCross() {
        XCTAssertEqual(MailStore.original(ffi_fixture_original_no_html()), .noHTML)
        XCTAssertEqual(
            MailStore.original(ffi_fixture_original_unshowable()),
            .unshowable("the message's HTML nests <noscript> too deeply"))
    }

    func testRepeatedHandoffs() {
        for _ in 0..<50 {
            _ = MailStore.original(ffi_fixture_original())
        }
    }
}
