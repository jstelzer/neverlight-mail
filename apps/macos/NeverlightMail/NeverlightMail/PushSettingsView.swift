import SwiftUI

/// Push through the APNs relay (#311): off until turned on here. Says
/// plainly what the relay can and can't see.
struct PushSettingsView: View {
    @Bindable var state: MailState
    @State private var confirmingReset = false
    @State private var whenUnchecked = InboxCheck.WhenUnchecked.silent

    private var resetMessage: String {
        state.pushPreferences.choice == .on
            ? "Each account subscribes again with new keys, and its server confirms it again."
            : "Notifications stay off."
    }

    private var isOn: Binding<Bool> {
        Binding(
            get: { state.pushPreferences.choice == .on && state.pushPhase != .stopping },
            set: { state.requestPushChoice($0 ? .on : .off) }
        )
    }

    private var bannersOn: Binding<Bool> {
        Binding(
            get: { state.bannerChoice == .on },
            set: { state.requestBannerChoice($0 ? .on : .off) }
        )
    }

    var body: some View {
        Form {
            Section {
                Toggle("Show a banner when the app finds new mail", isOn: bannersOn)
            } footer: {
                Text(
                    "Off until you turn it on. The first time, the system asks whether Neverlight Mail may notify you."
                )
            }

            Section {
                Toggle("Notify me of new mail when the app isn't running", isOn: isOn)
                    .disabled(isBusy)
                phaseRow
            } footer: {
                Text(
                    "Off until you turn it on. Without it, Neverlight Mail finds new mail only while it runs. With it, an account's new mail is announced by the push alone, running or not, so it's never announced twice."
                )
            }

            if state.pushPreferences.choice == .on {
                Section {
                    Picker("When new mail can't be checked", selection: $whenUnchecked) {
                        Text("Stay silent").tag(InboxCheck.WhenUnchecked.silent)
                        Text("Sound anyway").tag(InboxCheck.WhenUnchecked.sound)
                    }
                    .onChange(of: whenUnchecked) { _, choice in state.requestWhenUnchecked(choice) }
                } footer: {
                    Text(
                        "A banner sounds for new mail in the Inbox. Mail your provider files elsewhere is listed silently. When the server can't be asked (no network, or the sign-in needs the app to renew it), this decides."
                    )
                }
            }

            Section("What it sends, and who can read it") { PushExplainer() }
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

            ServerSubscriptionsSection(state: state)

            Section {
                Button("Reset Notifications…", role: .destructive) { confirmingReset = true }
                    .disabled(isBusy)
                    .confirmationDialog(
                        "Reset notifications?", isPresented: $confirmingReset, titleVisibility: .visible
                    ) {
                        Button("Reset", role: .destructive) { state.requestPushReset() }
                    } message: {
                        Text(resetMessage)
                    }
            } footer: {
                Text(
                    "Removes this device's subscriptions from your mail servers and forgets its push keys and everything kept for them. If notifications are on, they start again with new keys."
                )
            }
        }
        .formStyle(.grouped)
        .onAppear { whenUnchecked = state.pushPreferences.whenUnchecked }
    }

    private var isBusy: Bool {
        switch state.pushPhase {
        case .starting, .stopping, .resetting: true
        case .off, .on, .failed: false
        }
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
        case .resetting:
            Label("Resetting…", systemImage: "hourglass")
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

/// What push sends and who can read it: the Notifications pane and the
/// first run's notifications step say it in the same words (#323).
struct PushExplainer: View {
    var body: some View {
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
}
