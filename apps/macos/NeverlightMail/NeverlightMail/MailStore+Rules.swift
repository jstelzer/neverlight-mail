import Foundation

/// The sorting rules (#339): found in whichever account holds them, loaded
/// there, and given to every session, whose own sync runs them on new mail
/// (FFI `sync_email_changes`). What they failed to do waits in each session
/// (`take_sort_report`).
extension MailStore {
    /// The accounts as rules name them, in the sidebar's order.
    func ruleAccounts() -> [RuleAccount] {
        accounts.compactMap { account in
            guard let session = sessions[account.id] else { return nil }
            return RuleAccount(
                id: account.id, label: account.label, username: session.server_username().toString(),
                serverAccountId: session.server_account_id().toString())
        }
    }

    /// Find the rules, load them and give them to every session. On a
    /// failure the rules last given keep running.
    func loadSortingRules() async -> SortingRulesStatus {
        do {
            let home = try await findRulesHome()
            guard let home else {
                useNoRules()
                return .noRules
            }
            guard let session = sessions[home] else { return .noRules }
            let loaded = try await session.load_rules()
            useRules(loaded, home: home)
            return Self.rulesStatus(loaded, home: home)
        } catch MailStoreError.severalRuleHomes(let homes) {
            useNoRules()
            return .several(homes)
        } catch {
            return .failed(errorMessage(error))
        }
    }

    /// Save `rules` over what was loaded, in `home` (picked by the user when
    /// no account holds rules yet). Fails if another app saved first: load
    /// again then.
    func saveSortingRules(_ rules: [SortingRule], home: String) async throws -> SortingRulesStatus {
        guard let session = sessions[home] else { throw MailStoreError.noSession }
        let base: FfiRules
        if let loaded = loadedRules, rulesHome == home {
            base = loaded
        } else {
            base = try await session.load_rules()
        }
        let saved = try await session.save_rules(base, Self.builder(rules))
        useRules(saved, home: home)
        return Self.rulesStatus(saved, home: home)
    }

    /// What sorting failed to do in any account since the last call.
    func takeSortReports() -> [String] {
        accounts.compactMap { sessions[$0.id] }.flatMap { session in
            session.take_sort_report().map { $0.as_str().toString() }
        }
    }

    /// The account holding the rules: the one known, if it still does, else
    /// a look in every account. Throws `severalRuleHomes` for more than one.
    private func findRulesHome() async throws -> String? {
        if let home = rulesHome, let session = sessions[home], try await session.holds_rules() {
            return home
        }
        var holding: [String] = []
        for account in accounts {
            guard let session = sessions[account.id] else { continue }
            if try await session.holds_rules() { holding.append(account.id) }
        }
        guard holding.count <= 1 else { throw MailStoreError.severalRuleHomes(holding) }
        return holding.first
    }

    private func useRules(_ rules: FfiRules, home: String) {
        loadedRules = rules
        rulesHome = home
        for session in sessions.values {
            session.use_rules(rules)
        }
    }

    private func useNoRules() {
        loadedRules = nil
        rulesHome = nil
        for session in sessions.values {
            session.clear_rules()
        }
    }

    nonisolated static func rulesStatus(_ rules: FfiRules, home: String) -> SortingRulesStatus {
        switch rules.rules_state() {
        case .Nothing: .noRules
        case .Rules: .rules(home: home, sortingRules(rules))
        case .Unreadable(let why): .unreadable(home: home, why: why.toString())
        case .Newer(let format): .newer(home: home, format: format)
        }
    }
}
