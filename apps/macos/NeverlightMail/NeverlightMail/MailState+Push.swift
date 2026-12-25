import Foundation
import UserNotifications

#if os(macOS)
import AppKit
#else
import UIKit
#endif

/// Push through the APNs relay (#311): opt-in, from Settings. On, every
/// account subscribes for new mail at the relay endpoint for this device;
/// each server pushes its verification code, which the app sends back.
/// Off, every subscription this install made is destroyed and its keys
/// forgotten.
///
/// Every step runs in one lane (`inPushLane`), in order: turning push off
/// waits for a subscribe already under way, then destroys what it made.
extension MailState {
    func requestPushChoice(_ choice: PushChoice) {
        Task {
            switch choice {
            case .on: await turnPushOn()
            case .off: await turnPushOff()
            }
        }
    }

    /// Start over: destroy this install's subscriptions on every account
    /// that can be reached, forget everything kept on this device (keys,
    /// account names, codes, subscription ids, the relay endpoint), and, if
    /// push is on, subscribe again with new keys. An account that can't be
    /// reached keeps its old subscription until it's next told: the install
    /// id is kept for that, so the next subscribe there replaces it.
    func resetPush() async {
        let choice = pushPreferences.choice
        pushPhase = .resetting
        var unreached: [String: String] = [:]
        var keyFailure: String?
        await inPushLane {
            let old = try? PushKeychain.load()
            if let old {
                unreached = await self.store.pushUnsubscribeAll(
                    deviceClientId: old.deviceClientId, holding: self.pushPreferences.holding)
            }
            PushKeychain.delete()
            self.pushPreferences.clear()
            self.pushEarlyCodes = [:]
            self.pushAccounts = unreached.mapValues { .failed($0) }
            guard let old, choice == .on || !unreached.isEmpty else { return }
            self.pushPreferences.leftover = Set(unreached.keys)
            do {
                try PushKeychain.store(PushKeys.generate(installId: old.installId))
            } catch {
                keyFailure = String(describing: error)
            }
        }
        if let keyFailure {
            pushPhase = .failed("Reset, but new push keys couldn't be stored: \(keyFailure)")
            return
        }
        switch choice {
        case .on:
            pushPhase = .starting
            Self.registerForRemotePushes()
        case .off:
            pushPhase =
                unreached.isEmpty
                ? .off
                : .failed(
                    "Reset, but some accounts couldn't be told yet; they'll be told after the next connect.")
        }
    }

    func requestPushReset() {
        Task { await resetPush() }
    }

    /// Run `work` after every push step asked for before it.
    func inPushLane(_ work: @escaping @MainActor () async -> Void) async {
        let previous = pushLane
        let task = Task { @MainActor in
            await previous?.value
            await work()
        }
        pushLane = task
        await task.value
    }

    func turnPushOn() async {
        await requestNotificationPermission()
        guard await notificationsEnabled() else {
            pushPhase = .failed("Notifications are off for Neverlight Mail in System Settings.")
            return
        }
        pushPreferences.choice = .on
        pushPhase = .starting
        Self.registerForRemotePushes()
    }

    func turnPushOff() async {
        pushPreferences.choice = .off
        pushPhase = .stopping
        Self.unregisterForRemotePushes()
        await inPushLane { await self.removePushSubscriptions() }
    }

    /// After every connect: subscribe again if push is on (a new account, a
    /// new token, a subscription to extend), or finish removing it if it was
    /// turned off while an account couldn't be reached.
    func startPushIfChosen() async {
        switch pushPreferences.choice {
        case .on:
            if pushPhase == .off { pushPhase = .starting }
            Self.registerForRemotePushes()
        case .off:
            guard (try? PushKeychain.load()) != nil else {
                pushPhase = .off
                return
            }
            await inPushLane { await self.removePushSubscriptions() }
        }
    }

    /// The system gave this device's APNs token: get the relay endpoint for
    /// it and subscribe every account there.
    func pushTokenArrived(_ token: Data) async {
        await inPushLane { await self.subscribeAll(token: token) }
    }

    private func subscribeAll(token: Data) async {
        guard pushPreferences.choice == .on else { return }
        do {
            let keys = try PushKeychain.loadOrCreate()
            let endpoint: String
            if let known = pushPreferences.endpoint(for: token) {
                endpoint = known
            } else {
                endpoint = try await PushRelay.endpoint(deviceToken: token)
                pushPreferences.remember(endpoint: endpoint, for: token)
            }
            let states = await store.pushSubscribeAll(
                endpoint: endpoint, keys: keys, verified: pushPreferences.verified)
            record(states)
            pushPhase = .on
            await nameAccountsForBanners()
            pushEarlyCodes.merge(PushKeychain.takeVerificationCodes()) { early, _ in early }
            await verifyEarlyCodes()
        } catch {
            pushPhase = .failed(String(describing: error))
        }
    }

    func pushRegistrationFailed(_ message: String) {
        guard pushPreferences.choice == .on else { return }
        pushPhase = .failed("This device can't receive pushes: \(message)")
    }

    /// A push the system delivered to the running app. A verification code
    /// is sent back; new mail is the app's own to show while it runs, so
    /// nothing from the relay is shown over it.
    func remotePushArrived(carried: String?) async {
        guard let keys = try? PushKeychain.load(),
            case .verification(let id, let code) = PushNotice(carried: carried, keys: keys)
        else { return }
        await inPushLane { await self.verifyPush(id: id, code: code) }
    }

    func verifyPush(id: String, code: String) async {
        let waiting = pushAccounts.first { $0.value == .awaitingVerification(id: id) }?.key
        guard let accountId = pushPreferences.pending[id] ?? waiting else {
            // The server can push the code before its subscription's id is
            // back from the call that made it: kept until it is.
            pushEarlyCodes[id] = code
            return
        }
        do {
            pushAccounts[accountId] = try await store.pushVerify(accountId: accountId, id: id, code: code)
            pushPreferences.verified[accountId] = id
            pushPreferences.pending[id] = nil
        } catch {
            pushAccounts[accountId] = .failed(errorMessage(error))
        }
    }

    /// Before an account is removed: its subscription goes first, or its
    /// server would keep pushing for it after its credentials are gone. A
    /// failure stops the removal; nil when there was nothing to destroy or
    /// it's destroyed.
    func removePushSubscription(accountId: String) async -> String? {
        var failure: String?
        await inPushLane {
            guard let keys = try? PushKeychain.load() else { return }
            do {
                try await self.store.pushUnsubscribe(accountId: accountId, deviceClientId: keys.deviceClientId)
            } catch MailStoreError.noSession where !self.pushPreferences.holding.contains(accountId) {
                // Never connected here, and nothing recorded: nothing to destroy.
            } catch {
                failure = errorMessage(error)
                return
            }
            self.pushPreferences.forget(accountId: accountId)
            self.pushAccounts[accountId] = nil
            await self.nameAccountsForBanners()
        }
        return failure
    }

    /// Before an account's credential is replaced (#366). A subscription
    /// belongs to the credential that made it (RFC 8620 §7.2): the new one
    /// can't see or destroy it, and it would push to this device until the
    /// old sign-in is revoked at the provider. So it's destroyed with the old
    /// credential while that still works. This never stops the sign-in (a
    /// rejected credential is a common reason for one): a failure is returned
    /// to be shown, and nothing is forgotten until the new credential is
    /// stored (`newCredentialStored`), so a save that fails leaves the old
    /// one's subscription still known here.
    func releasePushSubscription(beforeReplacing accountId: String) async -> String? {
        guard let failure = await removePushSubscription(accountId: accountId) else { return nil }
        return Self.oldSubscriptionLeft(failure)
    }

    /// The new credential is stored: what the old one's subscription left
    /// here is forgotten, since the new one can't reach it.
    func newCredentialStored(_ accountId: String) async {
        await inPushLane {
            self.pushPreferences.forget(accountId: accountId)
            self.pushAccounts[accountId] = nil
        }
    }

    nonisolated static func oldSubscriptionLeft(_ failure: String) -> String {
        "The old sign-in's push subscription couldn't be removed (\(failure)). It may push to this device "
            + "alongside the new one until you revoke the old sign-in at your mail provider."
    }

    /// Tell the notification extension every account holding a subscription:
    /// its name, and the id its server's notices use. One not connected
    /// counts too: its notices still come, and mustn't pass for another's.
    /// A failure is shown: banners would say only "Neverlight Mail".
    private func nameAccountsForBanners() async {
        let serverIds = await store.pushServerAccountIds()
        let previous = PushKeychain.pushedAccounts()
        let pushed = PushedAccounts.merged(
            previous: previous, holding: pushPreferences.holding, serverIds: serverIds,
            labels: Dictionary(accounts.map { ($0.id, $0.label) }, uniquingKeysWith: { first, _ in first }))
        do {
            try PushKeychain.setPushedAccounts(pushed)
        } catch {
            pushPhase = .failed("Banners can't name the account: \(error)")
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
            PushKeychain.deleteInboxChecks()
            return
        }
        let accesses = await store.pushAccesses()
        let holding = pushPreferences.holding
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
                // An account that connected since has its server's id now.
                case .on: await self.nameAccountsForBanners()
                case .off: await self.shareInboxChecks()
                }
            }
        }
    }

    /// Codes that came before their subscription's id did.
    private func verifyEarlyCodes() async {
        let early = pushEarlyCodes
        pushEarlyCodes = [:]
        for (id, code) in early where pushPreferences.pending[id] != nil {
            await verifyPush(id: id, code: code)
        }
    }

    private func record(_ states: [String: PushAccountState]) {
        pushAccounts = states
        pushPreferences.record(states)
    }

    /// Destroy this install's subscriptions everywhere. Keys and bookkeeping
    /// are forgotten only once every account is done: one that can't be
    /// reached is tried again after the next connect.
    private func removePushSubscriptions() async {
        // The credentials shared with the extension (#365) go first, whatever
        // the unsubscribe below manages.
        PushKeychain.deleteInboxChecks()
        guard let keys = try? PushKeychain.load() else {
            pushPreferences.clear()
            pushAccounts = [:]
            pushPhase = .off
            return
        }
        let failed = await store.pushUnsubscribeAll(
            deviceClientId: keys.deviceClientId, holding: pushPreferences.holding)
        pushAccounts = failed.mapValues { .failed($0) }
        for accountId in pushPreferences.holding where failed[accountId] == nil {
            pushPreferences.forget(accountId: accountId)
        }
        guard failed.isEmpty else {
            pushPhase = .failed(
                "Push is off, but some accounts couldn't be told yet; they'll be told after the next connect.")
            return
        }
        PushKeychain.delete()
        pushPreferences.clear()
        pushPhase = .off
    }

    private static func registerForRemotePushes() {
        #if os(macOS)
        NSApplication.shared.registerForRemoteNotifications()
        #else
        UIApplication.shared.registerForRemoteNotifications()
        #endif
    }

    private static func unregisterForRemotePushes() {
        #if os(macOS)
        NSApplication.shared.unregisterForRemoteNotifications()
        #else
        UIApplication.shared.unregisterForRemoteNotifications()
        #endif
    }
}
