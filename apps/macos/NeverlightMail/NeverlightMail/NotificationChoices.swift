import Foundation
import UserNotifications

/// Whether the app shows its own banners for new mail, found while it runs
/// (and on iOS by the background refresh) (#323). The system is asked for
/// permission only when this is turned on, never at launch.
enum BannerChoice: String, Sendable {
    case on
    case off

    /// An install that has never chosen: one that already allowed
    /// notifications keeps its banners (before #323 the system was asked at
    /// launch, and allowing it turned them on); any other starts off.
    static func initial(authorization: UNAuthorizationStatus) -> BannerChoice {
        switch authorization {
        case .authorized, .provisional, .ephemeral: .on
        case .notDetermined, .denied: .off
        @unknown default: .off
        }
    }
}

/// The banner choice, kept in UserDefaults; nil until one is made or settled.
struct BannerPreferences {
    private let defaults: UserDefaults
    private static let key = "banners.choice"

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
    }

    var choice: BannerChoice? {
        get { defaults.string(forKey: Self.key).flatMap(BannerChoice.init(rawValue:)) }
        nonmutating set { defaults.set(newValue?.rawValue, forKey: Self.key) }
    }
}

/// The first run's notifications step (#323): three levels over the two
/// choices Settings keeps apart.
enum NotificationLevel: CaseIterable, Identifiable, Sendable {
    /// No banners; the system is never asked.
    case none
    /// The app's own banners, while it runs.
    case whileRunning
    /// Those, and push through the relay when it isn't running (#311).
    case alsoClosed

    var id: Self { self }

    init(banners: BannerChoice, push: PushChoice) {
        switch (banners, push) {
        case (_, .on): self = .alsoClosed
        case (.on, .off): self = .whileRunning
        case (.off, .off): self = .none
        }
    }

    var banners: BannerChoice {
        switch self {
        case .none: .off
        case .whileRunning, .alsoClosed: .on
        }
    }

    var push: PushChoice {
        switch self {
        case .none, .whileRunning: .off
        case .alsoClosed: .on
        }
    }

    var title: String {
        switch self {
        case .none: "None"
        case .whileRunning: "While the app runs"
        case .alsoClosed: "Also when it's closed"
        }
    }

    var detail: String {
        switch self {
        case .none:
            "No banners. Neverlight Mail never asks the system to show them."
        case .whileRunning:
            "A banner when the app finds new mail. Nothing leaves this device but your mail server's own traffic."
        case .alsoClosed:
            "A banner for new mail even when the app isn't running, through Neverlight Mail's push relay."
        }
    }
}
