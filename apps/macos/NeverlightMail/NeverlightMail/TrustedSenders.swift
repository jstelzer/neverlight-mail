import Foundation
import WebKit

/// How much a sender is trusted (#215): what their messages show by
/// themselves. Core's `FfiTrustLevel`, as a Swift value.
enum SenderTrust: Hashable, CaseIterable, Sendable {
    case none
    case original
    case originalAndRemote

    init(_ ffi: FfiTrustLevel) {
        switch ffi {
        case .NotTrusted: self = .none
        case .Original: self = .original
        case .OriginalAndRemote: self = .originalAndRemote
        }
    }

    var ffi: FfiTrustLevel {
        switch self {
        case .none: .NotTrusted
        case .original: .Original
        case .originalAndRemote: .OriginalAndRemote
        }
    }

    var label: String {
        switch self {
        case .none: "Ask Each Time"
        case .original: "Always Show the Original"
        case .originalAndRemote: "Always Show It with Remote Content"
        }
    }
}

/// Each account's trusted senders, this device's own (#215): core's string
/// for the list, in UserDefaults.
struct TrustPreferences {
    private let defaults: UserDefaults

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
    }

    private static func key(_ accountId: String) -> String { "trust.\(accountId)" }

    func list(_ accountId: String) -> String {
        defaults.string(forKey: Self.key(accountId)) ?? ""
    }

    func set(_ list: String, for accountId: String) {
        defaults.set(list, forKey: Self.key(accountId))
    }

    func remove(_ accountId: String) {
        defaults.removeObject(forKey: Self.key(accountId))
    }
}

/// Core's decision on a fetched original.
enum TrustDecision: Sendable, Equatable {
    case notTrusted
    case show(RemoteContent)
    case ask(String)
}

/// A conversation card's original, for a trusted sender (#215).
enum InlineOriginal {
    /// This load's own token: a result lands only in the load that asked
    /// for it, never in one a trust change started since.
    case loading(UUID)
    case shown(html: String, parts: [String: OriginalPart], remote: RemoteContent, rules: WKContentRuleList)
    /// Not shown: core's reason, for the card's banner. The text shows.
    case asked(String)
    case failed(String)
    /// The reader chose the text for this message while it's open.
    case asText
}

extension MailStore {
    /// A message's original and core's decision on it against `list`.
    func fetchTrustedOriginal(accountId: String, emailId: String, list: String) async throws -> (
        OriginalContent, TrustDecision
    ) {
        guard let session = sessions[accountId] else {
            throw MailStoreError.accountSessionMissing(accountId)
        }
        let ffi = try await session.fetch_original(emailId)
        let decision: TrustDecision =
            switch ffi.trust_decision(list) {
            case .NotTrusted: .notTrusted
            case .ShowOriginal: .show(.blocked)
            case .ShowWithRemote: .show(.allowed)
            case .Ask(let why): .ask(why.toString())
            }
        return (Self.original(ffi), decision)
    }
}

extension MailState {
    private static func inlineKey(_ message: MessageInfo) -> String {
        "\(message.accountId)/\(message.emailId)"
    }

    func trustList(_ accountId: String) -> String {
        trustLists[accountId] ?? trustPreferences.list(accountId)
    }

    /// The trust a message's sender has in its account.
    func senderTrust(for message: MessageInfo) -> SenderTrust {
        SenderTrust(ffi_trust_level(trustList(message.accountId), message.from))
    }

    /// The one address a message's From names, lowercased.
    func senderAddress(of message: MessageInfo) -> String? {
        ffi_sender_of(message.from)?.toString()
    }

    /// Trust `address` in `accountId` at `trust`; `.none` forgets it. The
    /// cards of the open conversation are decided again.
    func setTrust(_ trust: SenderTrust, for address: String, accountId: String) {
        let list = ffi_trust_set(trustList(accountId), address, trust.ffi).toString()
        trustLists[accountId] = list
        trustPreferences.set(list, for: accountId)
        inlineOriginals = inlineOriginals.filter { !$0.key.hasPrefix("\(accountId)/") }
        for entry in conversation where entry.message.accountId == accountId {
            requestInlineOriginal(entry.message)
        }
    }

    func trustedAddresses(_ accountId: String) -> [String] {
        ffi_trust_addresses(trustList(accountId)).map { $0.as_str().toString() }
    }

    func inlineOriginal(for message: MessageInfo) -> InlineOriginal? {
        inlineOriginals[Self.inlineKey(message)]
    }

    /// For a trusted sender's message, fetch its original and let core
    /// decide whether the card shows it. Once per message while the
    /// conversation is open; nothing for an untrusted sender.
    func requestInlineOriginal(_ message: MessageInfo) {
        requestInlineOriginal(message) { [self] list in await loadInlineOriginal(message, list: list) }
    }

    /// The same, with `load` fetching and deciding against the list as it
    /// was asked with. The task, for tests to wait on.
    @discardableResult
    func requestInlineOriginal(
        _ message: MessageInfo, load: @escaping @MainActor (String) async -> InlineOriginal
    ) -> Task<Void, Never>? {
        let key = Self.inlineKey(message)
        guard inlineOriginals[key] == nil, senderTrust(for: message) != .none else { return nil }
        let token = UUID()
        inlineOriginals[key] = .loading(token)
        let list = trustList(message.accountId)
        return Task {
            let loaded = await load(list)
            // Dropped if the reader chose the text, or the trust changed
            // (and with it, perhaps, what may load), meanwhile.
            guard case .loading(token) = inlineOriginals[key] else { return }
            inlineOriginals[key] = loaded
        }
    }

    private func loadInlineOriginal(_ message: MessageInfo, list: String) async -> InlineOriginal {
        do {
            let (content, decision) = try await store.fetchTrustedOriginal(
                accountId: message.accountId, emailId: message.emailId, list: list)
            switch (content, decision) {
            case (.html(let html, let parts), .show(let remote)):
                return .shown(html: html, parts: parts, remote: remote, rules: try await originalRules())
            case (_, .ask(let why)):
                return .asked(why)
            case (.noHTML, _), (.unshowable, _), (_, .notTrusted):
                // Nothing to show instead of the text: the card stays as it is.
                return .asText
            }
        } catch {
            Self.logger.warning("Fetching a trusted sender's original failed: \(errorMessage(error))")
            return .failed(errorMessage(error))
        }
    }

    /// Forget the originals of messages no longer in the conversation.
    func pruneInlineOriginals() {
        let open = Set(conversation.map { Self.inlineKey($0.message) })
        inlineOriginals = inlineOriginals.filter { open.contains($0.key) }
    }

    /// The reader's choice for this message while the conversation is open.
    func showAsText(_ message: MessageInfo) {
        inlineOriginals[Self.inlineKey(message)] = .asText
    }

    /// This message's remote content, while the conversation is open.
    func loadInlineRemoteContent(_ message: MessageInfo) {
        let key = Self.inlineKey(message)
        guard case .shown(let html, let parts, _, let rules) = inlineOriginals[key] else { return }
        inlineOriginals[key] = .shown(html: html, parts: parts, remote: .allowed, rules: rules)
    }
}
