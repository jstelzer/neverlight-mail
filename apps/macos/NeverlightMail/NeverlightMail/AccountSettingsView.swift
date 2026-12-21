import SwiftUI

/// Account settings: Cmd+, on macOS (the Settings scene), a sheet on iOS.
/// Accounts come from the config file, so one that can't connect can still
/// be fixed or removed here.
struct AccountSettingsView: View {
    @Bindable var state: MailState
    @State private var selection: String?
    @State private var pendingRemoval: AccountSettings?
    #if os(macOS)
    @Environment(\.openWindow) private var openWindow
    #else
    @Environment(\.dismiss) private var dismiss
    #endif

    var body: some View {
        content
            .onAppear {
                state.settingsStatus = .idle
                state.loadAccountSettings()
                if selection == nil {
                    selection = state.settingsAccounts.first?.id
                }
            }
            .confirmationDialog(
                "Remove \(pendingRemoval?.label ?? "account")?",
                isPresented: Binding(
                    get: { pendingRemoval != nil },
                    set: { if !$0 { pendingRemoval = nil } }
                ),
                presenting: pendingRemoval
            ) { account in
                Button("Remove Account", role: .destructive) {
                    if selection == account.id {
                        selection = nil
                    }
                    state.requestRemoveAccount(account.id)
                }
            } message: { _ in
                Text(
                    "Removes the account, its stored token and its cached mail from this device. Nothing on the server changes."
                )
            }
    }

    #if os(macOS)
    private var content: some View {
        HStack(spacing: 0) {
            VStack(spacing: 0) {
                List(selection: $selection) {
                    ForEach(state.settingsAccounts) { account in
                        AccountRow(account: account).tag(account.id)
                    }
                }
                Divider()
                HStack(spacing: 4) {
                    Button {
                        state.addAccountFromSettings()
                        openWindow(id: "main")
                    } label: {
                        Image(systemName: "plus").frame(width: 20, height: 20)
                    }
                    .help("Add an account")
                    Button {
                        pendingRemoval = selectedAccount
                    } label: {
                        Image(systemName: "minus").frame(width: 20, height: 20)
                    }
                    .help("Remove the selected account")
                    .disabled(selectedAccount == nil)
                    Spacer()
                }
                .buttonStyle(.borderless)
                .padding(6)
            }
            .frame(width: 200)

            Divider()

            if let account = selectedAccount {
                AccountSettingsForm(state: state, account: account)
                    .id(account.id)
            } else {
                ContentUnavailableView(
                    "No Account Selected",
                    systemImage: "person.crop.circle",
                    description: Text("Select an account, or add one with +.")
                )
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .frame(width: 680, height: 460)
    }

    private var selectedAccount: AccountSettings? {
        state.settingsAccounts.first { $0.id == selection }
    }
    #else
    private var content: some View {
        NavigationStack {
            List {
                Section("Accounts") {
                    ForEach(state.settingsAccounts) { account in
                        NavigationLink {
                            AccountSettingsForm(state: state, account: account)
                                .navigationTitle(account.label)
                        } label: {
                            AccountRow(account: account)
                        }
                        .swipeActions {
                            Button("Remove", role: .destructive) {
                                pendingRemoval = account
                            }
                        }
                    }
                }
                Section {
                    Button("Add Account") {
                        state.addAccountFromSettings()
                    }
                }
                Section {
                    NavigationLink("Reading") {
                        ReadingSettingsView(state: state)
                            .navigationTitle("Reading")
                    }
                    NavigationLink("Notifications") {
                        PushSettingsView(state: state)
                            .navigationTitle("Notifications")
                    }
                    NavigationLink("Sorting Rules") {
                        SortingRulesView(state: state)
                            .navigationTitle("Sorting Rules")
                    }
                }
            }
            .navigationTitle("Settings")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
            }
        }
    }
    #endif
}

private struct AccountRow: View {
    let account: AccountSettings

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(account.label)
            Text(account.username)
                .font(.caption)
                .foregroundStyle(.secondary)
        }
    }
}

/// One account's editable settings. Holds a draft until Save.
private struct AccountSettingsForm: View {
    @Bindable var state: MailState
    let account: AccountSettings
    @State private var draft: AccountSettings
    @State private var token = ""

    init(state: MailState, account: AccountSettings) {
        self.state = state
        self.account = account
        _draft = State(initialValue: account)
    }

    var body: some View {
        Form {
            Section {
                TextField("Label", text: $draft.label)
                TextField("JMAP URL", text: $draft.jmapUrl)
                    #if os(iOS)
                .textInputAutocapitalization(.never)
                .keyboardType(.URL)
                    #endif
                    .disabled(draft.auth == .oauth)
                TextField("Username", text: $draft.username)
                    #if os(iOS)
                .textInputAutocapitalization(.never)
                    #endif
                    .disabled(draft.auth == .oauth)
            } header: {
                Text("Account")
            } footer: {
                if draft.auth == .oauth {
                    Text(
                        "The browser sign-in decides the server and who's signed in. To change them, remove this account and add it again."
                    )
                }
            }

            Section {
                TextField("Send as", text: $draft.emailAddresses, axis: .vertical)
                    #if os(iOS)
                .textInputAutocapitalization(.never)
                .keyboardType(.emailAddress)
                    #endif
            } header: {
                Text("Sending")
            } footer: {
                Text("Comma-separated. The first is the default From address; the rest are offered in compose.")
            }

            Section {
                Toggle("Sync older mail in the background", isOn: historySyncOn)
                if case .on = draft.historySync {
                    TextField("Limit per mailbox", value: historySyncCap, format: .number, prompt: Text("No limit"))
                }
            } header: {
                Text("History")
            } footer: {
                Text("Off: older mail loads as you scroll. On: it is fetched in the background, newest first.")
            }

            TrustedSendersSection(state: state, accountId: account.id)

            Section {
                switch draft.auth {
                case .token:
                    SecureField("New token", text: $token)
                case .oauth:
                    HStack {
                        Text("Signed in through the browser.")
                            .foregroundStyle(.secondary)
                        Spacer()
                        Button(state.isOAuthInProgress ? "Signing In…" : "Sign In Again") {
                            state.reauthorizeFromSettings(account.id)
                        }
                        .disabled(state.isOAuthInProgress)
                    }
                }
            } header: {
                Text("Authentication")
            } footer: {
                if case .token = draft.auth {
                    Text("Leave empty to keep the current token. Changing the URL or username needs a new one.")
                }
            }

            Section {
                HStack {
                    statusText
                    Spacer()
                    Button("Revert") {
                        draft = account
                        token = ""
                    }
                    .disabled(!isEdited)
                    Button("Save") {
                        state.requestSaveAccountSettings(draft, token: token)
                    }
                    .keyboardShortcut(.defaultAction)
                    .disabled(!isEdited || state.settingsStatus == .working)
                }
            }
        }
        .formStyle(.grouped)
        .onChange(of: state.settingsStatus) { _, status in
            if status == .saved(accountId: account.id) {
                token = ""
            }
        }
    }

    private var isEdited: Bool {
        draft != account || !token.isEmpty
    }

    @ViewBuilder
    private var statusText: some View {
        switch state.settingsStatus {
        case .idle:
            EmptyView()
        case .working:
            ProgressView().controlSize(.small)
        case .saved(let id) where id == account.id:
            Text("Saved").foregroundStyle(.secondary)
        case .saved:
            EmptyView()
        case .failed(let message):
            Text(message).foregroundStyle(.red)
        }
    }

    private var historySyncOn: Binding<Bool> {
        Binding(
            get: {
                if case .on = draft.historySync { true } else { false }
            },
            set: { on in
                draft.historySync = on ? .on(maxPerMailbox: nil) : .off
            }
        )
    }

    private var historySyncCap: Binding<UInt32?> {
        Binding(
            get: {
                if case .on(let max) = draft.historySync { max } else { nil }
            },
            set: { max in
                draft.historySync = .on(maxPerMailbox: max)
            }
        )
    }
}
