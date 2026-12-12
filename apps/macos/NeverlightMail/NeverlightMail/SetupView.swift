import SwiftUI

/// Adding an account: sign in (token or browser), then confirm the label
/// and From addresses the server suggested (#128). Nothing is saved until
/// Save.
struct SetupView: View {
    @Bindable var state: MailState

    var body: some View {
        NavigationStack {
            Form {
                switch state.setupStep {
                case .signIn, .signingIn:
                    signIn
                case .confirm(let account):
                    confirm(signedInAs: account.username().toString())
                }

                if !state.status.isEmpty && state.status != "Account setup required" {
                    Section {
                        Text(state.status)
                            .foregroundStyle(signingIn ? Color.secondary : Color.red)
                    }
                }
            }
            .navigationTitle(title)
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    confirmationButton
                }
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") {
                        state.setupBack()
                        state.needsSetup = false
                    }
                    .disabled(state.isOAuthInProgress || signingIn)
                }
            }
        }
    }

    private var signingIn: Bool {
        if case .signingIn = state.setupStep { return true }
        return false
    }

    private var title: String {
        switch state.setupStep {
        case .signIn: "Add Account"
        case .signingIn: "Signing In…"
        case .confirm: "Confirm Account"
        }
    }

    @ViewBuilder private var confirmationButton: some View {
        switch state.setupStep {
        case .signIn:
            switch state.setupSignIn {
            case .browser:
                Button("Sign In") {
                    state.requestOAuthSetup()
                }
                .disabled(state.isOAuthInProgress || state.setupJmapUrl.isEmpty)
            case .token:
                Button("Sign In") {
                    state.requestSubmitSetup()
                }
                .disabled(
                    state.setupJmapUrl.isEmpty
                        || state.setupUsername.isEmpty
                        || state.setupToken.isEmpty
                )
            }
        case .signingIn:
            ProgressView()
                .controlSize(.small)
        case .confirm:
            Button("Save") {
                state.requestSaveSetup()
            }
            .disabled(state.setupEmail.trimmingCharacters(in: .whitespaces).isEmpty)
        }
    }

    /// Step one: the server and how to sign in.
    @ViewBuilder private var signIn: some View {
        Section("Server") {
            TextField("JMAP URL", text: $state.setupJmapUrl)
                #if os(iOS)
            .textInputAutocapitalization(.never)
            .keyboardType(.URL)
                #endif
        }

        Section("Sign In") {
            Picker("Method", selection: $state.setupSignIn) {
                Text("Browser").tag(SignInMethod.browser)
                Text("API Token").tag(SignInMethod.token)
            }
            .pickerStyle(.segmented)

            switch state.setupSignIn {
            case .browser:
                Button {
                    state.requestOAuthSetup()
                } label: {
                    HStack {
                        if state.isOAuthInProgress {
                            ProgressView()
                                .controlSize(.small)
                        }
                        Text(state.isOAuthInProgress ? "Signing in..." : "Sign in with browser")
                    }
                    .frame(maxWidth: .infinity)
                }
                .disabled(state.isOAuthInProgress || signingIn || state.setupJmapUrl.isEmpty)
            case .token:
                TextField("Username", text: $state.setupUsername)
                    #if os(iOS)
                .textInputAutocapitalization(.never)
                    #endif
                SecureField("Token / App Password", text: $state.setupToken)
            }
        }
        .disabled(signingIn)
    }

    /// Step two: what the server said, to confirm.
    @ViewBuilder private func confirm(signedInAs: String) -> some View {
        Section {
            Text("Signed in as \(signedInAs)")
            Button("Back") {
                state.setupBack()
            }
        }
        Section("Account") {
            TextField("Label", text: $state.setupLabel)
                #if os(iOS)
            .textInputAutocapitalization(.never)
                #endif
        }
        Section {
            TextField("you@example.com, alias@example.com", text: $state.setupEmail)
                #if os(iOS)
            .textInputAutocapitalization(.never)
            .keyboardType(.emailAddress)
                #endif
        } header: {
            Text("Send As")
        } footer: {
            Text("The addresses you send mail as, comma-separated; the first is the default From.")
        }
    }
}
