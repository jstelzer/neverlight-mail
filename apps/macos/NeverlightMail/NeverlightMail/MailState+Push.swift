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
extension MailState {
    func requestPushChoice(_ choice: PushChoice) {
        Task {
            switch choice {
            case .on: await turnPushOn()
            case .off: await turnPushOff()
            }
        }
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
        await removePushSubscriptions()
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
            await removePushSubscriptions()
        }
    }

    /// The system gave this device's APNs token: get the relay endpoint for
    /// it and subscribe every account there.
    func pushTokenArrived(_ token: Data) async {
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
        guard let carried, let body = Base64URL.decode(carried),
            let keys = try? PushKeychain.load(),
            let plain = try? WebPush.decrypt(body, keys: keys),
            let notice = try? JSONSerialization.jsonObject(with: plain) as? [String: Any],
            notice["@type"] as? String == "PushVerification",
            let id = notice["pushSubscriptionId"] as? String,
            let code = notice["verificationCode"] as? String
        else { return }
        await verifyPush(id: id, code: code)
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
    /// server would keep pushing for it.
    func removePushSubscription(accountId: String) async {
        guard let keys = try? PushKeychain.load() else { return }
        try? await store.pushUnsubscribe(accountId: accountId, deviceClientId: keys.deviceClientId)
        pushPreferences.verified[accountId] = nil
        pushAccounts[accountId] = nil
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
        var verified: [String: String] = [:]
        var pending: [String: String] = [:]
        for (accountId, state) in states {
            switch state {
            case .subscribed(let id): verified[accountId] = id
            case .awaitingVerification(let id): pending[id] = accountId
            case .failed: break
            }
        }
        pushPreferences.verified = verified
        pushPreferences.pending = pending
    }

    /// Destroy this install's subscriptions everywhere. Keys and bookkeeping
    /// are forgotten only once every account is done: one that can't be
    /// reached is tried again after the next connect.
    private func removePushSubscriptions() async {
        guard let keys = try? PushKeychain.load() else {
            pushPreferences.clear()
            pushAccounts = [:]
            pushPhase = .off
            return
        }
        let failed = await store.pushUnsubscribeAll(deviceClientId: keys.deviceClientId)
        pushAccounts = failed.mapValues { .failed($0) }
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
