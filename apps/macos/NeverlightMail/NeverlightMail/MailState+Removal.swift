import Foundation

extension MailState {
    /// Take a removed account off the screen and drop its session, whatever
    /// the next connect finds. Work already under way for it is stopped or,
    /// if it can't be, keeps nothing (`removedAccounts`).
    func forgetAccount(_ accountId: String) async {
        removedAccounts.insert(accountId)
        for tasks in [reconnectTasks, syncRetryTasks, outboxDrainTasks, backfillTasks] {
            tasks[accountId]?.cancel()
        }
        reconnectTasks[accountId] = nil
        syncRetryTasks[accountId] = nil
        outboxDrainTasks[accountId] = nil
        backfillTasks[accountId] = nil
        await store.forget(accountId)
        // Also ends a search, which can list any account's mail.
        await cancelInFlightOperations()
        diagnosticsSessionCount = await store.sessionCount()

        // Nothing below waits: no other work sees half of it.
        accounts.removeAll { $0.id == accountId }
        foldersByAccount[accountId] = nil
        outboxByAccount[accountId] = nil
        autoReplyByAccount[accountId] = nil
        maskedByAccount[accountId] = nil
        maskedReads[accountId] = nil
        contactsOffered.remove(accountId)
        syncRetries[accountId] = nil
        pushAccounts[accountId] = nil
        serverSubscriptions[accountId] = nil
        sortingRules = .notChecked
        ruleAccounts.removeAll { $0.id == accountId }
        closeSheets(of: accountId)

        if mailboxQuestion?.accountId == accountId { mailboxQuestion = nil }
        if selectedFolder?.accountId == accountId { selectedFolder = nil }
        if outboxAccount == accountId { outboxAccount = nil }
        if selectedMessage?.accountId == accountId
            || conversation.contains(where: { $0.message.accountId == accountId })
        {
            selectedMessage = nil
            clearConversation()
            pruneInlineOriginals()
        }
        messages.removeAll { $0.accountId == accountId }
        if messages.isEmpty { hasMoreThreads = false }
        if accounts.isEmpty { stopBackgroundRefresh() }
        actionRetry = nil
        updateApplicationBadge()
    }

    private func closeSheets(of accountId: String) {
        if autoReplySheet?.accountId == accountId { autoReplySheet = nil }
        if maskedEmailSheet?.accountId == accountId { maskedEmailSheet = nil }
        if contactsSheet?.accountId == accountId { contactsSheet = nil }
        if originalSheet?.accountId == accountId { originalSheet = nil }
        if folderSheet?.accountId == accountId { folderSheet = nil }
        if folderToDelete?.accountId == accountId { folderToDelete = nil }
        // Its drafts went with it; there is nothing to save this one to.
        if composeAccountId == accountId {
            draftSaveTask?.cancel()
            draftSaveTask = nil
            composeDraftId = nil
            isComposing = false
        }
    }
}
