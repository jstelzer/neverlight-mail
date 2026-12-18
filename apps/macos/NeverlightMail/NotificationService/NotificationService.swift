import UserNotifications

/// Rewrites a push from the relay (#311) before it's shown. The relay sends
/// a generic banner and the notice encrypted to this install (`nl.c`); this
/// decrypts it with the keys in the shared keychain and names the account.
/// A verification code is kept for the app to send back. A push that can't
/// be read keeps the relay's banner.
final class NotificationService: UNNotificationServiceExtension {
    override func didReceive(
        _ request: UNNotificationRequest,
        withContentHandler contentHandler: @escaping (UNNotificationContent) -> Void
    ) {
        guard let content = request.content.mutableCopy() as? UNMutableNotificationContent,
            let keys = try? PushKeychain.load(),
            let notice = PushNotice(carried: PushNotice.carried(in: request.content.userInfo), keys: keys)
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
        contentHandler(content)
    }
}
