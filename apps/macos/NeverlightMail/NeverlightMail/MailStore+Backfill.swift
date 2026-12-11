import Foundation

extension MailStore {
    // MARK: - Backfill

    struct BackfillEvent: Sendable {
        enum Kind: Sendable {
            case started(mailboxCount: Int)
            case folderDone(mailboxId: String)
            case error(mailboxId: String?, message: String)
            case finished
            case paused
            case resumed
        }
        let accountId: String
        let kind: Kind
    }

    /// History sync for an account that opts in (`history_sync` in its
    /// config): walk each folder, Inbox and Sent first, one batch of older
    /// threads at a time until the folder is done. Accounts that don't opt in
    /// get no folders and the task ends at once.
    func startBackfill(accountId: String, onEvent: @escaping @MainActor @Sendable (BackfillEvent) async -> Void) {
        backfillTasks[accountId]?.cancel()
        backfillTasks[accountId] = Task {
            defer { backfillTasks.removeValue(forKey: accountId) }
            guard let session = sessions[accountId] else { return }
            let mailboxIds: [String]
            do {
                let list = try await session.history_sync_folders()
                mailboxIds = (0..<list.folder_count()).compactMap { list.folder_at($0)?.mailbox_id.toString() }
            } catch {
                await onEvent(
                    BackfillEvent(accountId: accountId, kind: .error(mailboxId: nil, message: storeErrorMessage(error)))
                )
                return
            }
            guard !mailboxIds.isEmpty else { return }

            await onEvent(BackfillEvent(accountId: accountId, kind: .started(mailboxCount: mailboxIds.count)))
            folders: for mailboxId in mailboxIds {
                while true {
                    guard !Task.isCancelled else { break folders }
                    if backfillPaused {
                        await onEvent(BackfillEvent(accountId: accountId, kind: .paused))
                        while backfillPaused, !Task.isCancelled {
                            try? await Task.sleep(for: .milliseconds(500))
                        }
                        guard !Task.isCancelled else { break folders }
                        await onEvent(BackfillEvent(accountId: accountId, kind: .resumed))
                    }
                    do {
                        let step = try await session.backfill_batch(mailboxId)
                        if case .Done = step {
                            await onEvent(BackfillEvent(accountId: accountId, kind: .folderDone(mailboxId: mailboxId)))
                            break
                        }
                        try? await Task.sleep(for: .seconds(2))
                    } catch {
                        // Left for the next run.
                        await onEvent(
                            BackfillEvent(
                                accountId: accountId,
                                kind: .error(mailboxId: mailboxId, message: storeErrorMessage(error))))
                        break
                    }
                }
            }
            await onEvent(BackfillEvent(accountId: accountId, kind: .finished))
        }
    }

    func pauseBackfill() {
        backfillPaused = true
    }

    func resumeBackfill() {
        backfillPaused = false
    }

    func cancelBackfillTasks() {
        for task in backfillTasks.values {
            task.cancel()
        }
        backfillTasks.removeAll()
        backfillPaused = false
    }
}
