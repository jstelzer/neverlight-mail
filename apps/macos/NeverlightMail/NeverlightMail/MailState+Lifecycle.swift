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
        // A mail link that came before the accounts did (#330).
        defer { deliverPendingMailto() }
        await cancelInFlightOperations()
        isConnecting = true
        mailboxPhase = .loading
        defer { isConnecting = false }

        status = "Resolving accounts..."
        do {
            let result = try await store.connectAll()
            trace(op, "resolved-accounts", ["count": String(result.accounts.count)])
            // Before any sync: mail that came while the app was closed is sorted by it (#339).
            await checkSortingRules()
            apply(
                snapshot: MailboxSnapshot(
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
            let promptedForCredential = result.errors.contains { failure in
                promptForCredential(failure.error, opId: op)
            }

            if let lastError = result.errors.last?.message, !promptedForCredential {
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
            // The system is asked only for banners chosen (#323), never cold.
            await settleBannerChoice()
            if Self.asksPermissionAtLaunch(bannerChoice) { await requestNotificationPermission() }
            diagnosticsIdleAvailable = true
            await refreshDiagnosticsSnapshot()
            startIdleWatch()
            startBackfillForAllAccounts()
            drainAllOutboxes()
            checkAllAutoReplies()
            checkAllMaskedEmails()
            syncAllContacts()
            await startPushIfChosen()
            #if os(iOS)
            Self.scheduleBackgroundRefresh()
            #endif
            await showFirstRunIfDue()
            hasPerformedInitialConnect = true
        } catch {
            let msg = errorMessage(error)
            if case .NeedsSetup = error as? FfiError {
                status = "Account setup required"
                needsSetup = true
                trace(op, "setup-needed")
                return
            }
            if promptForCredential(error as? FfiError, opId: op) {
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
            await clearQuietBanners()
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

    func submitToken() async {
        guard !tokenInput.isEmpty else { return }
        let leftBehind: String?
        do {
            leftBehind = try await replaceToken()
        } catch {
            status = "Failed to store token: \(errorMessage(error))"
            return
        }
        await connect()
        if let leftBehind { status = leftBehind }
    }

    /// Store the token typed for the account asked about. Its push
    /// subscription is the old token's (#366): what's left of it, if anything.
    func replaceToken() async throws -> String? {
        // Before the first wait: another prompt may replace them.
        let (accountId, username, url) = (tokenPromptAccountId, tokenPromptUsername, tokenPromptJmapUrl)
        let token = tokenInput
        let leftBehind = await releasePushSubscription(beforeReplacing: accountId)
        try tokenStorer(username, url, token)
        await newCredentialStored(accountId)
        if tokenPromptAccountId == accountId {
            needsToken = false
            tokenInput = ""
        }
        return leftBehind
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

            status = "Exchanging authorization code..."
            let tokens = try await completeOAuth(oauthStart, callbackURL: callbackURL, redirectUri: redirectUri)

            let grant = FfiOAuthGrant(
                issuer: oauthStart.issuer,
                client_id: oauthStart.client_id,
                resource: oauthStart.resource,
                token_endpoint: oauthStart.token_endpoint,
                scope: tokens.scope
            )
            let url = setupJmapUrl
            let (access, refresh) = (tokens.access_token.toString(), tokens.refresh_token.toString())
            await signInSetup {
                try await ffi_setup_verify_oauth(url, grant, access, refresh)
            }
        } catch let error as ASWebAuthenticationSessionError
            where error.code == .canceledLogin
        {
            status = "OAuth sign-in cancelled"
        } catch {
            status = "OAuth failed: \(errorMessage(error))"
        }
    }

    /// Check the URL the sign-in page sent back and exchange its code.
    /// ffi_oauth_complete checks `state`, the issuer (`iss`) and any error
    /// the server sent, the same checks as the desktop clients.
    private func completeOAuth(
        _ oauthStart: FfiOAuthStartResult,
        callbackURL: URL,
        redirectUri: String
    ) async throws -> FfiTokenResult {
        try await ffi_oauth_complete(
            FfiOAuthCallback(
                callback_url: callbackURL.absoluteString.intoRustString(),
                redirect_uri: redirectUri.intoRustString(),
                state: oauthStart.state.toString().intoRustString(),
                issuer: oauthStart.issuer.toString().intoRustString(),
                issuer_parameter: oauthStart.issuer_parameter,
                token_endpoint: oauthStart.token_endpoint.toString().intoRustString(),
                client_id: oauthStart.client_id.toString().intoRustString(),
                resource: oauthStart.resource.toString().intoRustString(),
                pkce_verifier: oauthStart.pkce_verifier.toString().intoRustString(),
                optional_scope: oauthStart.optional_scope.toString().intoRustString()
            )
        )
    }

    /// Prompt for what a rejected credential needs: sign in again (OAuth) or
    /// a new token. False for any other error.
    func promptForCredential(_ error: FfiError?, opId: String) -> Bool {
        switch error {
        case .TokenNeeded(let accountId, let username, let jmapUrl):
            tokenPromptAccountId = accountId.toString()
            tokenPromptUsername = username.toString()
            tokenPromptJmapUrl = jmapUrl.toString()
            status = "Token required for \(tokenPromptUsername)"
            needsToken = true
            trace(opId, "token-needed", ["accountId": tokenPromptAccountId])
            return true
        case .OAuthReauth(let accountId):
            guard loadOAuthReauth(accountId: accountId.toString()) else { return false }
            status = "Re-authorization needed for \(reauthLabel)"
            needsOAuthReauth = true
            trace(opId, "oauth-reauth-needed", ["accountId": reauthAccountId])
            return true
        case .ConfirmMailbox(let accountId, let confirmationId, let question):
            ask(
                MailboxQuestion(
                    accountId: accountId.toString(), text: question.toString(),
                    asked: .connecting(confirmationId: confirmationId.toString())))
            status = "Is this your mailbox?"
            trace(opId, "mailbox-question", ["accountId": accountId.toString()])
            return true
        default:
            return false
        }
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
        return true
    }

    /// Who a re-auth is for: the username, or the account's label when the
    /// account has none (OAuth setup doesn't ask for one).
    var reauthLabel: String {
        if !reauthUsername.isEmpty { return reauthUsername }
        return accounts.first { $0.id == reauthAccountId }?.label ?? "this account"
    }

    func submitOAuthReauth() async {
        // Fixed before the first wait: another account's re-auth prompt can
        // change these while the browser is open.
        let accountId = reauthAccountId
        let jmapUrl = reauthJmapUrl
        let redirectUri = "com.neverlight.mail://callback"
        isOAuthInProgress = true
        status = "Discovering OAuth server..."
        defer { isOAuthInProgress = false }

        do {
            // A new registration, as for a new account (-08 §4.5).
            let oauthStart = try await ffi_oauth_start(jmapUrl, redirectUri)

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

            status = "Exchanging authorization code..."
            let tokens = try await completeOAuth(oauthStart, callbackURL: callbackURL, redirectUri: redirectUri)

            // The browser may be signed in as someone else: nothing of the
            // old sign-in is touched until this one is the account's own.
            let grant = FfiOAuthGrant(
                issuer: oauthStart.issuer,
                client_id: oauthStart.client_id,
                resource: oauthStart.resource,
                token_endpoint: oauthStart.token_endpoint,
                scope: tokens.scope
            )
            let reauth = try await ffi_reauth_verify(
                accountId, grant, tokens.access_token.toString(), tokens.refresh_token.toString())

            try await finishReauth(reauth, accountId: accountId)
        } catch let error as ASWebAuthenticationSessionError
            where error.code == .canceledLogin
        {
            status = "OAuth re-authorization cancelled"
        } catch {
            status = "OAuth re-auth failed: \(errorMessage(error))"
        }
    }
}
