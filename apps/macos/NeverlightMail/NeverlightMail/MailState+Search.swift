import Foundation

/// Search (#222): typing searches the cache; Return (or a later "Load more")
/// asks each account's server, one task each, merged by core. `isSearching`
/// means the list shows a search, until it's cleared or a folder is chosen.
extension MailState {
    func performSearch(_ query: String, servers: SearchServers, opId: String? = nil) async {
        let op = opId ?? beginOperation("search", ["query": query])
        let trimmed = query.trimmingCharacters(in: .whitespaces)
        guard !trimmed.isEmpty else {
            await clearSearch()
            trace(op, "cleared")
            return
        }

        let ticket = await store.beginSearchTicket()
        if !isSearching {
            selectedMessage = nil
            clearConversation()
        }
        isSearching = true
        mailboxPhase = .searching

        do {
            let (search, accountId) = try await store.searchCache(
                query: trimmed, order: searchOrder, accountHint: selectedFolder?.accountId)
            guard await store.isCurrentSearchTicket(ticket) else {
                trace(op, "discard-stale")
                return
            }
            currentSearch = search
            searchedFrom = accountId
            searchAsked = servers
            applySearch(search)
            trace(op, "cache-applied", ["count": String(messages.count)])
            if case .ask = servers {
                await askServers(search, accounts: await store.accountsToAsk(search), ticket: ticket)
            }
        } catch {
            guard await store.isCurrentSearchTicket(ticket) else {
                trace(op, "discard-error-stale")
                return
            }
            status = "Search error: \(errorMessage(error))"
            mailboxPhase = .error
            trace(op, "failed", ["error": errorMessage(error)])
            return
        }
        guard await store.isCurrentSearchTicket(ticket) else { return }
        mailboxPhase = .idle
    }

    /// The next page from each server that has one.
    func loadMoreSearch() async {
        guard isSearching, let search = currentSearch, !isLoadingMoreThreads else { return }
        let accounts = MailStore.searchMoreAccounts(search)
        guard !accounts.isEmpty else { return }
        let ticket = await store.beginSearchTicket()
        isLoadingMoreThreads = true
        defer { isLoadingMoreThreads = false }
        await askServers(search, accounts: accounts, ticket: ticket)
    }

    /// Ask each account's server at once; the rows are read again as each
    /// answers.
    private func askServers(_ search: FfiSearch, accounts: [String], ticket: MailStoreSearchTicket) async {
        searchAsked = .ask
        status = "Searching \(accounts.count == 1 ? "the server" : "\(accounts.count) servers")…"
        await withTaskGroup(of: Void.self) { group in
            for account in accounts {
                let handle = search.handle()
                group.addTask { await self.store.searchServer(handle, accountId: account) }
            }
            for await _ in group {
                guard await store.isCurrentSearchTicket(ticket) else { continue }
                applySearch(search)
            }
        }
    }

    /// The search's rows as they stand, keeping the selection if it's still
    /// listed.
    private func applySearch(_ search: FfiSearch) {
        let labels = Dictionary(accounts.map { ($0.id, $0.label) }, uniquingKeysWith: { first, _ in first })
        let projection = MailStore.searchProjection(search, labels: labels, searchedFrom: searchedFrom ?? "")
        messages = projection.messages
        searchSnippets = projection.snippets
        searchSuggestion = projection.suggestion
        searchHasMore = projection.more
        searchCoverage = MailStore.searchCoverage(projection.state, rows: projection.messages.count)
        hasMoreThreads = false
        if let selected = selectedMessage {
            if let updated = messages.first(where: { $0.id == selected.id }) {
                selectedMessage = updated
            } else {
                selectedMessage = nil
                clearConversation()
            }
        }
        status = searchStatus(projection, labels: labels)
    }

    private func searchStatus(_ p: SearchProjection, labels: [String: String]) -> String {
        let count = "\(p.messages.count) result\(p.messages.count == 1 ? "" : "s")"
        let failed = p.failures.map { failure in
            let name = labels[failure.account] ?? failure.account
            switch failure.response {
            case .PromptCredentials: return "\(name): sign in again"
            case .Reconnect, .RetryLater: return "\(name): server unreachable"
            case .Resync, .Report: return "\(name): server search failed"
            }
        }
        switch p.state {
        case .NotAsked:
            return "Search — \(count) cached; Return asks the server"
        case .Asking:
            return "Search — \(count), asking…"
        case .Answered:
            let tail = failed.isEmpty ? "" : " (\(failed.joined(separator: "; ")))"
            return "Search — \(count)\(tail)"
        }
    }

    /// The same search again (a new order, or after a change to a listed
    /// message), asking the servers if it had.
    func rerunSearch(opId: String) async {
        guard isSearching else { return }
        await performSearch(searchQuery, servers: searchAsked, opId: opId)
    }

    func clearSearch() async {
        _ = await store.beginSearchGeneration()
        searchQuery = ""
        isSearching = false
        resetSearchResults()
        if let folder = selectedFolder {
            await selectFolder(folder)
        }
    }

    func resetSearchResults() {
        currentSearch = nil
        searchedFrom = nil
        searchAsked = .skip
        searchSnippets = [:]
        searchSuggestion = nil
        searchHasMore = false
        searchCoverage = nil
    }
}
