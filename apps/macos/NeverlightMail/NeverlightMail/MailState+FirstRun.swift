import Foundation
import UserNotifications

/// The banner choice and the first-run flow (#323).
extension MailState {
    /// The banner choice, settled for an install that never made one
    /// (`BannerChoice.initial`): the app's launch and the iOS background
    /// refresh both read it this way, so an update keeps a granted banner.
    nonisolated static func settledBannerChoice(
        _ preferences: BannerPreferences = BannerPreferences()
    ) async -> BannerChoice {
        if let choice = preferences.choice { return choice }
        let status = await UNUserNotificationCenter.current().notificationSettings().authorizationStatus
        let choice = BannerChoice.initial(authorization: status)
        preferences.choice = choice
        return choice
    }

    /// Whether launching asks the system for permission: only for banners
    /// already chosen (then it's asked at most once, when still undecided).
    nonisolated static func asksPermissionAtLaunch(_ choice: BannerChoice) -> Bool {
        choice == .on
    }

    func settleBannerChoice() async {
        bannerChoice = await Self.settledBannerChoice()
    }

    func requestBannerChoice(_ choice: BannerChoice) {
        Task { await setBannerChoice(choice) }
    }

    /// The first run's notifications step: banners, then push, each changed
    /// only if it differs from what's set.
    func requestNotificationLevel(_ level: NotificationLevel) {
        Task {
            if level.banners != bannerChoice { await setBannerChoice(level.banners) }
            guard level.push != pushPreferences.choice else { return }
            switch level.push {
            case .on: await turnPushOn()
            case .off: await turnPushOff()
            }
        }
    }

    private func setBannerChoice(_ choice: BannerChoice) async {
        bannerChoice = choice
        bannerPreferences.choice = choice
        guard choice == .on else { return }
        await requestNotificationPermission()
    }

    /// After the first connect: the flow, if this install hasn't seen it.
    func showFirstRunIfDue() {
        guard FirstRunPreferences().isDue else { return }
        showingFirstRun = true
    }

    /// The flow closed, finished or not: it doesn't come back.
    func finishFirstRun() {
        FirstRunPreferences().markSeen()
        showingFirstRun = false
    }
}
