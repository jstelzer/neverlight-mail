import UserNotifications
import os

/// Rewrites a push from the relay (#311) before it's shown. The relay sends
/// a generic banner and the notice encrypted to this install (`nl.c`); this
/// decrypts it with the keys in the shared keychain and names the account.
/// A verification code is kept for the app to send back. A push that can't
/// be read keeps the relay's banner. Every push is logged (#366: category
/// push), with its APNs id, so a banner shown twice can be traced.
final class NotificationService: UNNotificationServiceExtension {
    override func didReceive(
        _ request: UNNotificationRequest,
        withContentHandler contentHandler: @escaping (UNNotificationContent) -> Void
    ) {
        let reading = PushReading(request.content.userInfo, keys: PushKeychain.load)
        PushReading.log.notice(
            "push \(request.identifier, privacy: .public): \(reading.logText, privacy: .public)")
        guard case .read(let notice) = reading,
            let content = request.content.mutableCopy() as? UNMutableNotificationContent
        else {
            contentHandler(request.content)
            return
        }
        if case .verification(let id, let code) = notice {
            // Nowhere to show a failure here. A code not kept leaves the
            // subscription unverified, and the app's next subscribe replaces it.
            try? PushKeychain.stashVerification(id: id, code: code)
        }
        let banner = PushBanner(notice, names: PushKeychain.accountNames())
        content.title = banner.title
        content.body = banner.body
        content.threadIdentifier = banner.thread
        if let delivery = PushRepeat.delivery(notice) {
            content.userInfo[PushRepeat.key] = delivery
            let repeats = Self.shown(delivery)
            if !repeats.isEmpty {
                UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: repeats)
                PushReading.log.notice(
                    "push \(request.identifier, privacy: .public): a repeat; \(repeats.count) banner(s) replaced")
            }
        }
        contentHandler(content)
    }

    /// The banners already shown for `delivery`. Waits for the system's
    /// answer at most 2 s; none if it hasn't come (a repeat then shows).
    private static func shown(_ delivery: String) -> [String] {
        let found = OSAllocatedUnfairLock<[String]>(initialState: [])
        let done = DispatchSemaphore(value: 0)
        UNUserNotificationCenter.current().getDeliveredNotifications { delivered in
            let ids = PushRepeat.shown(
                delivery, in: delivered.map { ($0.request.identifier, $0.request.content.userInfo) })
            found.withLock { $0 = ids }
            done.signal()
        }
        _ = done.wait(timeout: .now() + 2)
        return found.withLock { $0 }
    }
}
