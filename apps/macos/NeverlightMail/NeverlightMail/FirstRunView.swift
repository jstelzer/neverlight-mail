import SwiftUI

/// The first-run flow (#323): the opt-ins, once, after the first connect.
/// Each step starts at what's set now and changes it only on Continue, through
/// the same calls as its Settings pane.
struct FirstRunView: View {
    @Bindable var state: MailState
    #if os(macOS)
    let updates: AppUpdates
    @State private var checks: UpdateChecks
    #endif
    @State private var flow: FirstRunFlow
    @State private var level: NotificationLevel

    #if os(macOS)
    init(state: MailState, updates: AppUpdates) {
        self.state = state
        self.updates = updates
        _checks = State(initialValue: updates.checks)
        _flow = State(initialValue: FirstRunFlow(offersUpdates: updates.isAvailable))
        _level = State(initialValue: NotificationLevel(banners: state.bannerChoice, push: state.pushPreferences.choice))
    }
    #else
    init(state: MailState) {
        self.state = state
        _flow = State(initialValue: FirstRunFlow(offersUpdates: false))
        _level = State(initialValue: NotificationLevel(banners: state.bannerChoice, push: state.pushPreferences.choice))
    }
    #endif

    var body: some View {
        VStack(spacing: 0) {
            Form { content }
                .formStyle(.grouped)
            Divider()
            buttons.padding()
        }
        #if os(macOS)
        .frame(width: 560, height: 520)
        #endif
    }

    @ViewBuilder
    private var content: some View {
        switch flow.step {
        case .notifications:
            Section {
                Picker("Banners for new mail", selection: $level) {
                    ForEach(NotificationLevel.allCases) { choice in
                        VStack(alignment: .leading, spacing: 2) {
                            Text(choice.title)
                            Text(choice.detail).font(.callout).foregroundStyle(.secondary)
                        }
                        .tag(choice)
                    }
                }
                #if os(macOS)
                .pickerStyle(.radioGroup)
                #else
                .pickerStyle(.inline)
                #endif
            } header: {
                Text("Notifications").font(.title2.bold())
            } footer: {
                Text("Nothing is shown until you choose it. You can change this in Settings.")
            }
            if level == .alsoClosed {
                Section("What push sends, and who can read it") { PushExplainer() }
                    .font(.callout)
            }
        case .updates:
            #if os(macOS)
            Section {
                Picker("Updates", selection: $checks) {
                    Text("Check for updates automatically, once a day").tag(UpdateChecks.automatic)
                    Text("Only when I choose Check for Updates…").tag(UpdateChecks.manual)
                }
                .pickerStyle(.radioGroup)
            } header: {
                Text("Updates").font(.title2.bold())
            } footer: {
                Text("You can change this in Settings → Updates.")
            }
            Section("What a check sends") { UpdateExplainer() }
                .font(.callout)
            #else
            EmptyView()
            #endif
        case .done:
            Section {
                Text("Every choice here is in Settings, to change whenever you like.")
            } header: {
                Text("You're set").font(.title2.bold())
            }
        }
    }

    private var buttons: some View {
        HStack {
            if !flow.isFinished {
                Button("Not Now") { state.finishFirstRun() }
            }
            Spacer()
            if flow.canGoBack {
                Button("Back") { flow.back() }
            }
            if flow.isFinished {
                Button("Done") { state.finishFirstRun() }
                    .keyboardShortcut(.defaultAction)
            } else {
                Button("Continue") { apply() }
                    .keyboardShortcut(.defaultAction)
            }
        }
    }

    /// The step's choice, through the same calls as Settings, then on.
    private func apply() {
        switch flow.step {
        case .notifications:
            state.requestNotificationLevel(level)
        case .updates:
            #if os(macOS)
            updates.setChecks(checks)
            #endif
        case .done:
            break
        }
        flow.next()
    }
}
