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
    /// Its From, for the Trust Sender menu (#215).
    let from: String
    var remote: RemoteContent = .blocked
    var load: Load = .loading
    /// This opening of the sheet (#242). An email id is only unique within
    /// its account, and the same message can be opened twice: a fetch
    /// lands only in the sheet that asked for it, and each opening is a
    /// new sheet to SwiftUI.
    let opening = UUID()

    var id: UUID { opening }
}

extension MailState {
    /// Open the original of `message`: fetch its HTML (and the content
    /// rules, compiled once) and show it with remote content blocked.
    func showOriginal(_ message: MessageInfo) {
        let accountId = message.accountId
        let emailId = message.emailId
        openOriginal(message) { [self] in
            await loadOriginal(accountId: accountId, emailId: emailId)
        }
    }

    /// The sheet for `message`, filled in by `load` when it finishes, if
    /// it's still the sheet on screen: closed, or another opened since, it
    /// drops what it fetched. The task, for tests to wait on.
    @discardableResult
    func openOriginal(
        _ message: MessageInfo, load: @escaping @MainActor () async -> OriginalSheet.Load
    ) -> Task<Void, Never> {
        let sheet = OriginalSheet(
            accountId: message.accountId, emailId: message.emailId, subject: message.subject, from: message.from)
        originalSheet = sheet
        return Task {
            let loaded = await load()
            guard originalSheet?.opening == sheet.opening else { return }
            originalSheet?.load = loaded
        }
    }

    private func loadOriginal(accountId: String, emailId: String) async -> OriginalSheet.Load {
        do {
            async let content = store.fetchOriginal(accountId: accountId, emailId: emailId)
            let rules = try await originalRules()
            return .ready(try await content, rules: rules)
        } catch {
            Self.logger.warning("Fetching the original failed: \(errorMessage(error))")
            return .failed(errorMessage(error))
        }
    }

    /// The reader's second, explicit step: let this message load remote
    /// content while the sheet is open.
    func loadRemoteContent() {
        originalSheet?.remote = .allowed
    }

    /// The rule list blocking remote content, compiled on first use into the
    /// app's caches (WebKit reuses the compiled form there).
    func originalRules() async throws -> WKContentRuleList {
        if let rules = originalRuleList { return rules }
        let caches = try FileManager.default.url(
            for: .cachesDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
        let rules = try await OriginalHTML.compileRules(
            in: caches.appending(path: "com.neverlight.mail/original-rules"))
        originalRuleList = rules
        return rules
    }
}
