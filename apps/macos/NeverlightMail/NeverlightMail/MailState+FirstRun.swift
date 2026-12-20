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

    /// Settings' banner switch, in its turn after any choice under way.
    func requestBannerChoice(_ choice: BannerChoice) {
        Task { await notificationLane.apply(choice, notificationEffects) }
    }

    /// The first run's notifications step: returns once it's applied (the
    /// system's prompt answered), after any choice made before it.
    func applyNotificationLevel(_ level: NotificationLevel) async {
        await notificationLane.apply(level, notificationEffects)
    }

    private var notificationEffects: NotificationChoiceLane.Effects {
        NotificationChoiceLane.Effects(
            banners: { [unowned self] in bannerChoice },
            push: { [unowned self] in pushPreferences.choice },
            setBanners: { [unowned self] in await setBannerChoice($0) },
            setPush: { [unowned self] choice in
                switch choice {
                case .on: await turnPushOn()
                case .off: await turnPushOff()
                }
            }
        )
    }

    private func setBannerChoice(_ choice: BannerChoice) async {
        bannerChoice = choice
        bannerPreferences.choice = choice
        guard choice == .on else { return }
        await requestNotificationPermission()
    }

    /// After a connect: the flow, if this install hasn't seen it and an
    /// account is actually connected (not a connect where every one failed).
    func showFirstRunIfDue() async {
        let connected = await store.sessionCount()
        guard
            FirstRunFlow.shouldShow(
                isDue: FirstRunPreferences().isDue, isShowing: showingFirstRun, connectedAccounts: connected)
        else { return }
        showingFirstRun = true
    }

    /// The flow closed, finished or not: it doesn't come back.
    func finishFirstRun() {
        FirstRunPreferences().markSeen()
        showingFirstRun = false
        deliverPendingMailto()
    }
}
