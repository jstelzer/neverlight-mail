import XCTest

@testable import NeverlightMail

/// One account's mail stays its own: every account here has an email "e1".
@MainActor
final class AccountIsolationTests: XCTestCase {
    /// A session no test may use: any call on it would crash. It stands for
    /// an account that must get no requests.
    private func untouchable() -> FfiJmapSession {
        let session = FfiJmapSession(ptr: UnsafeMutableRawPointer(bitPattern: 8)!)
        session.isOwned = false
        return session
    }

    func testABodyIsNeverAskedOfAnotherAccount() async {
        let store = MailStore()
        await store.setSession(untouchable(), of: "b")

        do {
            _ = try await store.fetchBody(accountId: "a", emailId: "e1")
            XCTFail("account a has no session")
        } catch MailStoreError.accountSessionMissing(let account) {
            XCTAssertEqual(account, "a")
        } catch {
            XCTFail("\(error)")
        }
    }
}

extension MailStore {
    func setSession(_ session: FfiJmapSession, of accountId: String) {
        sessions[accountId] = session
    }
}
