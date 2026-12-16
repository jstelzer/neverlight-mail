import Foundation

/// The order search results come in (#222): core's `SearchOrder`, picked in
/// the search field's scope bar.
enum SearchOrder: String, CaseIterable, Identifiable, Sendable {
    case newest
    case oldest
    /// Best match first: the cache ranks; the server's others follow, newest
    /// first.
    case relevance

    var id: String { rawValue }

    var label: String {
        switch self {
        case .newest: "Newest"
        case .oldest: "Oldest"
        case .relevance: "Best Match"
        }
    }

    var ffi: FfiSearchOrder {
        switch self {
        case .newest: .Newest
        case .oldest: .Oldest
        case .relevance: .Relevance
        }
    }
}

/// Whether a search asks the servers, or only the cache (as it's typed).
enum SearchServers: Sendable {
    case skip
    case ask
}

/// What a search row shows besides its email: what matched, and the account
/// when it isn't the one searched from (`in:all`).
struct SearchSnippet: Sendable, Equatable {
    var subject: AttributedString?
    var preview: AttributedString?
    var account: String?
}

/// A search's rows and where the servers stand, read off core's merge.
struct SearchProjection: Sendable {
    let messages: [MessageInfo]
    /// By message id.
    let snippets: [String: SearchSnippet]
    let suggestion: String?
    let state: FfiServerState
    /// Accounts whose server failed, and what to do (core policy).
    let failures: [(account: String, response: FfiResponse)]
    /// A server has another page.
    let more: Bool
}

extension MailStore {
    /// The cache's hits for `query` in the account searched from (or every
    /// account under `in:all`), and that account.
    func searchCache(query: String, order: SearchOrder, accountHint: String?) async throws -> (FfiSearch, String) {
        let accountId = accountHint ?? sessions.keys.sorted().first
        guard let accountId, let session = sessions[accountId] else { throw MailStoreError.noSession }
        let search = try await session.search_cache(query, order.ffi)
        return (search, accountId)
    }

    /// The accounts whose servers the search asks.
    func accountsToAsk(_ search: FfiSearch) -> [String] {
        let accounts = RustVec<RustString>()
        for id in sessions.keys.sorted() {
            accounts.push(value: RustString(id))
        }
        return search.accounts_to_ask(accounts).map { $0.as_str().toString() }
    }

    /// The accounts whose server has another page.
    nonisolated static func searchMoreAccounts(_ search: FfiSearch) -> [String] {
        search.more_accounts().map { $0.as_str().toString() }
    }

    /// `accountId`'s next page of `search`, merged into it. Its failure is
    /// the search's (the projection's `failures`); an account without a
    /// session counts as not connected there, so it's left out here.
    func searchServer(_ search: FfiSearch, accountId: String) async {
        guard let session = sessions[accountId] else { return }
        _ = try? await session.search_server(search.handle())
    }

    /// What a search's rows cover until a server answers (#233): they come
    /// from this device, whose bodies are only those of mail that was opened.
    /// Once every server asked has answered, nil; a failed one is in the
    /// status.
    nonisolated static func searchCoverage(_ state: FfiServerState, rows: Int) -> String? {
        #if os(iOS)
        let ask = "Tap Search to search the server."
        #else
        let ask = "Press Return to search the server."
        #endif
        switch state {
        case .NotAsked:
            return rows == 0
                ? "No matches on this device. \(ask)"
                : "From this device: bodies only of mail you’ve opened. \(ask)"
        case .Asking:
            return "Searching the server…"
        case .Answered:
            return nil
        }
    }

    /// The rows as they stand. `labels`: account names by id; `searchedFrom`
    /// rows carry none.
    nonisolated static func searchProjection(
        _ search: FfiSearch, labels: [String: String], searchedFrom: String
    ) -> SearchProjection {
        let rows = search.rows()
        let messages = convertConversation(rows.emails())
        var snippets: [String: SearchSnippet] = [:]
        for (index, message) in messages.enumerated() {
            guard let row = rows.row_at(UInt(index)) else { continue }
            let subject = attributed(count: row.subject_parts) { rows.subject_part_at(UInt(index), $0) }
            let preview = attributed(count: row.preview_parts) { rows.preview_part_at(UInt(index), $0) }
            let account = message.accountId == searchedFrom ? nil : labels[message.accountId] ?? message.accountId
            snippets[message.id] = SearchSnippet(subject: subject, preview: preview, account: account)
        }
        let failures = (0..<search.failure_count()).map { i in
            (account: search.failure_account_at(i).toString(), response: search.failure_response_at(i))
        }
        let suggestion = search.suggestion().toString()
        return SearchProjection(
            messages: messages,
            snippets: snippets,
            suggestion: suggestion.isEmpty ? nil : suggestion,
            state: search.server_state(),
            failures: failures,
            more: !search.more_accounts().isEmpty
        )
    }

    /// A snippet's parts as text, what matched in bold; nil when it has none.
    private nonisolated static func attributed(
        count: UInt, part: (UInt) -> FfiSnippetPart?
    ) -> AttributedString? {
        guard count > 0 else { return nil }
        var text = AttributedString()
        for i in 0..<count {
            guard let p = part(i) else { continue }
            var run = AttributedString(p.text.toString().replacingOccurrences(of: "\n", with: " "))
            if case .Match = p.kind {
                // By the attribute's type: Swift 6 refuses the key path.
                run[AttributeScopes.FoundationAttributes.InlinePresentationIntentAttribute.self] = .stronglyEmphasized
            }
            text += run
        }
        return text
    }
}
