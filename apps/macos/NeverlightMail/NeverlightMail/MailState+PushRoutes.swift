import Foundation

/// What the notification extension is told (#311, #365): each account's push
/// key and name, and how to ask its server about new mail.
extension MailState {
    /// A push key for every connected account, stored before any server is
    /// given it: its first push can come before the call that subscribes
    /// returns. An account with a new key had its subscription made with
    /// another: it's no longer the one to keep, so subscribing replaces it.
    /// One whose old key hasn't gone yet gets none.
    func pushKeysForSubscribing(_ connected: Set<String>, installId: String) throws -> [String: PushKeys] {
        let connected = connected.subtracting(pushPreferences.cleanup)
        // Unreadable: every account gets a new key.
        let previous = (try? pushRoutes.read()) ?? [:]
        let routes = previous.adding(connected, installId: installId)
        // First, so a crash between the two leaves nothing marked as kept.
        for id in connected where routes[id] != previous[id] { pushPreferences.supersede(accountId: id) }
        try pushRoutes.publish(routes, over: previous)
        return routes.filter { connected.contains($0.key) }.compactMapValues { $0.keys(installId: installId) }
    }

    /// Delete the keys and shared credentials that must go (`cleanup`). An
    /// error: they're still to go, and the next step or start tries again.
    func finishPushCleanup() throws {
        let accounts = pushPreferences.cleanup
        guard !accounts.isEmpty else { return }
        try pushRoutes.drop(accounts)
        pushPreferences.cleanup = []
    }

    /// Tell the notification extension every account holding a subscription,
    /// connected or not, by its name now. A failure is shown, and leaves no
    /// account named and no credential shared.
    func publishPushRoutes() async {
        do {
            try finishPushCleanup()
            let previous = try pushRoutes.read()
            let labels = Dictionary(accounts.map { ($0.id, $0.label) }, uniquingKeysWith: { first, _ in first })
            try pushRoutes.publish(
                previous.kept(holding: pushPreferences.holding, labels: labels), over: previous)
        } catch {
            try? pushRoutes.invalidate()
            if pushPreferences.choice == .on { pushPhase = .failed("Banners can't name the account: \(error)") }
            return
        }
        await shareInboxChecks()
    }

    /// Give the notification extension what it needs to ask each account's
    /// server where new mail went (#365): only while push is on, for accounts
    /// holding a subscription; rewritten only when it changed (a renewed
    /// token, a new account); deleted while push is off. Runs in the push
    /// lane, so turning push off, which deletes it, can't be undone by a
    /// write under way.
    func shareInboxChecks() async {
        guard pushPreferences.choice == .on else {
            // Turning it off deletes them and says so if it can't.
            try? PushKeychain.deleteInboxChecks()
            return
        }
        let accesses = await store.pushAccesses()
        let holding = pushPreferences.holding.subtracting(pushPreferences.cleanup)
        let fresh: [PushCheck] = accounts.compactMap { account in
            guard holding.contains(account.id), let access = accesses[account.id],
                let inbox = foldersByAccount[account.id]?.first(where: { $0.role == "inbox" })
            else { return nil }
            return PushCheck(
                appAccountId: account.id,
                apiUrl: access.apiUrl,
                accountId: access.accountId,
                inboxId: inbox.mailboxId,
                authorization: access.authorization,
                validUntil: access.validUntil
            )
        }
        if PushKeychain.whenUnchecked() != pushPreferences.whenUnchecked {
            do {
                try PushKeychain.setWhenUnchecked(pushPreferences.whenUnchecked)
            } catch {
                pushPhase = .failed("Notifications can't keep your choice for mail they couldn't check: \(error)")
            }
        }
        let previous = PushKeychain.inboxChecks()
        let checks = PushCheck.merged(previous: previous, fresh: fresh, holding: holding)
        guard checks != previous else { return }
        do {
            try PushKeychain.setInboxChecks(checks)
        } catch {
            // What's stored may be an old credential or a removed account's.
            try? PushKeychain.deleteInboxChecks()
            pushPhase = .failed("Notifications can't tell new Inbox mail from mail filed elsewhere: \(error)")
        }
    }

    /// The user's choice for a check that couldn't be made; reaches the
    /// extension with the checks.
    func requestWhenUnchecked(_ choice: InboxCheck.WhenUnchecked) {
        guard choice != pushPreferences.whenUnchecked else { return }
        pushPreferences.whenUnchecked = choice
        requestShareInboxChecks()
    }

    func requestShareInboxChecks() {
        Task {
            await inPushLane {
                switch self.pushPreferences.choice {
                case .on: await self.publishPushRoutes()
                case .off: await self.shareInboxChecks()
                }
            }
        }
    }
}
