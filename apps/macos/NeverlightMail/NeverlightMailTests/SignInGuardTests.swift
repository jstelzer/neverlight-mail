import XCTest

@testable import NeverlightMail

/// A browser sign-in in progress (#393, #394): on iOS its prompt and sheet
/// make the scene inactive and active again, and what the app did then
/// closed the sheet before the user could sign in.
@MainActor
final class SignInGuardTests: XCTestCase {
    private func waitUntil(timeout: Duration = .seconds(5), _ condition: () async -> Bool) async -> Bool {
        let clock = ContinuousClock()
        let deadline = clock.now + timeout
        while clock.now < deadline {
            if await condition() { return true }
            try? await Task.sleep(for: .milliseconds(10))
        }
        return await condition()
    }

    private func reauth(_ accountId: String) -> FfiError {
        .OAuthReauth(account_id: accountId.intoRustString())
    }

    private func signingIn(as accountId: String?) -> MailState {
        let state = MailState()
        XCTAssertTrue(state.beginSignIn())
        state.signingInAccountId = accountId
        return state
    }

    func testASecondSignInDoesNotStart() {
        let state = MailState()
        XCTAssertTrue(state.beginSignIn())
        XCTAssertFalse(state.beginSignIn(), "a second session would close the first one's sheet")
        state.signInEnded()
        XCTAssertTrue(state.beginSignIn())
    }

    func testTheAccountSigningInIsNotAskedAgain() {
        let state = signingIn(as: "acct-1")

        XCTAssertTrue(state.promptForCredential(reauth("acct-1"), opId: "t"), "handled: the sign-in is the answer")

        XCTAssertFalse(state.needsOAuthReauth, "an alert under the sign-in sheet closes it")
        XCTAssertTrue(state.promptsAfterSignIn.isEmpty)
    }

    func testAnotherAccountsPromptWaitsForTheSignIn() {
        let state = signingIn(as: "acct-1")
        let token = FfiError.TokenNeeded(
            account_id: "acct-2".intoRustString(),
            username: "two@example.com".intoRustString(),
            jmap_url: "https://mail.example.com/jmap/session".intoRustString()
        )

        XCTAssertTrue(state.promptForCredential(token, opId: "t"))
        XCTAssertFalse(state.needsToken)
        XCTAssertEqual(state.promptsAfterSignIn, ["acct-2"])

        state.signInEnded()
        XCTAssertFalse(state.isOAuthInProgress)
        XCTAssertNil(state.signingInAccountId)
        XCTAssertTrue(state.promptsAfterSignIn.isEmpty)
        // It connects again, and asks if it still has to.
        XCTAssertNotNil(state.reconnectTasks["acct-2"])
        state.cancelReconnectTasks()
    }

    func testANewAccountsSignInHoldsEveryPrompt() {
        let state = signingIn(as: nil)

        XCTAssertTrue(state.promptForCredential(reauth("acct-1"), opId: "t"))

        XCTAssertFalse(state.needsOAuthReauth)
        XCTAssertEqual(state.promptsAfterSignIn, ["acct-1"])
        state.promptsAfterSignIn = []
    }

    func testOtherErrorsAreNotHeld() {
        let state = signingIn(as: "acct-1")
        let offline = FfiError.RetryLater(message: "Couldn't reach the server".intoRustString())

        XCTAssertFalse(state.promptForCredential(offline, opId: "t"))
        XCTAssertFalse(state.promptForCredential(nil, opId: "t"))
        XCTAssertTrue(state.promptsAfterSignIn.isEmpty)
    }

    /// The sign-in's own sheet makes the scene active: connecting then asked
    /// for the credential again, under the sheet.
    func testBecomingActiveDuringASignInConnectsNothing() async {
        let state = signingIn(as: "acct-1")
        state.status = "Discovering OAuth server..."

        await state.handleScenePhase(.active)

        XCTAssertEqual(state.status, "Discovering OAuth server...")
        XCTAssertFalse(state.needsSetup)
        XCTAssertFalse(state.needsOAuthReauth)
        XCTAssertFalse(state.hasPerformedInitialConnect)
    }

    @MainActor
    private final class Seen {
        var started = 0
        var release = false
        var cancelled: [String: Bool] = [:]
    }

    /// The sign-in's own prompt makes the scene inactive, which cancels what
    /// the app is doing: not the sign-in the user is in the middle of.
    func testLeavingTheAppCancelsNoSignIn() async {
        let store = MailStore()
        let seen = Seen()
        for (intent, name) in [
            (MailStoreLifecycleIntent.oauthReauth, "reauth"), (.oauthSetup, "setup"), (.reconnect, "reconnect"),
        ] {
            await store.scheduleLatestLifecycleIntent(intent) {
                seen.started += 1
                while !seen.release { await Task.yield() }
                seen.cancelled[name] = Task.isCancelled
            }
        }
        let started = await waitUntil { seen.started == 3 }
        XCTAssertTrue(started)

        await store.cancelLifecycleIntentTasks()
        seen.release = true

        let finished = await waitUntil { seen.cancelled.count == 3 }
        XCTAssertTrue(finished)
        XCTAssertEqual(seen.cancelled, ["reauth": false, "setup": false, "reconnect": true])
    }
}
