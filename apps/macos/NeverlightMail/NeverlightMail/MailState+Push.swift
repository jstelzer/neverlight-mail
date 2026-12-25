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
        var unread: String?
        await inPushLane {
            let old: PushKeys?
            do {
                old = try self.identityToRetire()
            } catch {
                unread = String(describing: error)
                return
            }
            if let old {
                unreached = await self.store.pushUnsubscribeAll(
                    deviceClientId: old.deviceClientId, holding: self.pushPreferences.holding)
            }
            PushKeychain.delete()
            self.pushPreferences.clear()
            self.pushEarlyCodes = []
            self.pushAccounts = unreached.mapValues { .failed($0) }
            guard let old, choice == .on || !unreached.isEmpty else { return }
            self.pushPreferences.leftover = Set(unreached.keys)
            do {
                try PushKeychain.store(PushKeys.generate(installId: old.installId))
            } catch {
                keyFailure = String(describing: error)
            }
        }
        if let unread {
            pushPhase = .failed("Nothing was reset: the push keys couldn't be read: \(unread)")
            return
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
            let install = try PushKeychain.loadOrCreate()
            let endpoint: String
            if let known = pushPreferences.endpoint(for: token) {
                endpoint = known
            } else {
                endpoint = try await PushRelay.endpoint(deviceToken: token)
                pushPreferences.remember(endpoint: endpoint, for: token)
            }
            let keys = try pushKeysForSubscribing(await store.connectedIds(), installId: install.installId)
            let states = await store.pushSubscribeAll(
                endpoint: endpoint, keys: keys, verified: pushPreferences.verified)
            record(states)
            pushPhase = .on
            await publishPushRoutes()
            for code in PushKeychain.takeVerificationCodes() { keepEarly(code) }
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
        guard let opened = try? PushKeychain.keyring()?.open(carried),
            let code = opened.code
        else { return }
        await inPushLane { await self.verifyPush(code) }
    }

    /// Send a code back to the server it came from, if that account waits
    /// for it.
    func verifyPush(_ code: PushCode) async {
        guard pushPreferences.awaits(code) else {
            // The server can push the code before its subscription's id is
            // back from the call that made it: kept until it is.
            keepEarly(code)
            return
        }
        let (accountId, id) = (code.accountId, code.subscriptionId)
        do {
            pushAccounts[accountId] = try await store.pushVerify(accountId: accountId, id: id, code: code.code)
            pushPreferences.verified[accountId] = id
            pushPreferences.pending[accountId] = nil
        } catch {
            pushAccounts[accountId] = .failed(errorMessage(error))
        }
    }

    private func keepEarly(_ code: PushCode) {
        pushEarlyCodes = PushCode.adding(code, to: pushEarlyCodes)
    }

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
        let keys: PushKeys?
        do {
            keys = try pushRoutes.identity()
        } catch  where !held {
            return  // Nothing recorded: nothing to destroy.
        }
        if let keys {
            do {
                if let pushUnsubscriber {
                    try await pushUnsubscriber(accountId, keys.deviceClientId)
                } else {
                    try await store.pushUnsubscribe(accountId: accountId, deviceClientId: keys.deviceClientId)
                }
            } catch MailStoreError.noSession where !held {
                // Never connected here, and nothing recorded: nothing to destroy.
            }
        }
        pushPreferences.forget(accountId: accountId)
        pushAccounts[accountId] = nil
        await publishPushRoutes()
        // Its key and name must be gone too, or the extension goes on using
        // them. Held until they are, so another try comes back here.
        guard held else { return }
        do {
            guard try pushRoutes.read()[accountId] == nil else { throw PushKeychain.Failure.unreadable }
        } catch {
            pushPreferences.leftover.insert(accountId)
            throw error
        }
    }

    /// The install's push keys; nil: there are none, and so no subscription.
    /// Unreadable keys are an error while any account holds one.
    private func identityToRetire() throws -> PushKeys? {
        do {
            return try pushRoutes.identity()
        } catch  where pushPreferences.holding.isEmpty {
            return nil
        }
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
    /// here is forgotten, since the new one can't reach it. Its key goes too:
    /// what it still pushes is then no account's.
    func newCredentialStored(_ accountId: String) async {
        await inPushLane {
            self.pushPreferences.forget(accountId: accountId)
            self.pushAccounts[accountId] = nil
            await self.publishPushRoutes()
        }
    }

    nonisolated static func oldSubscriptionLeft(_ failure: String) -> String {
        "The old sign-in's push subscription couldn't be removed (\(failure)). It may push to this device "
            + "alongside the new one until you revoke the old sign-in at your mail provider."
    }

    /// Codes that came before their subscription's id did.
    func verifyEarlyCodes() async {
        let early = pushEarlyCodes
        pushEarlyCodes = []
        for code in early where pushPreferences.awaits(code) { await verifyPush(code) }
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
        let found: PushKeys?
        do {
            found = try identityToRetire()
        } catch {
            pushPhase = .failed("Push is off, but its keys couldn't be read; the next connect tries again: \(error)")
            return
        }
        guard let keys = found else {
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
