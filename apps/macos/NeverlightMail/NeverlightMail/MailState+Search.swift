import Foundation

extension MailState {
    func performSearch(_ query: String, opId: String? = nil) async {
        let op = opId ?? beginOperation("search", ["query": query])
        let trimmed = query.trimmingCharacters(in: .whitespaces)
        guard !trimmed.isEmpty else {
            await clearSearch()
            trace(op, "cleared")
            return
        }

        let ticket = await store.beginSearchTicket()

        isSearching = true
        mailboxPhase = .searching
        selectedMessage = nil
        clearConversation()

        do {
            let results = try await store.search(query: trimmed, accountHint: selectedFolder?.accountId)
            guard await store.isCurrentSearchTicket(ticket) else {
                trace(op, "discard-stale")
                return
            }
            messages = results
            hasMoreThreads = false
            status = "Search — \(messages.count) result\(messages.count == 1 ? "" : "s")"
            trace(op, "applied", ["count": String(messages.count)])
        } catch {
            guard await store.isCurrentSearchTicket(ticket) else {
                trace(op, "discard-error-stale")
                return
            }
            status = "Search error: \(errorMessage(error))"
            mailboxPhase = .error
            trace(op, "failed", ["error": errorMessage(error)])
        }
        guard await store.isCurrentSearchTicket(ticket) else {
            trace(op, "discard-finalize-stale")
            return
        }
        isSearching = false
        if mailboxPhase != .error {
            mailboxPhase = .idle
        }
    }

    func clearSearch() async {
        _ = await store.beginSearchGeneration()
        searchQuery = ""
        isSearching = false
        if let folder = selectedFolder {
            await selectFolder(folder)
        }
    }
}
