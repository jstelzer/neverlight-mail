import Foundation

/// The sidebar's health badge: what's wrong now, not what went wrong and
/// recovered. A reconnect that worked is history (the panel counts them);
/// one waiting or retrying is a warning.
enum DiagnosticsHealth: String, Equatable, Sendable {
    case good = "Good"
    case warn = "Warn"
    case bad = "Bad"

    struct Signals: Equatable, Sendable {
        var failed = false
        var refreshStuck = false
        var refreshPending = false
        var pushAvailable = true
        var notificationsDenied = false
        /// Accounts waiting to reconnect, or retrying.
        var reconnecting = 0
    }

    init(_ signals: Signals) {
        if signals.failed {
            self = .bad
        } else if signals.refreshStuck || signals.refreshPending || !signals.pushAvailable
            || signals.notificationsDenied || signals.reconnecting > 0
        {
            self = .warn
        } else {
            self = .good
        }
    }
}
