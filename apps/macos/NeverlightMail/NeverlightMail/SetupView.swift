import SwiftUI

struct SetupView: View {
    @Bindable var state: MailState

    var body: some View {
        NavigationStack {
            Form {
                Section("IMAP Server") {
                    TextField("Label (optional)", text: $state.setupLabel)
                        #if os(iOS)
                        .textInputAutocapitalization(.never)
                        #endif
                    TextField("Server", text: $state.setupServer)
                        #if os(iOS)
                        .textInputAutocapitalization(.never)
                        .keyboardType(.URL)
                        #endif
                    TextField("Port", text: $state.setupPort)
                        #if os(iOS)
                        .keyboardType(.numberPad)
                        #endif
                    TextField("Username", text: $state.setupUsername)
                        #if os(iOS)
                        .textInputAutocapitalization(.never)
                        #endif
                    SecureField("Password", text: $state.setupPassword)
                    TextField("Email address", text: $state.setupEmail)
                        #if os(iOS)
                        .textInputAutocapitalization(.never)
                        .keyboardType(.emailAddress)
                        #endif
                    Toggle("Use STARTTLS", isOn: $state.setupStarttls)
                }

                Section("SMTP (leave blank to mirror IMAP)") {
                    TextField("SMTP Server", text: $state.setupSmtpServer)
                        #if os(iOS)
                        .textInputAutocapitalization(.never)
                        .keyboardType(.URL)
                        #endif
                    TextField("SMTP Port", text: $state.setupSmtpPort)
                        #if os(iOS)
                        .keyboardType(.numberPad)
                        #endif
                    TextField("SMTP Username", text: $state.setupSmtpUsername)
                        #if os(iOS)
                        .textInputAutocapitalization(.never)
                        #endif
                    SecureField("SMTP Password", text: $state.setupSmtpPassword)
                    Toggle("SMTP STARTTLS", isOn: $state.setupSmtpStarttls)
                }

                if !state.status.isEmpty && state.status != "Account setup required" {
                    Section {
                        Text(state.status)
                            .foregroundStyle(.red)
                    }
                }
            }
            .navigationTitle("Account Setup")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Connect") {
                        Task { await state.submitSetup() }
                    }
                    .disabled(state.setupServer.isEmpty || state.setupUsername.isEmpty || state.setupPassword.isEmpty)
                }
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") {
                        state.needsSetup = false
                    }
                }
            }
        }
    }
}
