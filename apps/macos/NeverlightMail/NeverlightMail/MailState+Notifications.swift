import Foundation
import UserNotifications

#if os(macOS)
import AppKit
#elseif os(iOS)
import BackgroundTasks
import UIKit
#endif

extension MailState {
    func requestNotificationPermission() async {
        let center = UNUserNotificationCenter.current()
        let current = await center.notificationSettings()
        diagnosticsNotificationStatus = authorizationStatusText(current.authorizationStatus)
        switch current.authorizationStatus {
        case .notDetermined:
            _ = try? await center.requestAuthorization(options: [.alert, .badge, .sound])
            let updated = await center.notificationSettings()
            diagnosticsNotificationStatus = authorizationStatusText(updated.authorizationStatus)
            if updated.authorizationStatus == .denied {
                Self.logger.info("Notifications denied by user")
            }
        case .denied:
            Self.logger.info("Notifications already denied")
        case .authorized, .provisional, .ephemeral:
            break
        @unknown default:
            break
        }
    }

    func notificationsEnabled() async -> Bool {
        let settings = await UNUserNotificationCenter.current().notificationSettings()
        diagnosticsNotificationStatus = authorizationStatusText(settings.authorizationStatus)
        switch settings.authorizationStatus {
        case .authorized, .provisional, .ephemeral:
            return true
        case .notDetermined, .denied:
            return false
        @unknown default:
            return false
        }
    }

    func refreshDiagnosticsSnapshot() async {
        diagnosticsSessionCount = await store.sessionCount()
        let settings = await UNUserNotificationCenter.current().notificationSettings()
        diagnosticsNotificationStatus = authorizationStatusText(settings.authorizationStatus)
        diagnosticsBundleId = Bundle.main.bundleIdentifier ?? "-"
        diagnosticsAppVersion = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "-"
        diagnosticsBuildNumber = Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? "-"
        #if os(macOS)
        diagnosticsSandboxed = ProcessInfo.processInfo.environment["APP_SANDBOX_CONTAINER_ID"] == nil ? "false" : "true"
        #else
        diagnosticsSandboxed = "true"
        #endif
    }

    func authorizationStatusText(_ status: UNAuthorizationStatus) -> String {
        switch status {
        case .notDetermined: return "notDetermined"
        case .denied: return "denied"
        case .authorized: return "authorized"
        case .provisional: return "provisional"
        case .ephemeral: return "ephemeral"
        @unknown default: return "unknown"
        }
    }

    /// Compare current unread counts to snapshot, notify if new mail arrived
    /// A banner for new mail the refresh found. An account whose server
    /// pushes new mail (#311) is left out: the push has its banner, so two
    /// would show, whether or not the app is running or in front.
    func checkAndNotifyNewMail() async {
        guard bannerChoice == .on, await notificationsEnabled() else { return }
        let delta = await store.unreadDeltaSinceBaseline(skipping: pushPreferences.pushedAccounts)
        await Self.notify(delta)
    }

    static func notify(_ delta: MailStoreUnreadDelta) async {
        guard delta.totalNew > 0 else { return }
        let content = UNMutableNotificationContent()
        content.sound = .default
        content.title = "New Mail"
        if delta.inboxNew > 0 {
            content.body =
                delta.inboxNew == 1
                ? "1 new message in Inbox"
                : "\(delta.inboxNew) new messages in Inbox"
        } else {
            content.body = "\(delta.totalNew) new message\(delta.totalNew == 1 ? "" : "s")"
        }
        // The badge: unread across every inbox.
        content.badge = NSNumber(value: delta.totalInboxUnread)
        let request = UNNotificationRequest(identifier: UUID().uuidString, content: content, trigger: nil)
        // Beside the pushes' lines (#366): a banner the app posts itself.
        PushReading.log.notice(
            "app banner \(request.identifier, privacy: .public): \(delta.inboxNew) new in Inbox, \(delta.totalNew) in all"
        )
        try? await UNUserNotificationCenter.current().add(request)
    }

    func totalInboxUnread() -> Int {
        foldersByAccount.values.flatMap { $0 }
            .filter { $0.name.uppercased() == "INBOX" }
            .reduce(0) { $0 + Int($1.unreadCount) }
    }

    func updateApplicationBadge() {
        let unread = totalInboxUnread()
        #if os(iOS)
        UNUserNotificationCenter.current().setBadgeCount(unread) { _ in }
        #elseif os(macOS)
        NSApp.dockTile.badgeLabel = unread > 0 ? String(unread) : nil
        #endif
    }

    /// Lightweight refresh for background: reconnect + fetch folder counts only
    func backgroundRefresh() async {
        await store.snapshotUnreadBaseline()
        foldersByAccount = await store.fetchFoldersWithReconnect()

        await checkAndNotifyNewMail()
        updateApplicationBadge()
    }

    /// iOS background task: use cached folder counts as baseline, connect + fetch live counts, compare
    static func backgroundRefreshWithCachedBaseline() async {
        // Resolve accounts
        guard let accountList = try? ffi_resolve_accounts() else { return }
        let accounts = convertAccounts(accountList)
        guard !accounts.isEmpty else { return }

        // Load cached folder counts as baseline (no JMAP connection needed)
        var previousCounts: [String: UInt32] = [:]  // "mailboxId-accountId" -> unread
        for account in accounts {
            if let cached = try? await ffi_load_cached_folders(account.id) {
                for i in 0..<cached.folder_count() {
                    if let f = cached.folder_at(i) {
                        let key = "\(f.mailbox_id.toString())-\(account.id)"
                        previousCounts[key] = f.unread_count
                    }
                }
            }
        }

        // Connect each account and fetch live folder counts
        var liveFolders: [String: [FolderInfo]] = [:]
        for account in accounts {
            guard let session = try? await ffi_connect_account(account.id) else { continue }
            if let folderList = try? await session.fetch_folders() {
                liveFolders[account.id] = convertFolders(folderList, accountId: account.id)
            }
        }

        // Compare live vs cached and notify, but not for accounts whose
        // server pushes new mail (#311).
        let delta = MailStore.unreadDelta(
            folders: liveFolders, baseline: previousCounts, skipping: PushPreferences().pushedAccounts)
        // No banners unless chosen (#323); the badge is kept either way.
        let banners = await settledBannerChoice() == .on
        #if os(iOS)
        if delta.totalNew == 0 || !banners {
            try? await UNUserNotificationCenter.current().setBadgeCount(delta.totalInboxUnread)
        }
        #endif
        guard banners else { return }
        await notify(delta)
    }

    #if os(iOS)
    static func scheduleBackgroundRefresh() {
        let request = BGAppRefreshTaskRequest(identifier: backgroundTaskIdentifier)
        request.earliestBeginDate = Date(timeIntervalSinceNow: 5 * 60)
        do {
            try BGTaskScheduler.shared.submit(request)
        } catch {
            logger.error("Failed to schedule background refresh: \(error.localizedDescription, privacy: .public)")
        }
    }
    #endif
}

extension MailState {
    /// Remove the silent banners pushes left (#365 step 4): the app is open,
    /// so the mail is in view. Banners that sounded, the app's own and the
    /// badge are left alone.
    func clearQuietBanners() async {
        let center = UNUserNotificationCenter.current()
        let delivered = await center.deliveredNotifications().map {
            (
                id: $0.request.identifier, userInfo: $0.request.content.userInfo,
                passive: $0.request.content.interruptionLevel == .passive
            )
        }
        let quiet = PushRepeat.quiet(in: delivered)
        guard !quiet.isEmpty else { return }
        center.removeDeliveredNotifications(withIdentifiers: quiet)
        PushReading.log.notice("app: \(quiet.count, privacy: .public) silent banner(s) removed on opening")
    }
}
