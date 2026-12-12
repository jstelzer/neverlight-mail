import Foundation

/// Adding an account (#128): sign in first (core `setup::verify` through
/// the FFI), show the label and From addresses the server suggested, then
/// save. Nothing is stored until the save; a wrong URL or token stays on
/// the sign-in step with its error.
extension MailState {
    /// Sign the new account in with its token: nothing is saved until the
    /// confirm step (#128).
    func submitSetup() async {
        await signInSetup {
            try await ffi_setup_verify(setupJmapUrl, setupUsername, setupToken)
        }
    }

    /// Sign in (`verify`), then show what the server suggested: the label and
    /// From fill in where nothing was typed. A failure stays on sign-in.
    func signInSetup(_ verify: () async throws -> FfiVerifiedAccount) async {
        setupStep = .signingIn
        status = "Signing in..."
        do {
            let account = try await verify()
            if setupLabel.trimmingCharacters(in: .whitespaces).isEmpty {
                setupLabel = account.username().toString()
            }
            if setupEmail.trimmingCharacters(in: .whitespaces).isEmpty {
                setupEmail = account.addresses().map { $0.as_str().toString() }.joined(separator: ", ")
            }
            status = ""
            setupStep = .confirm(account)
        } catch {
            status = errorMessage(error)
            setupStep = .signIn
        }
    }

    /// Save the signed-in account with the confirmed label and addresses.
    func saveSetup() async {
        guard case .confirm(let account) = setupStep else { return }
        do {
            _ = try ffi_setup_save(account, setupLabel, setupEmail)
        } catch {
            status = errorMessage(error)
            return
        }
        setupStep = .signIn
        setupToken = ""
        status = ""
        needsSetup = false
        await connect()
    }

    /// From the confirm step back to signing in.
    func setupBack() {
        setupStep = .signIn
        status = ""
    }
}
