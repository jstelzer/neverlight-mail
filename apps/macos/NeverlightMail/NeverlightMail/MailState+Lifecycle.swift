import AuthenticationServices
import SwiftUI

#if os(macOS)
private class OAuthPresentationContext: NSObject, ASWebAuthenticationPresentationContextProviding {
    func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
        NSApplication.shared.keyWindow ?? ASPresentationAnchor()
    }
}
#else
private class OAuthPresentationContext: NSObject, ASWebAuthenticationPresentationContextProviding {
    func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
        let scene = UIApplication.shared.connectedScenes.first as? UIWindowScene
        return scene?.windows.first { $0.isKeyWindow } ?? ASPresentationAnchor()
    }
}
#endif

extension MailState {
    func connect(opId: String? = nil) async {
        let op = opId ?? beginOperation("connect")
        await cancelInFlightOperations()
        isConnecting = true
        mailboxPhase = .loading
        defer { isConnecting = false }

        status = "Resolving accounts..."
        do {
            let result = try await store.connectAll()
            trace(op, "resolved-accounts", ["count": String(result.accounts.count)])
            apply(snapshot: MailboxSnapshot(
                accounts: result.accounts,
                foldersByAccount: result.foldersByAccount,
                messages: [],
                selectedFolder: result.selectedFolder,
                selectedMessage: nil,
                phase: .idle,
                status: status
            ))
            clearConversation()

            guard !accounts.isEmpty else {
                updateApplicationBadge()
                status = "No accounts configured"
                mailboxPhase = .idle
                trace(op, "no-accounts")
                hasPerformedInitialConnect = true
                return
            }

            let count = await store.sessionCount()
            diagnosticsSessionCount = count
            let totalFolders = foldersByAccount.values.reduce(0) { $0 + $1.count }
            // A rejected credential prompts for sign-in or a new token.
            let promptedForCredential = result.errors.contains { error in
                parseCredentialPrompt(error, opId: op)
            }

            if let lastError = result.errors.last, !promptedForCredential {
                status = lastError
                mailboxPhase = .error
                trace(op, "partial-failure", ["error": lastError])
            } else if !promptedForCredential {
                status = "Connected — \(count) account\(count == 1 ? "" : "s"), \(totalFolders) folders"
                mailboxPhase = .idle
                trace(op, "connected", ["sessions": String(count), "folders": String(totalFolders)])
            }
            await store.snapshotUnreadBaseline()
            updateApplicationBadge()
            await requestNotificationPermission()
            diagnosticsIdleAvailable = true
            await refreshDiagnosticsSnapshot()
            startIdleWatch()
            startBackfillForAllAccounts()
            #if os(iOS)
            Self.scheduleBackgroundRefresh()
            #endif
            hasPerformedInitialConnect = true
        } catch {
            let msg = errorMessage(error)
            if msg == "SETUP_NEEDED" {
                status = "Account setup required"
                needsSetup = true
                trace(op, "setup-needed")
                return
            }
            if parseCredentialPrompt(msg, opId: op) {
                return
            }
            status = "Error: \(msg)"
            mailboxPhase = .error
            trace(op, "failed", ["error": msg])
        }
    }

    func handleScenePhase(_ phase: ScenePhase) async {
        switch phase {
        case .active:
            diagnosticsScenePhase = "active"
            trace(beginOperation("lifecycle"), "active")
            if !hasPerformedInitialConnect && !isConnecting {
                await connect(opId: beginOperation("connect-on-active"))
                return
            }
            if refreshTimer == nil {
                startIdleWatch()
            }
            startBackfillForAllAccounts()
            await reconcileFocusedFoldersOnIOS(reason: "scene-active", opId: beginOperation("focused-reconcile-active"))
            if !isSearching {
                requestRefresh()
            }
            await refreshDiagnosticsSnapshot()
        case .inactive:
            diagnosticsScenePhase = "inactive"
            trace(beginOperation("lifecycle"), "inactive")
            cancelAllBackfill()
            stopBackgroundRefresh()
            await cancelInFlightOperations()
            autoReadTask?.cancel()
            autoReadTask = nil
        case .background:
            diagnosticsScenePhase = "background"
            trace(beginOperation("lifecycle"), "background")
            cancelAllBackfill()
            stopBackgroundRefresh()
            await cancelInFlightOperations()
            autoReadTask?.cancel()
            autoReadTask = nil
            #if os(iOS)
            Self.scheduleBackgroundRefresh()
            #endif
        @unknown default:
            break
        }
    }

    func submitSetup() async {
        do {
            try ffi_setup_submit(
                setupJmapUrl, setupUsername, setupToken,
                setupEmail, setupLabel
            )
        } catch {
            status = "Setup failed: \(errorMessage(error))"
            return
        }
        needsSetup = false
        await connect()
    }

    func submitToken() async {
        guard !tokenInput.isEmpty else { return }
        do {
            try ffi_store_token(tokenPromptUsername, tokenPromptJmapUrl, tokenInput)
        } catch {
            status = "Failed to store token: \(errorMessage(error))"
            return
        }
        needsToken = false
        tokenInput = ""
        await connect()
    }

    func submitOAuthSetup() async {
        let redirectUri = "com.neverlight.mail://callback"
        isOAuthInProgress = true
        status = "Discovering OAuth server..."
        defer { isOAuthInProgress = false }

        do {
            let oauthStart = try await ffi_oauth_start(setupJmapUrl, redirectUri)

            let authUrlString = oauthStart.auth_url.toString()
            guard let authURL = URL(string: authUrlString) else {
                status = "Invalid authorization URL"
                return
            }

            let callbackURL: URL = try await withCheckedThrowingContinuation { continuation in
                let session = ASWebAuthenticationSession(
                    url: authURL,
                    callbackURLScheme: "com.neverlight.mail"
                ) { url, error in
                    if let error {
                        continuation.resume(throwing: error)
                    } else if let url {
                        continuation.resume(returning: url)
                    } else {
                        continuation.resume(
                            throwing: NSError(
                                domain: "com.neverlight.mail.oauth",
                                code: -1,
                                userInfo: [NSLocalizedDescriptionKey: "No callback received"]
                            )
                        )
                    }
                }
                session.prefersEphemeralWebBrowserSession = false
                let context = OAuthPresentationContext()
                session.presentationContextProvider = context
                // Hold references so they survive until callback
                self.oauthSessionRef = session
                self.oauthContextRef = context
                session.start()
            }
            oauthSessionRef = nil
            oauthContextRef = nil

            guard let components = URLComponents(url: callbackURL, resolvingAgainstBaseURL: false),
                  let code = components.queryItems?.first(where: { $0.name == "code" })?.value,
                  let state = components.queryItems?.first(where: { $0.name == "state" })?.value
            else {
                status = "Invalid callback — missing code or state"
                return
            }

            guard state == oauthStart.state.toString() else {
                status = "OAuth state mismatch — possible CSRF attack"
                return
            }

            status = "Exchanging authorization code..."
            let tokens = try await ffi_oauth_exchange(
                oauthStart.token_endpoint.toString(),
                oauthStart.client_id.toString(),
                code,
                redirectUri,
                oauthStart.pkce_verifier.toString()
            )

            status = "Saving account..."
            try ffi_oauth_save_account(
                FfiNewOAuthAccount(
                    jmap_url: setupJmapUrl.intoRustString(),
                    username: setupUsername.intoRustString(),
                    email: setupEmail.intoRustString(),
                    label: setupLabel.intoRustString(),
                    issuer: oauthStart.issuer,
                    client_id: oauthStart.client_id,
                    resource: oauthStart.resource,
                    token_endpoint: oauthStart.token_endpoint
                ),
                tokens.refresh_token.toString()
            )

            needsSetup = false
            await connect()
        } catch let error as ASWebAuthenticationSessionError
            where error.code == .canceledLogin
        {
            status = "OAuth sign-in cancelled"
        } catch {
            status = "OAuth failed: \(errorMessage(error))"
        }
    }

    /// Handle a rejected-credential sentinel anywhere in an error (per-account
    /// errors carry a "Failed to connect <label>: " prefix): prompt to sign in
    /// again for OAuth, or for a new token. False if there is none.
    func parseCredentialPrompt(_ error: String, opId: String) -> Bool {
        if let range = error.range(of: "OAUTH_REAUTH:") {
            return parseOAuthReauth(String(error[range.lowerBound...]), opId: opId)
        }
        if let range = error.range(of: "TOKEN_NEEDED:") {
            return parseTokenNeeded(String(error[range.lowerBound...]), opId: opId)
        }
        return false
    }

    /// Handle `TOKEN_NEEDED:<account id>:<username>:<session URL>`. The URL
    /// contains ':', so it is everything after the third separator.
    func parseTokenNeeded(_ msg: String, opId: String) -> Bool {
        let parts = msg.split(separator: ":", maxSplits: 3).map(String.init)
        guard parts.count == 4 else { return false }
        tokenPromptAccountId = parts[1]
        tokenPromptUsername = parts[2]
        tokenPromptJmapUrl = parts[3]
        status = "Token required for \(parts[2])"
        needsToken = true
        trace(opId, "token-needed", ["accountId": parts[1], "username": parts[2]])
        return true
    }

    @discardableResult
    /// Handle an `OAUTH_REAUTH:<account id>:…` error: prompt to sign in again.
    /// Only the account ID is read from the string (the URLs after it contain
    /// ':'); the rest comes from the account's config entry.
    func parseOAuthReauth(_ msg: String, opId: String) -> Bool {
        guard msg.hasPrefix("OAUTH_REAUTH:") else { return false }
        let parts = msg.split(separator: ":", maxSplits: 2).map(String.init)
        guard parts.count >= 2, loadOAuthReauth(accountId: parts[1]) else { return false }
        status = "Re-authorization needed for \(reauthLabel)"
        needsOAuthReauth = true
        trace(opId, "oauth-reauth-needed", ["accountId": reauthAccountId])
        return true
    }

    /// Fill the re-auth fields for an OAuth account. False if it isn't one.
    func loadOAuthReauth(accountId: String) -> Bool {
        let info: FfiOAuthReauthInfo
        do {
            info = try ffi_oauth_reauth_info(accountId)
        } catch {
            status = "Can't re-authorize: \(errorMessage(error))"
            return false
        }
        reauthAccountId = info.account_id.toString()
        reauthUsername = info.username.toString()
        reauthJmapUrl = info.jmap_url.toString()
        reauthIssuer = info.issuer.toString()
        reauthClientId = info.client_id.toString()
        reauthResource = info.resource.toString()
        reauthTokenEndpoint = info.token_endpoint.toString()
        return true
    }

    /// Who a re-auth is for: the username, or the account's label when the
    /// account has none (OAuth setup doesn't ask for one).
    var reauthLabel: String {
        if !reauthUsername.isEmpty { return reauthUsername }
        return accounts.first { $0.id == reauthAccountId }?.label ?? "this account"
    }

    func submitOAuthReauth() async {
        let redirectUri = "com.neverlight.mail://callback"
        isOAuthInProgress = true
        status = "Discovering OAuth server..."
        defer { isOAuthInProgress = false }

        do {
            let oauthStart = try await ffi_oauth_reauth_start(
                reauthJmapUrl,
                reauthClientId,
                reauthResource,
                redirectUri
            )

            let authUrlString = oauthStart.auth_url.toString()
            guard let authURL = URL(string: authUrlString) else {
                status = "Invalid authorization URL"
                return
            }

            let callbackURL: URL = try await withCheckedThrowingContinuation { continuation in
                let session = ASWebAuthenticationSession(
                    url: authURL,
                    callbackURLScheme: "com.neverlight.mail"
                ) { url, error in
                    if let error {
                        continuation.resume(throwing: error)
                    } else if let url {
                        continuation.resume(returning: url)
                    } else {
                        continuation.resume(
                            throwing: NSError(
                                domain: "com.neverlight.mail.oauth",
                                code: -1,
                                userInfo: [NSLocalizedDescriptionKey: "No callback received"]
                            )
                        )
                    }
                }
                session.prefersEphemeralWebBrowserSession = false
                let context = OAuthPresentationContext()
                session.presentationContextProvider = context
                self.oauthSessionRef = session
                self.oauthContextRef = context
                session.start()
            }
            oauthSessionRef = nil
            oauthContextRef = nil

            guard let components = URLComponents(url: callbackURL, resolvingAgainstBaseURL: false),
                  let code = components.queryItems?.first(where: { $0.name == "code" })?.value,
                  let state = components.queryItems?.first(where: { $0.name == "state" })?.value
            else {
                status = "Invalid callback — missing code or state"
                return
            }

            guard state == oauthStart.state.toString() else {
                status = "OAuth state mismatch — possible CSRF attack"
                return
            }

            status = "Exchanging authorization code..."
            let tokens = try await ffi_oauth_exchange(
                oauthStart.token_endpoint.toString(),
                oauthStart.client_id.toString(),
                code,
                redirectUri,
                oauthStart.pkce_verifier.toString()
            )

            status = "Updating credentials..."
            try ffi_oauth_reauth_account(
                reauthAccountId,
                tokens.refresh_token.toString()
            )

            needsOAuthReauth = false
            await connect()
        } catch let error as ASWebAuthenticationSessionError
            where error.code == .canceledLogin
        {
            status = "OAuth re-authorization cancelled"
        } catch {
            status = "OAuth re-auth failed: \(errorMessage(error))"
        }
    }
}
