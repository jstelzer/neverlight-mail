import Foundation

/// A sign-in opened a mailbox nothing says is the account's: asked before
/// anything is synced, sent or saved.
struct MailboxQuestion: Identifiable {
    enum Asked {
        /// By a connect, which stopped. The id is of the mailbox it opened:
        /// an answer counts only for that one (core `confirmation_id`).
        case connecting(confirmationId: String)
        /// By a new sign-in, not saved yet.
        case signingInAgain(FfiVerifiedReauth)
    }

    let accountId: String
    let text: String
    let asked: Asked
    var id: String { accountId }
}

extension MailState {
    /// On iOS an alert can't show over the settings sheet: that closes first.
    func ask(_ question: MailboxQuestion) {
        #if os(iOS)
        if showSettings {
            settingsFollowUp = .askMailbox(question)
            showSettings = false
            return
        }
        #endif
        mailboxQuestion = question
    }

    func requestConfirmMailbox(_ question: MailboxQuestion) {
        mailboxQuestion = nil
        Task { await confirmMailbox(question) }
    }

    /// The user said yes.
    func confirmMailbox(_ question: MailboxQuestion) async {
        do {
            switch question.asked {
            case .connecting(let confirmationId):
                _ = try ffi_confirm_mailbox(question.accountId, confirmationId)
                await connect()
            case .signingInAgain(let reauth):
                try await saveReauth(ffi_reauth_confirm(reauth), accountId: question.accountId)
            }
        } catch {
            status = "Couldn't connect the account: \(errorMessage(error))"
        }
    }

    /// The user said no: the account and its sign-in stay as they were.
    func declineMailbox(addingInstead: Bool) {
        mailboxQuestion = nil
        status = "Nothing changed: that isn't this account's mailbox"
        if addingInstead { needsSetup = true }
    }

    /// Save a new sign-in that opened the account's own mailbox, or ask first
    /// if nothing says it is. Nothing of the old one is touched until then.
    func finishReauth(_ reauth: FfiVerifiedReauth, accountId: String) async throws {
        if let text = reauth.question()?.toString() {
            needsOAuthReauth = false
            ask(MailboxQuestion(accountId: accountId, text: text, asked: .signingInAgain(reauth)))
            status = "Is this your mailbox?"
            return
        }
        try await saveReauth(reauth, accountId: accountId)
    }

    private func saveReauth(_ reauth: FfiVerifiedReauth, accountId: String) async throws {
        // Only once the new sign-in worked: its push subscription is the
        // old credential's (#366).
        let leftBehind = await releasePushSubscription(beforeReplacing: accountId)
        status = "Updating credentials..."
        _ = try ffi_reauth_save(reauth)
        await newCredentialStored(accountId)

        needsOAuthReauth = false
        await connect()
        if let leftBehind { status = leftBehind }
    }

    /// Store the token typed for the account asked about. Its push
    /// subscription is the old token's (#366): what's left of it, if anything.
    func replaceToken() async throws -> String? {
        // Before the first wait: another prompt may replace them.
        let asked = (tokenPromptAccountId, tokenPromptUsername, tokenPromptJmapUrl)
        let (accountId, username, url) = asked
        let token = tokenInput
        let leftBehind = await releasePushSubscription(beforeReplacing: accountId)
        try tokenStorer(username, url, token)
        await newCredentialStored(accountId)
        // Another prompt, or a token typed since, stays.
        if asked == (tokenPromptAccountId, tokenPromptUsername, tokenPromptJmapUrl), tokenInput == token {
            needsToken = false
            tokenInput = ""
        }
        return leftBehind
    }
}
