import SwiftUI

struct SetupView: View {
    @Bindable var state: MailState

    var body: some View {
        NavigationStack {
            Form {
                Section("JMAP Account") {
                    TextField("Label (optional)", text: $state.setupLabel)
                        #if os(iOS)
                        .textInputAutocapitalization(.never)
                        #endif
                    TextField("JMAP URL", text: $state.setupJmapUrl)
                        #if os(iOS)
                        .textInputAutocapitalization(.never)
                        .keyboardType(.URL)
                        #endif
                    TextField("Username", text: $state.setupUsername)
                        #if os(iOS)
                        .textInputAutocapitalization(.never)
                        #endif
                    SecureField("Token / App Password", text: $state.setupToken)
                    TextField("Email address", text: $state.setupEmail)
                        #if os(iOS)
                        .textInputAutocapitalization(.never)
                        .keyboardType(.emailAddress)
                        #endif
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
                        state.requestSubmitSetup()
                    }
                    .disabled(state.setupJmapUrl.isEmpty || state.setupUsername.isEmpty || state.setupToken.isEmpty)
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
