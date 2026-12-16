import XCTest

@testable import NeverlightMail

/// The original sheet (#242): a fetch lands only in the opening that asked
/// for it.
@MainActor
final class OriginalSheetTests: XCTestCase {
    private func message(account: String, emailId: String) -> MessageInfo {
        MessageInfo(
            id: "\(account)-\(emailId)", emailId: emailId, subject: "\(account)'s mail", from: "a@example.com",
            to: "b@example.com", date: "", isRead: true, isStarred: false, hasAttachments: false,
            messageCount: 1, unreadCount: 0, participants: "a", timestamp: 0, mailboxId: "inbox",
            accountId: account, threadId: emailId, messageId: nil, inReplyTo: nil)
    }

    private func failure(_ sheet: OriginalSheet?) -> String? {
        guard case .failed(let message) = sheet?.load else { return nil }
        return message
    }

    func testALateFetchStaysOutOfAnotherAccountsSheetForTheSameEmailId() async {
        let state = MailState()
        let (gate, release) = AsyncStream<Void>.makeStream()

        // Account a's M1, its fetch held back.
        let late = state.openOriginal(message(account: "a", emailId: "M1")) {
            for await _ in gate { break }
            return .failed("a's original")
        }
        let first = state.originalSheet?.id
        state.originalSheet = nil  // closed while it loads

        // Account b's M1: the same email id.
        await state.openOriginal(message(account: "b", emailId: "M1")) {
            .failed("b's original")
        }.value
        XCTAssertEqual(failure(state.originalSheet), "b's original")

        release.yield()
        release.finish()
        await late.value

        XCTAssertEqual(state.originalSheet?.accountId, "b")
        XCTAssertEqual(state.originalSheet?.subject, "b's mail")
        XCTAssertEqual(failure(state.originalSheet), "b's original", "a's fetch landed in b's sheet")
        XCTAssertNotEqual(state.originalSheet?.id, first, "a new opening is a new sheet")
    }

    func testOpeningTheSameMessageAgainIsANewSheet() async {
        let state = MailState()
        let mail = message(account: "a", emailId: "M1")
        let (gate, release) = AsyncStream<Void>.makeStream()

        let late = state.openOriginal(mail) {
            for await _ in gate { break }
            return .failed("the first opening's")
        }
        let first = state.originalSheet?.id
        state.originalSheet = nil
        state.openOriginal(mail) { .loading }
        XCTAssertNotEqual(state.originalSheet?.id, first)

        release.yield()
        release.finish()
        await late.value
        XCTAssertNil(failure(state.originalSheet), "the first opening's fetch landed in the second")
    }

    func testAClosedSheetStaysClosed() async {
        let state = MailState()
        let (gate, release) = AsyncStream<Void>.makeStream()
        let late = state.openOriginal(message(account: "a", emailId: "M1")) {
            for await _ in gate { break }
            return .failed("too late")
        }
        state.originalSheet = nil

        release.yield()
        release.finish()
        await late.value
        XCTAssertNil(state.originalSheet)
    }
}
