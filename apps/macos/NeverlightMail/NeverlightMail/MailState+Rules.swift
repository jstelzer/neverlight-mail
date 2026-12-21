import Foundation

/// A save of the sorting rules from Settings.
enum RulesSavePhase: Equatable, Sendable {
    case idle
    case saving
    case failed(String)
}

/// The sorting rules (#339, core `rules`). They're looked for after
/// connecting, before any sync, so mail that came while the app was closed
/// is sorted, and again at the end of every refresh, which picks up another
/// app's save. Each session runs them after its own sync; what they failed
/// to do is shown in the status. Settings → Rules edits them
/// (`SortingRulesView`).
extension MailState {
    func requestCheckSortingRules() {
        Task { await checkSortingRules() }
    }

    func checkSortingRules() async {
        ruleAccounts = await store.ruleAccounts()
        let found = await store.loadSortingRules()
        if case .failed(let why) = found {
            Self.logger.warning("Reading the sorting rules failed: \(why, privacy: .public)")
        }
        sortingRules = found
        await reportSorting()
    }

    /// Show what sorting new mail failed to do since the last look.
    func reportSorting() async {
        let lines = await store.takeSortReports()
        guard let last = lines.last else { return }
        for line in lines {
            Self.logger.warning("\(line, privacy: .public)")
        }
        status = lines.count == 1 ? last : "\(last) (and \(lines.count - 1) more)"
    }

    func requestSaveSortingRules(_ rules: [SortingRule], home: String) {
        Task { await saveSortingRules(rules, home: home) }
    }

    func saveSortingRules(_ rules: [SortingRule], home: String) async {
        guard rulesSave != .saving else { return }
        rulesSave = .saving
        do {
            sortingRules = try await store.saveSortingRules(rules, home: home)
            rulesSave = .idle
            status = "Sorting rules saved"
        } catch {
            // Another app may have saved first: show what's there now.
            rulesSave = .failed(errorMessage(error))
            sortingRules = await store.loadSortingRules()
        }
    }

    /// Core's problems with an edit; none: it can be saved.
    func ruleProblems(_ rules: [SortingRule]) -> [String] {
        MailStore.ruleProblems(rules)
    }

    /// The folders a rule for `scope` can move to: its account's, Inbox and
    /// the rules' own folder aside.
    func moveTargets(for scope: RuleScope) -> [FolderInfo] {
        guard case .account(let username, let serverAccountId) = scope,
            let account = ruleAccounts.first(where: {
                $0.username == username && $0.serverAccountId == serverAccountId
            })
        else { return [] }
        return (foldersByAccount[account.id] ?? []).filter { $0.role != "inbox" }
    }

    func ruleAccountLabel(_ accountId: String) -> String {
        accounts.first { $0.id == accountId }?.label ?? accountId
    }
}
