import Foundation

/// A browser sign-in in progress (#393, #394). On iOS its system prompt and
/// its sheet make the scene inactive and active again, and anything the app
/// presents meanwhile closes the sheet. So while one is open the app doesn't
/// connect again, shows no credential prompt and starts no second sign-in.
extension MailState {
    /// Mark a sign-in as started. False if one is open already: a second
    /// session would replace the first and close its sheet.
    func beginSignIn() -> Bool {
        guard !isOAuthInProgress else { return false }
        isOAuthInProgress = true
        return true
    }

    /// The account a rejected credential's prompt is for; none for any other
    /// error.
    nonisolated static func accountAsked(_ error: FfiError?) -> String? {
        switch error {
        case .TokenNeeded(let accountId, _, _): accountId.toString()
        case .OAuthReauth(let accountId): accountId.toString()
        case .ConfirmMailbox(let accountId, _, _): accountId.toString()
        default: nil
        }
    }

    /// Whether a credential prompt has to wait for the open sign-in. The
    /// account signing in needs none: the sign-in is its answer. Another
    /// account's is asked again once the sign-in has ended.
    func holdsPrompt(for error: FfiError?, opId: String) -> Bool {
        guard isOAuthInProgress, let accountId = Self.accountAsked(error) else { return false }
        if accountId != signingInAccountId { promptsAfterSignIn.insert(accountId) }
        trace(opId, "prompt-held-for-sign-in", ["accountId": accountId])
        return true
    }

    /// The sign-in ended, however it went: the accounts whose prompt waited
    /// connect again, and ask if they still have to.
    func signInEnded() {
        isOAuthInProgress = false
        signingInAccountId = nil
        let waiting = promptsAfterSignIn
        promptsAfterSignIn = []
        for accountId in waiting {
            scheduleReconnect(accountId: accountId)
        }
    }
}
