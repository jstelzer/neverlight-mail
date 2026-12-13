import Foundation
import WebKit

/// The original sheet (#35): one message's own HTML, its remote content
/// blocked until the reader allows it. Nothing is remembered: closing the
/// sheet ends both choices.
struct OriginalSheet: Identifiable {
    enum Load {
        case loading
        case ready(OriginalContent, rules: WKContentRuleList)
        case failed(String)
    }

    let accountId: String
    let emailId: String
    let subject: String
    var remote: RemoteContent = .blocked
    var load: Load = .loading

    var id: String { emailId }
}

extension MailState {
    /// Open the original of `message`: fetch its HTML (and the content
    /// rules, compiled once) and show it with remote content blocked.
    func showOriginal(_ message: MessageInfo) {
        let emailId = message.emailId
        originalSheet = OriginalSheet(accountId: message.accountId, emailId: emailId, subject: message.subject)
        Task {
            let load: OriginalSheet.Load
            do {
                async let content = store.fetchOriginal(accountId: message.accountId, emailId: emailId)
                let rules = try await originalRules()
                load = .ready(try await content, rules: rules)
            } catch {
                Self.logger.warning("Fetching the original failed: \(errorMessage(error))")
                load = .failed(errorMessage(error))
            }
            guard originalSheet?.emailId == emailId else { return }
            originalSheet?.load = load
        }
    }

    /// The reader's second, explicit step: let this message load remote
    /// content while the sheet is open.
    func loadRemoteContent() {
        originalSheet?.remote = .allowed
    }

    /// The rule list blocking remote content, compiled on first use into the
    /// app's caches (WebKit reuses the compiled form there).
    private func originalRules() async throws -> WKContentRuleList {
        if let rules = originalRuleList { return rules }
        let caches = try FileManager.default.url(
            for: .cachesDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
        let rules = try await OriginalHTML.compileRules(
            in: caches.appending(path: "com.neverlight.mail/original-rules"))
        originalRuleList = rules
        return rules
    }
}
