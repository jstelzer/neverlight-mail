import Foundation

/// A message in an account's outbox (#11).
struct OutboxItem: Identifiable, Sendable, Equatable {
    /// The draft's ID.
    let id: String
    let accountId: String
    let to: String
    let subject: String
    let queuedAt: Date
    let state: OutboxState
}

/// Where a message in the outbox stands.
enum OutboxState: Sendable, Equatable {
    /// Waiting to be sent at `nextAttemptAt`, after `attempts` failed tries.
    case queued(attempts: UInt32, nextAttemptAt: Date?, lastError: String?)
    /// Being sent right now: it can't be changed.
    case sending
    /// Refused for good: sent again only by a retry.
    case failed(attempts: UInt32, error: String)
}

/// What a drain did.
struct OutboxDrained: Sendable {
    let sent: Int
    let failed: Int
    /// When to drain again; nil when nothing waits.
    let nextAttemptAt: Date?
}

/// What taking a message out of the outbox did.
enum OutboxUnqueued: Sendable {
    /// It's a draft again.
    case done
    /// It's being sent right now, so it stays.
    case sending
    /// It wasn't in the outbox (sent or discarded meanwhile).
    case notQueued
}

extension MailStore {
    private func outboxSession(_ accountId: String) throws -> FfiJmapSession {
        guard let session = sessions[accountId] else { throw MailStoreError.noSession }
        return session
    }

    /// Queue a saved draft for sending. No network: a drain sends it.
    func queueDraft(accountId: String, draftId: String) async throws {
        _ = try await outboxSession(accountId).queue_draft(draftId)
    }

    /// Send what's due in the account's outbox.
    func drainOutbox(accountId: String) async throws -> OutboxDrained {
        let drained = try await outboxSession(accountId).drain_outbox()
        return OutboxDrained(
            sent: Int(drained.sent),
            failed: Int(drained.failed),
            nextAttemptAt: drained.next_attempt_at.map(Self.date(ms:))
        )
    }

    /// The account's From addresses again, after a send changed which was
    /// used last (#152). `nil` without a session.
    func refreshSenders(accountId: String) async -> [String]? {
        guard let session = sessions[accountId],
            let index = accounts.firstIndex(where: { $0.id == accountId })
        else { return nil }
        guard let list = try? await session.ordered_senders() else { return nil }
        let senders = Self.senders(list)
        accounts[index].senderAddresses = senders
        return senders
    }

    /// The bridge's From list as Swift strings.
    static func senders(_ list: FfiSenders) -> [String] {
        (0..<list.sender_count()).compactMap { list.sender_at($0)?.toString() }
    }

    /// Queue a failed or waiting message to go now.
    func retryOutbox(accountId: String, draftId: String) async throws {
        _ = try await outboxSession(accountId).retry_outbox(draftId)
    }

    /// Take a message out of the outbox, a draft again.
    func unqueueOutbox(accountId: String, draftId: String) async throws -> OutboxUnqueued {
        switch try await outboxSession(accountId).unqueue_outbox(draftId) {
        case .Done: return .done
        case .Sending: return .sending
        case .NotQueued: return .notQueued
        }
    }

    /// The account's outbox, oldest first.
    func outbox(accountId: String) async throws -> [OutboxItem] {
        let list = try await outboxSession(accountId).outbox()
        var items: [OutboxItem] = []
        for index in 0..<list.outbox_count() {
            guard let item = list.outbox_at(index) else { continue }
            items.append(Self.outboxItem(item, accountId: accountId))
        }
        return items
    }

    private static func outboxItem(_ item: FfiOutboxItem, accountId: String) -> OutboxItem {
        let state: OutboxState
        switch item.state {
        case .Queued:
            state = .queued(
                attempts: item.attempts,
                nextAttemptAt: item.next_attempt_at.map(date(ms:)),
                lastError: item.error?.toString()
            )
        case .Sending:
            state = .sending
        case .Failed:
            state = .failed(attempts: item.attempts, error: item.error?.toString() ?? "Not sent")
        }
        return OutboxItem(
            id: item.draft_id.toString(),
            accountId: accountId,
            to: item.to.toString(),
            subject: item.subject.toString(),
            queuedAt: date(ms: item.queued_at),
            state: state
        )
    }

    private static func date(ms: Int64) -> Date {
        Date(timeIntervalSince1970: Double(ms) / 1000)
    }
}
