import Foundation

/// Taking push away: from one account (removed, or signed in anew), or from
/// all (turned off, or reset).
///
/// Two steps, each kept in `PushPreferences` until it's done, so a restart
/// goes on where this stopped: the subscription is destroyed at its server
/// (`holding`), which needs a session; then its key and shared credential
/// leave the keychain (`cleanup`), which doesn't. A keychain that can't be
/// read or refuses to delete is a failure, never an empty one.
extension MailState {
    nonisolated static let pushPaused = PushAccountState.failed(
        "Paused: the keychain won't delete the account's old push key. Notifications from its old sign-in may "
            + "continue until that works. The next connect tries again.")

    /// Before an account is removed: its subscription goes first, or its
    /// server would keep pushing for it after its credentials are gone. A
    /// failure stops the removal; nil when there was nothing to destroy or
    /// it's destroyed.
    func removePushSubscription(accountId: String) async -> String? {
        var failure: String?
        await inPushLane {
            do {
                try await self.retirePush(of: accountId)
            } catch {
                failure = errorMessage(error)
            }
        }
        return failure
    }

    private func retirePush(of accountId: String) async throws {
        let held = pushPreferences.holding.contains(accountId)
        // In `cleanup` alone, its subscription is known to be gone.
        if held || !pushPreferences.cleanup.contains(accountId) {
            let keys: PushKeys?
            do {
                keys = try pushRoutes.identity()
            } catch  where !held {
                return  // Nothing recorded: nothing to destroy.
            }
            if let keys {
                do {
                    try await unsubscribe(accountId, keys)
                } catch MailStoreError.noSession where !held {
                    // Never connected here, and nothing recorded: nothing to destroy.
                }
            }
            pushPreferences.retire(accountId: accountId)
        }
        pushAccounts[accountId] = nil
        try finishPushCleanup()
        await publishPushRoutes()
    }

    private func unsubscribe(_ accountId: String, _ keys: PushKeys) async throws {
        if let pushUnsubscriber {
            try await pushUnsubscriber(accountId, keys.deviceClientId)
        } else {
            try await store.pushUnsubscribe(accountId: accountId, deviceClientId: keys.deviceClientId)
        }
    }

    /// Before an account's credential is replaced (#366). A subscription
    /// belongs to the credential that made it (RFC 8620 §7.2): the new one
    /// can't see or destroy it, and it would push to this device until the
    /// old sign-in is revoked at the provider. So it's destroyed with the old
    /// credential while that still works. This never stops the sign-in (a
    /// rejected credential is a common reason for one): a failure is returned
    /// to be shown, and the account gets a new key, even if the app quits
    /// before `newCredentialStored`. It's still held until then, so a save
    /// that fails leaves the old one's subscription known here.
    func releasePushSubscription(beforeReplacing accountId: String) async -> String? {
        guard let failure = await removePushSubscription(accountId: accountId) else { return nil }
        guard pushPreferences.holding.contains(accountId) else {
            // Destroyed; only its key is left, which `newCredentialStored` shows.
            return pushPreferences.cleanup.contains(accountId) ? nil : Self.oldSubscriptionLeft(failure)
        }
        pushPreferences.rotate(accountId: accountId)
        return Self.oldSubscriptionLeft(failure)
    }

    /// The new credential is stored: what the old one's subscription left
    /// here is forgotten, since the new one can't reach it. Its key goes too:
    /// what it still pushes is then no account's. Until the key has gone the
    /// account isn't subscribed again.
    func newCredentialStored(_ accountId: String) async {
        await inPushLane {
            let prefs = self.pushPreferences
            let known = prefs.holding.contains(accountId) || (try? self.pushRoutes.read())?[accountId] != nil
            if known || prefs.choice == .on { prefs.retire(accountId: accountId) }
            self.pushAccounts[accountId] = nil
            await self.publishPushRoutes()
            if prefs.cleanup.contains(accountId) { self.pushAccounts[accountId] = Self.pushPaused }
        }
    }

    nonisolated static func oldSubscriptionLeft(_ failure: String) -> String {
        "The old sign-in's push subscription couldn't be removed (\(failure)). It may push to this device "
            + "alongside the new one until you revoke the old sign-in at your mail provider."
    }

    // MARK: - Every account

    /// Destroy this install's subscriptions everywhere, then its keys. An
    /// account that can't be reached, and anything the keychain won't delete,
    /// is tried again after the next connect.
    func removePushSubscriptions() async {
        let keys: PushKeys?
        do {
            keys = try pushRoutes.identity()
        } catch {
            pushPhase =
                pushWasUsed
                ? .failed("Push is off, but its keys couldn't be read; the next connect tries again: \(error)") : .off
            return
        }
        guard keys != nil || pushWasUsed else {
            pushPhase = .off
            return
        }
        // The credentials shared with the extension (#365) and the accounts'
        // keys go first, whatever the unsubscribe below manages.
        rotateEveryPushKey()
        try? finishPushCleanup()  // The wipe below, or the next connect, tries again.
        let failed = await unsubscribeEverywhere(keys)
        guard failed.isEmpty else {
            pushPhase = .failed(
                "Push is off, but some accounts couldn't be told yet; they'll be told after the next connect.")
            return
        }
        do {
            try pushRoutes.wipe(nil)
        } catch {
            pushPhase = .failed("Push is off, but its keys couldn't be deleted; the next connect tries again: \(error)")
            return
        }
        pushPreferences.clear()
        pushEarlyCodes = []
        pushPhase = .off
    }

    /// Whether anything of push may be left here.
    private var pushWasUsed: Bool {
        pushPreferences.wiping || !pushPreferences.holding.isEmpty || !pushPreferences.cleanup.isEmpty
    }

    private func rotateEveryPushKey() {
        pushPreferences.wiping = true
        for id in pushPreferences.holding.union(accounts.map(\.id)) { pushPreferences.rotate(accountId: id) }
    }

    /// Every connected account and every one holding a subscription; those
    /// that failed, with why. One not connected has failed: it's still there.
    private func unsubscribeEverywhere(_ keys: PushKeys?) async -> [String: String] {
        var failed: [String: String] = [:]
        if let keys {
            for id in pushPreferences.holding.union(await store.connectedIds()) {
                do {
                    try await unsubscribe(id, keys)
                } catch {
                    failed[id] = errorMessage(error)
                }
            }
        }
        for id in pushPreferences.holding where failed[id] == nil { pushPreferences.forget(accountId: id) }
        pushAccounts = failed.mapValues { .failed($0) }
        return failed
    }

    /// Start over: destroy this install's subscriptions on every account
    /// that can be reached, forget everything kept on this device (keys,
    /// account names, codes, subscription ids, the relay endpoint), and, if
    /// push is on, subscribe again with new keys. An account that can't be
    /// reached keeps its old subscription until it's next told: the install
    /// id is kept for that, so the next subscribe there replaces it.
    func resetPush() async {
        pushPhase = .resetting
        var failure: String?
        await inPushLane { failure = await self.forgetPush() }
        if let failure {
            pushPhase = .failed(failure)
        } else if pushPreferences.choice == .on {
            pushPhase = .starting
            Self.registerForRemotePushes()
        } else {
            pushPhase = .off
        }
    }

    /// What a reset couldn't do; nil: nothing.
    private func forgetPush() async -> String? {
        let old: PushKeys?
        do {
            old = try pushRoutes.identity()
        } catch {
            return "Nothing was reset: the push keys couldn't be read: \(error)"
        }
        rotateEveryPushKey()
        let unreached = await unsubscribeEverywhere(old)
        let kept = pushPreferences.choice == .on || !unreached.isEmpty
        do {
            try pushRoutes.wipe(kept ? old.map { PushKeys.generate(installId: $0.installId) } : nil)
        } catch {
            // Every account is still to get a new key (`cleanup`).
            return "The reset isn't finished: the keychain won't replace the push keys. Try again: \(error)"
        }
        pushPreferences.clear()
        pushEarlyCodes = []
        pushPreferences.leftover = Set(unreached.keys)
        guard pushPreferences.choice == .off, !unreached.isEmpty else { return nil }
        return "Reset, but some accounts couldn't be told yet; they'll be told after the next connect."
    }
}
