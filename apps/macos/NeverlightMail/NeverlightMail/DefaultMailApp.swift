#if os(macOS)
import AppKit
import SwiftUI

/// Which app opens `mailto:` links (#330). macOS lets an app ask to be it;
/// the system asks the user first. iOS has no such call: there the user
/// chooses in Settings, once Apple grants the mail-client entitlement.
enum MailLinkHandler: Equatable {
    case thisApp
    case other(name: String)
    case none

    /// The handler `lookup` names, against this app's bundle identifier.
    static func current(
        lookup: (URL) -> URL? = { NSWorkspace.shared.urlForApplication(toOpen: $0) },
        ownBundleId: String? = Bundle.main.bundleIdentifier
    ) -> MailLinkHandler {
        guard let mailto = URL(string: "mailto:"), let app = lookup(mailto) else { return .none }
        if let own = ownBundleId, Bundle(url: app)?.bundleIdentifier == own { return .thisApp }
        return .other(name: FileManager.default.displayName(atPath: app.path))
    }

    var description: String {
        switch self {
        case .thisApp: "Neverlight Mail opens email links."
        case .other(let name): "\(name) opens email links."
        case .none: "No app opens email links."
        }
    }
}

/// Settings → Reading's email links section (macOS).
struct DefaultMailAppSection: View {
    @State private var handler = MailLinkHandler.current()
    @State private var failure: String?
    @State private var asking = false

    var body: some View {
        Section {
            LabeledContent("Default email app") {
                Text(handler.description)
            }
            Button("Make Neverlight Mail the Default") { makeDefault() }
                .disabled(handler == .thisApp || asking)
            if let failure {
                Text(failure).foregroundStyle(.red)
            }
        } header: {
            Text("Email links")
        } footer: {
            Text(
                "macOS asks you before changing it. A mail link only fills in a new message; nothing is sent until you send it."
            )
        }
        .onAppear { handler = MailLinkHandler.current() }
    }

    private func makeDefault() {
        asking = true
        failure = nil
        Task {
            defer {
                asking = false
                handler = MailLinkHandler.current()
            }
            do {
                try await NSWorkspace.shared.setDefaultApplication(
                    at: Bundle.main.bundleURL, toOpenURLsWithScheme: "mailto")
            } catch {
                failure = "Couldn't change the default email app: \(error.localizedDescription)"
            }
        }
    }
}
#endif
