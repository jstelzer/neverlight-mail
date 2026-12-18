import Foundation

/// A step of the first-run flow (#323). The account comes first, from the
/// setup sheet, which a new install already shows; these follow it, once.
enum FirstRunStep: Equatable, Sendable {
    case notifications
    /// macOS only: Sparkle (#319).
    case updates
    case done
}

/// Where the first-run flow is. Every choice it offers starts as what's set
/// now (off on a new install) and changes only when the user picks another.
struct FirstRunFlow: Equatable, Sendable {
    let steps: [FirstRunStep]
    private(set) var index = 0

    init(offersUpdates: Bool) {
        steps = offersUpdates ? [.notifications, .updates, .done] : [.notifications, .done]
    }

    /// Whether a connect shows the flow: once, while it isn't up, and only
    /// with an account connected, so its choices (push subscribes each
    /// account) have something to act on.
    static func shouldShow(isDue: Bool, isShowing: Bool, connectedAccounts: Int) -> Bool {
        isDue && !isShowing && connectedAccounts > 0
    }

    var step: FirstRunStep { steps[index] }
    var canGoBack: Bool { index > 0 && step != .done }
    var isFinished: Bool { step == .done }

    mutating func next() {
        index = min(index + 1, steps.count - 1)
    }

    mutating func back() {
        guard canGoBack else { return }
        index -= 1
    }
}

/// Whether this install has seen the first-run flow. A number, so a later
/// version can add a step and show the flow once more.
struct FirstRunPreferences {
    /// Raise it when a step is added that every install should see.
    static let current = 1

    private let defaults: UserDefaults
    private static let key = "firstRun.seen"

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
    }

    var isDue: Bool {
        defaults.integer(forKey: Self.key) < Self.current
    }

    func markSeen() {
        defaults.set(Self.current, forKey: Self.key)
    }
}
