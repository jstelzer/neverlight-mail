#if os(macOS)
import Sparkle
import SwiftUI

/// Whether the app looks for updates by itself. Off until turned on in
/// Settings: a check is a request to GitHub, which sees this Mac's address.
enum UpdateChecks: Sendable {
    case automatic
    case manual
}

/// App updates through Sparkle: the latest release's appcast on GitHub
/// (`SUFeedURL`), an update installed only if it's signed with our key
/// (`SUPublicEDKey`) and by our Apple team, and only when the user says so.
/// "Check for Updates…" always works; automatic checks are opt-in.
@MainActor
@Observable
final class AppUpdates {
    /// Nil in a Debug build: its version is 0.0.0, so every release looks
    /// newer, and Sparkle would offer to replace it.
    @ObservationIgnored private let controller: SPUStandardUpdaterController?
    @ObservationIgnored private var canCheckObservation: NSKeyValueObservation?
    private(set) var canCheck = false
    private(set) var checks: UpdateChecks = .manual

    var isAvailable: Bool { controller != nil }

    init() {
        #if DEBUG
        controller = nil
        #else
        let controller = SPUStandardUpdaterController(
            startingUpdater: true, updaterDelegate: nil, userDriverDelegate: nil)
        self.controller = controller
        checks = controller.updater.automaticallyChecksForUpdates ? .automatic : .manual
        canCheckObservation = controller.updater.observe(\.canCheckForUpdates, options: [.initial, .new]) {
            [weak self] _, change in
            // The change carries the value: KVO calls this off the main actor.
            let canCheck = change.newValue ?? false
            Task { @MainActor in self?.canCheck = canCheck }
        }
        #endif
    }

    func checkNow() {
        controller?.checkForUpdates(nil)
    }

    func setChecks(_ checks: UpdateChecks) {
        guard let updater = controller?.updater else { return }
        updater.automaticallyChecksForUpdates = checks == .automatic
        self.checks = checks
    }
}

/// The app menu's "Check for Updates…", after About.
struct UpdateCommands: Commands {
    let updates: AppUpdates

    var body: some Commands {
        CommandGroup(after: .appInfo) {
            Button("Check for Updates…") { updates.checkNow() }
                .disabled(!updates.canCheck)
        }
    }
}

/// Settings → Updates: the opt-in, and what a check sends.
struct UpdateSettingsView: View {
    let updates: AppUpdates

    private var automatic: Binding<Bool> {
        Binding(
            get: { updates.checks == .automatic },
            set: { updates.setChecks($0 ? .automatic : .manual) }
        )
    }

    var body: some View {
        Form {
            if updates.isAvailable {
                Section {
                    Toggle("Check for updates automatically", isOn: automatic)
                    Button("Check Now") { updates.checkNow() }
                        .disabled(!updates.canCheck)
                } footer: {
                    Text("Off until you turn it on. Check for Updates… in the app menu always works.")
                }
            } else {
                Section {
                    Text("A development build doesn't update itself.")
                }
            }
            Section("What a check sends") { UpdateExplainer() }
                .font(.callout)
        }
        .formStyle(.grouped)
    }
}

/// What an update check sends and what installs: the Updates pane and the
/// first run's updates step say it in the same words (#323).
struct UpdateExplainer: View {
    var body: some View {
        Text(
            "Once a day (or when you choose Check for Updates…), the app asks GitHub for the latest release's list of updates. GitHub sees this Mac's address and the app's version. Nothing else is sent: no account, no mail, no system details."
        )
        Text(
            "An update installs only when you say so, and only if it's signed with Neverlight Mail's update key and by its Apple developer team."
        )
    }
}
#endif
