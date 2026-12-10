import Foundation

extension MailStore {
    func sessionCount() -> Int {
        sessions.count
    }

    func connectAll() async throws -> MailStoreConnectResult {
        let accountList = try ffi_resolve_accounts()
        accounts = Self.convertAccounts(accountList)
        let accountIds = Set(accounts.map(\.id))
        sessions = sessions.filter { accountIds.contains($0.key) }
        foldersByAccount = foldersByAccount.filter { accountIds.contains($0.key) }

        guard !accounts.isEmpty else {
            sessions.removeAll()
            foldersByAccount = [:]
            return MailStoreConnectResult(
                accounts: [],
                foldersByAccount: [:],
                selectedFolder: nil,
                errors: []
            )
        }

        var errors: [AccountConnectFailure] = []
        for (index, account) in accounts.enumerated() {
            do {
                let sess = try await ffi_connect_account(account.id)
                sessions[account.id] = sess
                // The session's sender: the configured address, else the
                // server identity it resolved to; plus the From choices.
                let sender = sess.sender_address().toString()
                accounts[index] = AccountInfo(
                    id: account.id,
                    label: account.label,
                    jmapUrl: account.jmapUrl,
                    username: account.username,
                    email: account.email.isEmpty ? sender : account.email,
                    senderAddresses: sess.sender_choices().map { $0.as_str().toString() }
                )

                if let cached = try? await sess.load_cached_folders() {
                    let cachedFolders = Self.convertFolders(cached, accountId: account.id)
                    if !cachedFolders.isEmpty {
                        foldersByAccount[account.id] = cachedFolders
                    }
                }

                let folderList = try await sess.fetch_folders()
                let liveFolders = Self.convertFolders(folderList, accountId: account.id)
                foldersByAccount[account.id] = liveFolders
                // Drafts saved offline or before the app quit go up to Drafts.
                // A failure leaves them saved here for the next connect.
                Task { _ = try? await sess.push_pending_drafts() }
            } catch {
                errors.append(
                    AccountConnectFailure(
                        message: "Failed to connect \(account.label): \(storeErrorMessage(error))",
                        error: error as? FfiError
                    ))
            }
        }

        let selectedFolder: FolderInfo?
        if let firstAccount = accounts.first,
            let folders = foldersByAccount[firstAccount.id]
        {
            selectedFolder = folders.first(where: { $0.name.uppercased() == "INBOX" }) ?? folders.first
        } else {
            selectedFolder = nil
        }

        return MailStoreConnectResult(
            accounts: accounts,
            foldersByAccount: foldersByAccount,
            selectedFolder: selectedFolder,
            errors: errors
        )
    }

    func reconnectAccount(_ accountId: String) async -> Bool {
        do {
            let session = try await ffi_connect_account(accountId)
            sessions[accountId] = session
            reconnectAttempts[accountId] = 0
            lastError.removeValue(forKey: accountId)
            return true
        } catch {
            reconnectAttempts[accountId] = (reconnectAttempts[accountId] ?? 0) + 1
            lastError[accountId] = storeErrorMessage(error)
            return false
        }
    }

    @discardableResult
    func dropSession(_ accountId: String) -> String? {
        guard sessions.removeValue(forKey: accountId) != nil else { return nil }
        let label = accounts.first(where: { $0.id == accountId })?.label
        return label ?? accountId
    }

    func hasSession(_ accountId: String) -> Bool {
        sessions[accountId] != nil
    }

    func reconnectBackoff(_ accountId: String) -> TimeInterval {
        let attempts = reconnectAttempts[accountId] ?? 0
        switch attempts {
        case 0: return 5
        case 1: return 15
        case 2: return 30
        default: return 60
        }
    }

    func forceResetRefreshLane() -> UInt64 {
        refreshIsRefreshing = false
        refreshPending = false
        operationGeneration &+= 1
        return operationGeneration
    }
}
