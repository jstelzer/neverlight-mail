import UserNotifications
import os

/// Rewrites a push from the relay (#311) before it's shown. The relay sends
/// a generic banner and the notice encrypted to this install (`nl.c`); this
/// decrypts it with the keys in the shared keychain, and names the account
/// whose key opened it. Opened with the key every account shared up to v0.9.2,
/// it's nobody's: a plain banner, and no server is asked.
/// A verification code is kept for the app to send back. A push that can't
/// be read keeps the relay's banner. Every push is logged (#366: category
/// push), with its APNs id, so a banner shown twice can be traced.
///
/// New mail is checked with the account's server first (#365, `InboxCheck`):
/// a banner sounds only for new, unread Inbox mail; mail filed elsewhere, and
/// a check that couldn't be made, are listed silently. A delivery told again
/// keeps the loudness its first banner had.
final class NotificationService: UNNotificationServiceExtension {
    override func didReceive(
        _ request: UNNotificationRequest,
        withContentHandler contentHandler: @escaping (UNNotificationContent) -> Void
    ) {
        let push = request.identifier
        let keyring = try? PushKeychain.keyring()
        let reading = PushReading(request.content.userInfo, keyring: { keyring })
        PushReading.log.notice("push \(push, privacy: .public): \(reading.logText, privacy: .public)")
        guard case .read(let notice, let account) = reading,
            let content = request.content.mutableCopy() as? UNMutableNotificationContent
        else {
            contentHandler(request.content)
            return
        }
        if let code = PushKeyring.Opened(notice: notice, account: account).code {
            // Nowhere to show a failure here. A code not kept leaves the
            // subscription unverified, and the app's next subscribe replaces it.
            try? PushKeychain.stashVerification(code)
        }
        let routes = keyring?.routes ?? [:]
        let banner = PushBanner(notice, account: account, label: account.flatMap { routes[$0]?.label })
        content.title = banner.title
        content.body = banner.body
        content.threadIdentifier = banner.thread
        guard case .newMail = notice else {
            contentHandler(content)
            return
        }
        var level: InboxCheck.Level?
        // Every new-mail banner is marked, so opening the app can clear it.
        content.userInfo[PushRepeat.key] = ""
        if let delivery = PushRepeat.delivery(notice, account: account) {
            content.userInfo[PushRepeat.key] = delivery
            let repeats = Self.shown(delivery)
            if !repeats.isEmpty {
                UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: repeats.map(\.id))
                level = repeats.contains { $0.level == .active } ? .active : .passive
                PushReading.log.notice(
                    "push \(push, privacy: .public): a repeat; \(repeats.count) banner(s) replaced")
            }
        }
        let decided = level ?? Self.check(notice, from: account, accounts: Set(routes.keys), push: push)
        content.interruptionLevel = decided == .active ? .active : .passive
        contentHandler(content)
    }

    /// Check the account the notice is from; remember what was found.
    private static func check(_ notice: PushNotice, from account: String?, accounts: Set<String>, push: String)
        -> InboxCheck.Level
    {
        let before = PushKeychain.inboxSeen()
        var seen = before
        let outcome = InboxCheck.check(
            notice, from: account, checks: PushKeychain.inboxChecks(), accounts: accounts, seen: &seen, now: Date(),
            fetch: fetch)
        PushReading.log.notice("push \(push, privacy: .public): \(outcome.logText, privacy: .public)")
        // Not kept: the next check looks again from the last one kept.
        if seen != before { try? PushKeychain.setInboxSeen(seen) }
        return outcome.level(PushKeychain.whenUnchecked())
    }

    /// One request, waited on at most 12 s; no redirects followed (a
    /// credential never follows one off its origin, as in core).
    private static func fetch(_ request: URLRequest) -> Result<(Data, Int), InboxCheck.Failure> {
        let result = OSAllocatedUnfairLock<Result<(Data, Int), InboxCheck.Failure>?>(initialState: nil)
        let done = DispatchSemaphore(value: 0)
        let task = session.dataTask(with: request) { data, response, error in
            let answer: Result<(Data, Int), InboxCheck.Failure>
            if let error {
                answer = .failure(InboxCheck.Failure(reason: error.localizedDescription))
            } else if let http = response as? HTTPURLResponse {
                answer = .success((data ?? Data(), http.statusCode))
            } else {
                answer = .failure(InboxCheck.Failure(reason: "no answer"))
            }
            result.withLock { $0 = answer }
            done.signal()
        }
        task.resume()
        guard done.wait(timeout: .now() + 12) == .success else {
            task.cancel()
            return .failure(InboxCheck.Failure(reason: "no answer in time"))
        }
        return result.withLock { $0 } ?? .failure(InboxCheck.Failure(reason: "no answer"))
    }

    private static let session: URLSession = {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.httpCookieStorage = nil
        configuration.urlCache = nil
        return URLSession(configuration: configuration, delegate: NoRedirects(), delegateQueue: nil)
    }()

    /// The banners already shown for `delivery` and how loud each was. Waits
    /// for the system's answer at most 2 s; none if it hasn't come.
    private static func shown(_ delivery: String) -> [(id: String, level: InboxCheck.Level)] {
        let found = OSAllocatedUnfairLock<[(id: String, level: InboxCheck.Level)]>(initialState: [])
        let done = DispatchSemaphore(value: 0)
        UNUserNotificationCenter.current().getDeliveredNotifications { delivered in
            let ids = Set(
                PushRepeat.shown(
                    delivery, in: delivered.map { ($0.request.identifier, $0.request.content.userInfo) }))
            let shown = delivered.filter { ids.contains($0.request.identifier) }.map {
                (
                    id: $0.request.identifier,
                    level: $0.request.content.interruptionLevel == .passive ? InboxCheck.Level.passive : .active
                )
            }
            found.withLock { $0 = shown }
            done.signal()
        }
        _ = done.wait(timeout: .now() + 2)
        return found.withLock { $0 }
    }
}

/// Refuses every redirect: the request carries the account's credential.
private final class NoRedirects: NSObject, URLSessionTaskDelegate, Sendable {
    func urlSession(
        _ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
        newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void
    ) {
        completionHandler(nil)
    }
}
