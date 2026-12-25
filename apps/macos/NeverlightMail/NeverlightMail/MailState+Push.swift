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
        pushPreferences.wiping = true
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
            // What can't be deleted now keeps its account out of this pass.
            try? finishPushCleanup()
            let connected = await store.connectedIds()
            let keys = try pushKeysForSubscribing(connected, installId: install.installId)
            var states = await store.pushSubscribeAll(
                endpoint: endpoint, keys: keys, verified: pushPreferences.verified)
            for id in pushPreferences.cleanup.intersection(connected) { states[id] = Self.pushPaused }
            record(states)
            pushPhase = .on
            await publishPushRoutes()
            do {
                for code in try PushKeychain.codes.take() { keepEarly(code) }
            } catch {
                pushPhase = .failed(
                    "Codes that finish subscribing couldn't be read; the next connect tries again: \(error)")
            }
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

    static func registerForRemotePushes() {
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
