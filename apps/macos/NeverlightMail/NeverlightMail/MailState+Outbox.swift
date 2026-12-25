import Foundation
import SwiftUI

/// The outbox (#11): Send queues the message, and each account drains its
/// outbox after connecting, on every refresh, after a queue or retry, and
/// when the next attempt is due. While anything waits or failed, an Outbox
/// row sits under the account's folders; its list offers Retry, Edit (back to
/// a draft) and Discard.
extension MailState {
    /// After a drain that failed outright (offline, say), the next try.
    private static let drainAgain: Duration = .seconds(60)

    func outbox(for accountId: String) -> [OutboxItem] {
        outboxByAccount[accountId] ?? []
    }

    /// Show an account's outbox in the list column.
    func openOutbox(_ accountId: String) {
        selectedFolder = nil
        selectedMessage = nil
        clearConversation()
        outboxAccount = accountId
        compactColumn = .content
        Task { await refreshOutbox(accountId) }
    }

    func drainAllOutboxes() {
        for account in accounts {
            Task { await drainOutbox(account.id) }
        }
    }

    /// After a send: the next new message starts on the From just used (#152).
    func refreshSenders(_ accountId: String) async {
        guard let senders = await store.refreshSenders(accountId: accountId),
            let index = accounts.firstIndex(where: { $0.id == accountId })
        else { return }
        accounts[index].senderAddresses = senders
    }

    /// Send what's due in an account's outbox, then wait for the next attempt.
    func drainOutbox(_ accountId: String) async {
        outboxDrainTasks[accountId]?.cancel()
        outboxDrainTasks[accountId] = nil
        let wait: Duration?
        do {
            let drained = try await store.drainOutbox(accountId: accountId)
            if drained.failed > 0 {
                status = "\(drained.failed) message\(drained.failed == 1 ? "" : "s") not sent: see the Outbox"
            } else if drained.sent > 0 {
                setTransientStatus(drained.sent == 1 ? "Message sent" : "\(drained.sent) messages sent")
            }
            if drained.sent > 0 {
                await refreshSenders(accountId)
            }
            wait = drained.nextAttemptAt.map { .seconds(max(0, $0.timeIntervalSinceNow)) }
        } catch MailStoreError.noSession {
            wait = nil  // Connecting drains it.
        } catch {
            // Only a due message makes a drain touch the server.
            Self.logger.warning("Outbox drain for \(accountId, privacy: .public) failed: \(errorMessage(error))")
            status = "Not sent yet, in the Outbox: \(errorMessage(error))"
            wait = Self.drainAgain
        }
        await refreshOutbox(accountId)
        guard let wait else { return }
        outboxDrainTasks[accountId] = Task {
            try? await Task.sleep(for: wait)
            guard !Task.isCancelled else { return }
            await self.drainOutbox(accountId)
        }
    }

    func refreshOutbox(_ accountId: String) async {
        guard let items = try? await store.outbox(accountId: accountId),
            !removedAccounts.contains(accountId)
        else { return }
        outboxByAccount[accountId] = items
        if items.isEmpty && outboxAccount == accountId {
            outboxAccount = nil
        }
    }

    func requestRetryOutbox(_ item: OutboxItem) {
        Task {
            do {
                try await store.retryOutbox(accountId: item.accountId, draftId: item.id)
                status = "Sending again…"
                await drainOutbox(item.accountId)
            } catch {
                status = "Couldn't retry: \(errorMessage(error))"
            }
        }
    }

    /// Take a message out of the outbox and open it in compose.
    func requestEditOutbox(_ item: OutboxItem) {
        Task {
            guard await unqueue(item, failing: "Couldn't edit it") else { return }
            await refreshOutbox(item.accountId)
            await resumeLocalDraft(accountId: item.accountId, draftId: item.id)
        }
    }

    /// Take a message out of the outbox and delete it, here and on the server.
    func requestDiscardOutbox(_ item: OutboxItem) {
        Task {
            guard await unqueue(item, failing: "Couldn't discard it") else { return }
            do {
                if let why = try await store.discardDraft(accountId: item.accountId, draftId: item.id) {
                    status = "Discarded here; still in Drafts on the server: \(why)"
                } else {
                    setTransientStatus("Discarded")
                }
            } catch {
                status = "Couldn't discard it: \(errorMessage(error))"
            }
            await refreshOutbox(item.accountId)
        }
    }

    /// Whether the message is out of the outbox (a draft again, or gone).
    private func unqueue(_ item: OutboxItem, failing: String) async -> Bool {
        do {
            switch try await store.unqueueOutbox(accountId: item.accountId, draftId: item.id) {
            case .done, .notQueued:
                return true
            case .sending:
                status = "It's being sent right now"
                return false
            }
        } catch {
            status = "\(failing): \(errorMessage(error))"
            return false
        }
    }
}
