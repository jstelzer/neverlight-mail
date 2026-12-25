import Foundation

extension MailState {
    /// Reread accounts from the config file. Works for accounts that can't
    /// connect, so a bad token or URL can be fixed here.
    func loadAccountSettings() {
        do {
            let list = try ffi_account_settings()
            settingsAccounts = (0..<list.settings_count()).compactMap { index in
                list.settings_at(index).map(Self.accountSettings)
            }
        } catch {
            settingsStatus = .failed(errorMessage(error))
        }
    }

    /// Save an edited account. An empty `token` keeps the stored one.
    func requestSaveAccountSettings(_ account: AccountSettings, token: String) {
        Task {
            await store.scheduleLatestLifecycleIntent(.saveAccountSettings) {
                await self.saveAccountSettings(account, token: token)
            }
        }
    }

    /// Remove an account, its stored token and its cached mail.
    func requestRemoveAccount(_ accountId: String) {
        Task {
            await store.scheduleLatestLifecycleIntent(.removeAccount) {
                await self.removeAccount(accountId)
            }
        }
    }

    func saveAccountSettings(_ account: AccountSettings, token: String) async {
        settingsStatus = .working
        let saved = settingsAccounts.first { $0.id == account.id }
        let change = Self.credentialChange(from: saved, to: account, token: token)
        var leftBehind: String?
        if case .replaced = change {
            // Its push subscription is the old credential's (#366).
            leftBehind = await releasePushSubscription(beforeReplacing: account.id)
        }
        do {
            try ffi_save_account_settings(Self.ffiSettings(account), token)
        } catch {
            settingsStatus = .failed(errorMessage(error))
            return
        }
        if case .replaced = change { await newCredentialStored(account.id) }
        loadAccountSettings()
        settingsStatus = .saved(accountId: account.id)
        await connect()
        if let leftBehind { status = leftBehind }
    }

    /// Whether a settings save signs the account in with another credential:
    /// a new token, or another server or username (core then drops the
    /// stored token, #154). An empty token keeps the stored one.
    nonisolated static func credentialChange(from saved: AccountSettings?, to edited: AccountSettings, token: String)
        -> CredentialChange
    {
        guard let saved else { return .kept }
        let moved = saved.jmapUrl != edited.jmapUrl || saved.username != edited.username
        return token.isEmpty && !moved ? .kept : .replaced
    }

    func removeAccount(_ accountId: String) async {
        settingsStatus = .working
        if let failure = await removePushSubscription(accountId: accountId) {
            let pushing = pushPreferences.holding.contains(accountId) || !pushPreferences.cleanup.contains(accountId)
            settingsStatus = .failed(
                pushing
                    ? "The account wasn't removed: its server still pushes to this device, and that couldn't be stopped (\(failure)). Try again once it connects."
                    : "The account wasn't removed: its push key couldn't be deleted from this device (\(failure)). Try again."
            )
            return
        }
        let removal: FfiRemoval
        do {
            removal = try await removeStored(accountId)
        } catch {
            settingsStatus = .failed(errorMessage(error))
            return
        }
        loadAccountSettings()
        settingsStatus =
            removal == .Done
            ? .idle
            : .failed(
                "The account was removed, but not all its mail stored on this device. The next connect tries again.")
        await connect()
    }

    /// Delete the account, then drop everything of it here, whether or not
    /// its stored mail could be deleted. An error: it's still configured.
    func removeStored(_ accountId: String) async throws -> FfiRemoval {
        let removal = try await accountRemover(accountId)
        // Its trusted senders (#215) go with it.
        trustPreferences.remove(accountId)
        trustLists[accountId] = nil
        // Before connecting: with no account left, or another that can't be
        // resolved, a connect stops early and would leave this one's mail.
        await forgetAccount(accountId)
        return removal
    }

    /// Sign an OAuth account in again from Settings, without waiting for its
    /// token to fail.
    func reauthorizeFromSettings(_ accountId: String) {
        guard loadOAuthReauth(accountId: accountId) else { return }
        requestOAuthReauth()
    }

    /// Open account setup from Settings. On iOS the settings sheet closes
    /// first; ContentView opens setup once it has.
    func addAccountFromSettings() {
        #if os(iOS)
        settingsFollowUp = .addAccount
        showSettings = false
        #else
        needsSetup = true
        #endif
    }

    func settingsSheetDismissed() {
        let next = settingsFollowUp
        settingsFollowUp = .none
        switch next {
        case .none: break
        case .addAccount: needsSetup = true
        case .askMailbox(let question): mailboxQuestion = question
        }
    }

    private static func accountSettings(_ ffi: FfiAccountSettings) -> AccountSettings {
        let historySync: HistorySyncSetting =
            switch ffi.history_sync {
            case .Off: .off
            case .On: .on(maxPerMailbox: ffi.max_per_mailbox)
            }
        let auth: AccountAuthKind =
            switch ffi.auth {
            case .Token: .token
            case .OAuth: .oauth
            }
        return AccountSettings(
            id: ffi.id.toString(),
            label: ffi.label.toString(),
            jmapUrl: ffi.jmap_url.toString(),
            username: ffi.username.toString(),
            emailAddresses: ffi.email_addresses.toString(),
            auth: auth,
            historySync: historySync
        )
    }

    private static func ffiSettings(_ account: AccountSettings) -> FfiAccountSettings {
        let (mode, cap): (FfiHistorySyncMode, UInt32?) =
            switch account.historySync {
            case .off: (.Off, nil)
            case .on(let max): (.On, max)
            }
        let auth: FfiAuthKind =
            switch account.auth {
            case .token: .Token
            case .oauth: .OAuth
            }
        return FfiAccountSettings(
            id: RustString(account.id),
            label: RustString(account.label),
            jmap_url: RustString(account.jmapUrl),
            username: RustString(account.username),
            email_addresses: RustString(account.emailAddresses),
            auth: auth,
            history_sync: mode,
            max_per_mailbox: cap
        )
    }
}
