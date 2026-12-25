import Foundation

extension MailStore {
    func sessionCount() -> Int {
        sessions.count
    }

    func connectAll() async throws -> MailStoreConnectResult {
        // Stored mail an earlier removal couldn't delete. What fails is
        // logged, and tried again by the next connect.
        _ = try? await ffi_finish_removals()
        let accountList = try ffi_resolve_accounts()
        accounts = Self.convertAccounts(accountList).filter { !removedAccounts.contains($0.id) }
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
        for account in accounts {
            do {
                let sess = try await ffi_connect_account(account.id)
                guard keep(sess, for: account.id) else { continue }
                // The session's sender: the configured address, else the
                // server identity it resolved to; plus the From choices, the
                // last sent from first (#152).
                let sender = sess.sender_address().toString()
                let senders = Self.senders(try await sess.ordered_senders())
                // Looked up now: the list may have changed while connecting.
                if let index = accounts.firstIndex(where: { $0.id == account.id }) {
                    accounts[index] = AccountInfo(
                        id: account.id,
                        label: account.label,
                        jmapUrl: account.jmapUrl,
                        username: account.username,
                        email: account.email.isEmpty ? sender : account.email,
                        senderAddresses: senders
                    )
                }

                if let cached = try? await sess.load_cached_folders() {
                    let cachedFolders = Self.convertFolders(cached, accountId: account.id)
                    if !cachedFolders.isEmpty {
                        keep(cachedFolders, for: account.id)
                    }
                }

                let folderList = try await sess.fetch_folders()
                let liveFolders = Self.convertFolders(folderList, accountId: account.id)
                keep(liveFolders, for: account.id)
                startDraftUpload(of: account.id) { _ = try? await sess.push_pending_drafts() }
            } catch {
                guard !removedAccounts.contains(account.id) else { continue }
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
            selectedFolder = FolderInfo.inbox(in: folders) ?? folders.first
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

    /// Drafts saved offline or before the app quit go up to Drafts. A failure
    /// leaves them saved here for the next connect. Never for an account
    /// removed while it connected; one removed later stops it in the bridge.
    @discardableResult
    func startDraftUpload(of accountId: String, _ upload: @escaping @Sendable () async -> Void) -> Bool {
        guard !removedAccounts.contains(accountId) else { return false }
        Task { await upload() }
        return true
    }

    /// Connect the account again. Nil once connected; otherwise why not, for
    /// MailState.handleFailure.
    func reconnectAccount(_ accountId: String) async -> (any Error & Sendable)? {
        do {
            let session = try await ffi_connect_account(accountId)
            guard keep(session, for: accountId) else {
                return MailStoreError.accountSessionMissing(accountId)
            }
            reconnectAttempts[accountId] = 0
            lastError.removeValue(forKey: accountId)
            return nil
        } catch {
            guard !removedAccounts.contains(accountId) else {
                return MailStoreError.accountSessionMissing(accountId)
            }
            reconnectAttempts[accountId] = (reconnectAttempts[accountId] ?? 0) + 1
            lastError[accountId] = storeErrorMessage(error)
            return (error as? FfiError) ?? MailStoreError.accountSessionMissing(accountId)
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

    /// Core's reconnect delay (#17), counting the failure that led here.
    func reconnectDelay(_ accountId: String) -> TimeInterval {
        TimeInterval(ffi_reconnect_delay((reconnectAttempts[accountId] ?? 0) + 1))
    }
}
