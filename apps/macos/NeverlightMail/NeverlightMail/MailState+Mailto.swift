import Foundation

/// What a `mailto:` link asks compose to start with (#330), read by core.
struct MailtoCompose: Equatable {
    let to: String
    let cc: String
    let bcc: String
    let subject: String
    let body: String
    /// What the link had that compose doesn't take; empty when nothing.
    let notice: String
}

/// `mailto:` links (#330), from another app or followed in a message. Core
/// reads the link (`ffi_parse_mailto`); it only fills compose, never sends.
/// The link waits for an account (connect, setup) and for any open sheet,
/// a message being written above all: compose never replaces a draft.
extension MailState {
    func openMailto(_ url: URL) {
        switch ffi_parse_mailto(url.absoluteString) {
        case .Refused(let why):
            status = "Can't open the mail link: \(why.toString())"
        case .Compose(let to, let cc, let bcc, let subject, let body, let notice):
            pendingMailto = MailtoCompose(
                to: to.toString(), cc: cc.toString(), bcc: bcc.toString(), subject: subject.toString(),
                body: body.toString(), notice: notice.toString())
            deliverPendingMailto()
        }
    }

    /// Open compose with the waiting link, if nothing is in the way. Called
    /// when one arrives, at the end of a connect, and as each sheet closes.
    func deliverPendingMailto() {
        guard let link = pendingMailto else { return }
        guard !accounts.isEmpty else {
            // Still connecting, or setting up the first account.
            guard hasPerformedInitialConnect, !needsSetup else { return }
            pendingMailto = nil
            status = "Can't open the mail link: there's no account to write from"
            return
        }
        guard !sheetShown else {
            status =
                isComposing
                ? "The mail link opens when you close this message"
                : "The mail link opens when you close this window"
            return
        }
        pendingMailto = nil
        resetCompose()
        composeTo = link.to
        composeCc = link.cc
        composeBcc = link.bcc
        composeSubject = link.subject
        composeBody = link.body
        isComposing = true
        if !link.notice.isEmpty {
            status = link.notice
        }
    }

    /// A sheet is up: compose can't open over it.
    private var sheetShown: Bool {
        if isComposing || needsSetup || showingFirstRun || folderSheet != nil || autoReplySheet != nil
            || maskedEmailSheet != nil || contactsSheet != nil || originalSheet != nil
        {
            return true
        }
        #if os(iOS)
        return showSettings || showShareSheet
        #else
        return false
        #endif
    }
}
