import SwiftUI

/// Push through the APNs relay (#311): off until turned on here. Says
/// plainly what the relay can and can't see.
struct PushSettingsView: View {
    @Bindable var state: MailState

    private var isOn: Binding<Bool> {
        Binding(
            get: { state.pushPreferences.choice == .on && state.pushPhase != .stopping },
            set: { state.requestPushChoice($0 ? .on : .off) }
        )
    }

    var body: some View {
        Form {
            Section {
                Toggle("Notify me of new mail when the app isn't running", isOn: isOn)
                    .disabled(state.pushPhase == .starting || state.pushPhase == .stopping)
                phaseRow
            } footer: {
                Text(
                    "Off until you turn it on. Without it, Neverlight Mail finds new mail only while it runs. With it, an account's new mail is announced by the push alone, running or not, so it's never announced twice."
                )
            }

            Section("What it sends, and who can read it") {
                Text(
                    "Your mail server sends a notice to the relay at \(PushRelay.base.host() ?? "the relay"), which passes it to Apple, which delivers it to this device."
                )
                Text(
                    "**The relay can't read it, and neither can Apple.** Your mail server encrypts each notice to a key that exists only on this device. Nobody but this device ever sees who wrote to you, the subject, or anything in the message."
                )
                Text(
                    "To pass a notice on, the relay sees that one arrived, when, and which device it's for. It keeps none of it: it stores nothing and logs nothing."
                )
                Text(
                    "The banner names the account and says it has new mail. This device puts the name in; the notice doesn't carry it."
                )
                Link(
                    "How it works, and running your own relay",
                    destination: URL(
                        string: "https://github.com/jstelzer/neverlight-mail/blob/main/docs/push-notifications.md")!
                )
            }
            .font(.callout)

            if !state.pushAccounts.isEmpty {
                Section("Accounts") {
                    ForEach(state.accounts, id: \.id) { account in
                        if let pushState = state.pushAccounts[account.id] {
                            LabeledContent(account.label) { accountText(pushState) }
                        }
                    }
                }
            }
        }
        .formStyle(.grouped)
    }

    @ViewBuilder
    private var phaseRow: some View {
        switch state.pushPhase {
        case .off, .on:
            EmptyView()
        case .starting:
            Label("Turning on…", systemImage: "hourglass")
        case .stopping:
            Label("Turning off…", systemImage: "hourglass")
        case .failed(let message):
            Label(message, systemImage: "exclamationmark.triangle")
                .foregroundStyle(.red)
        }
    }

    private func accountText(_ pushState: PushAccountState) -> some View {
        switch pushState {
        case .subscribed:
            Text("On").foregroundStyle(.secondary)
        case .awaitingVerification:
            Text("Waiting for the server to confirm").foregroundStyle(.secondary)
        case .failed(let message):
            Text(message).foregroundStyle(.red)
        }
    }
}
