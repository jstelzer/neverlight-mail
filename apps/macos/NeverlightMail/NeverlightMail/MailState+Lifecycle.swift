import SwiftUI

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
            messageBody = nil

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
            if let lastError = result.errors.last {
                status = lastError
                mailboxPhase = .error
                trace(op, "partial-failure", ["error": lastError])
            } else {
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
            if msg.hasPrefix("TOKEN_NEEDED:") {
                let parts = msg.split(separator: ":").map(String.init)
                if parts.count >= 4 {
                    tokenPromptAccountId = parts[1]
                    tokenPromptUsername = parts[2]
                    tokenPromptJmapUrl = parts[3]
                    status = "Token required for \(parts[2])"
                    needsToken = true
                    trace(op, "token-needed", ["accountId": parts[1], "username": parts[2]])
                    return
                }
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
            await reconcileFocusedFoldersOnIOS(reason: "scene-active", opId: beginOperation("focused-reconcile-active"))
            if !isSearching {
                requestRefresh()
            }
            await refreshDiagnosticsSnapshot()
        case .inactive:
            diagnosticsScenePhase = "inactive"
            trace(beginOperation("lifecycle"), "inactive")
            stopBackgroundRefresh()
            await cancelInFlightOperations()
            autoReadTask?.cancel()
            autoReadTask = nil
        case .background:
            diagnosticsScenePhase = "background"
            trace(beginOperation("lifecycle"), "background")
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
}
