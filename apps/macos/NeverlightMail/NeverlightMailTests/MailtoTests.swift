import XCTest

@testable import NeverlightMail

/// `mailto:` links (#330): core reads them, compose opens with what they
/// ask for, nothing is sent, and an open draft is never replaced.
@MainActor
final class MailtoTests: XCTestCase {
    private func connected() -> MailState {
        let state = MailState()
        state.accounts = [
            AccountInfo(id: "a", label: "A", jmapUrl: "https://example.com", username: "me", email: "me@example.com")
        ]
        state.hasPerformedInitialConnect = true
        return state
    }

    private func link(_ text: String) -> URL {
        URL(string: text)!
    }

    func testCoreReadsTheLinkAcrossTheBridge() {
        guard
            case .Compose(let to, let cc, let bcc, let subject, let body, let notice) = ffi_parse_mailto(
                "mailto:%22Ren%C3%A9e%22%20%3Cr@example.com%3E?cc=c@example.com&subject=1+1&body=a%0D%0Ab&bcc=x@example.com"
            )
        else { return XCTFail("refused") }
        XCTAssertEqual(to.toString(), "Renée <r@example.com>")
        XCTAssertEqual(cc.toString(), "c@example.com")
        XCTAssertEqual(bcc.toString(), "x@example.com")
        XCTAssertEqual(subject.toString(), "1+1")
        XCTAssertEqual(body.toString(), "a\nb")
        XCTAssertEqual(notice.toString(), "This mail link adds blind copies: x@example.com")
    }

    func testALinkOpensComposeFilledAndUnsent() {
        let state = connected()
        state.openMailto(
            link("mailto:b@example.com?bcc=c@example.com&subject=Hi&body=Hello%20there&from=boss@example.com"))
        XCTAssertTrue(state.isComposing)
        XCTAssertEqual(state.composeTo, "b@example.com")
        XCTAssertEqual(state.composeBcc, "c@example.com")
        XCTAssertEqual(state.composeSubject, "Hi")
        XCTAssertEqual(state.composeBody, "Hello there")
        XCTAssertEqual(state.composeFrom, "me@example.com", "the link never sets the sender")
        XCTAssertEqual(state.composeAccountId, "a")
        XCTAssertNil(state.composeDraftId, "prefilled text isn't an edit: no draft yet")
        XCTAssertFalse(state.isSending)
        XCTAssertEqual(
            state.status,
            "This mail link adds blind copies: c@example.com. Left out of the mail link: its from fields")
        XCTAssertNil(state.pendingMailto)
    }

    func testARefusedLinkSaysWhyAndOpensNothing() {
        let state = connected()
        state.openMailto(link("mailto:a@example.com?subject=x%0D%0ABcc:evil@example.com"))
        XCTAssertFalse(state.isComposing)
        XCTAssertEqual(state.status, "Can't open the mail link: the link's subject has a control character")
    }

    func testAnOpenMessageIsKeptAndTheLinkWaits() {
        let state = connected()
        state.newCompose()
        state.composeTo = "mine@example.com"
        state.composeBody = "my draft"
        state.openMailto(link("mailto:b@example.com"))
        XCTAssertEqual(state.composeTo, "mine@example.com")
        XCTAssertEqual(state.composeBody, "my draft")
        XCTAssertEqual(state.status, "The mail link opens when you close this message")
        XCTAssertNotNil(state.pendingMailto)

        state.isComposing = false
        state.composeDismissed()
        XCTAssertTrue(state.isComposing)
        XCTAssertEqual(state.composeTo, "b@example.com")
        XCTAssertEqual(state.composeBody, "")
        state.cancelReconnectTasks()
    }

    func testALinkWaitsForTheAccounts() {
        let state = MailState()
        state.openMailto(link("mailto:b@example.com"))
        XCTAssertFalse(state.isComposing, "still connecting")
        XCTAssertNotNil(state.pendingMailto)

        state.accounts = connected().accounts
        state.hasPerformedInitialConnect = true
        state.deliverPendingMailto()
        XCTAssertTrue(state.isComposing)
        XCTAssertEqual(state.composeTo, "b@example.com")
    }

    func testWithNoAccountTheLinkIsDroppedAndSaysSo() {
        let state = MailState()
        state.hasPerformedInitialConnect = true
        state.openMailto(link("mailto:b@example.com"))
        XCTAssertFalse(state.isComposing)
        XCTAssertNil(state.pendingMailto)
        XCTAssertEqual(state.status, "Can't open the mail link: there's no account to write from")
    }

    func testBccIsInTheDraftAndClearedForTheNext() {
        let state = connected()
        state.newCompose()
        state.composeBcc = "hidden@example.com"
        state.composeEdited()
        XCTAssertEqual(state.draftSnapshot()?.fields.bcc, "hidden@example.com")
        state.resetCompose()
        XCTAssertEqual(state.composeBcc, "")
        state.draftSaveTask?.cancel()
    }

    func testOnlyMailLinksAreMail() {
        XCTAssertTrue(MessageLinks.isMail(link("MAILTO:a@example.com")))
        XCTAssertFalse(MessageLinks.isMail(link("https://example.com")))
    }

    #if os(macOS)
    func testTheMailLinkHandlerIsThisAppAnotherOrNone() {
        let mail = URL(fileURLWithPath: "/System/Applications/Mail.app")
        XCTAssertEqual(MailLinkHandler.current(lookup: { _ in nil }, ownBundleId: "x"), .none)
        XCTAssertEqual(MailLinkHandler.current(lookup: { _ in mail }, ownBundleId: "com.apple.mail"), .thisApp)
        XCTAssertEqual(
            MailLinkHandler.current(lookup: { _ in mail }, ownBundleId: "com.neverlight.mail"),
            .other(name: FileManager.default.displayName(atPath: mail.path)))
        var asked: URL?
        _ = MailLinkHandler.current(
            lookup: {
                asked = $0
                return nil
            }, ownBundleId: nil)
        XCTAssertEqual(asked?.scheme, "mailto")
    }
    #endif
}
