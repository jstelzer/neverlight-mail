import Foundation

extension MailStore {
    func fetchBody(
        accountHint: String?,
        emailId: String
    ) async throws -> MailStoreBodyPayload {
        guard let session = sessionFor(accountHint: accountHint) else {
            throw MailStoreError.noSession
        }
        let result = try await session.fetch_body(emailId)
        return Self.convertBodyPayload(result)
    }

    private func session(for message: MessageInfo) throws -> FfiJmapSession {
        guard let session = sessions[message.accountId] else {
            throw MailStoreError.accountSessionMissing(message.accountId)
        }
        return session
    }

    /// Set a flag on a row's thread: read state on all its emails in the
    /// mailbox, a star on the newest, an unstar on every starred one.
    func setThreadFlag(message: MessageInfo, flag: String, value: Bool) async throws {
        try await session(for: message).set_thread_flag(
            message.mailboxId, message.threadKey, message.emailId, flag, value
        )
    }

    /// Move a row's thread (its emails in the row's mailbox).
    func moveThread(message: MessageInfo, destinationMailboxId: String) async throws {
        try await session(for: message).move_thread(
            message.mailboxId, message.threadKey, message.emailId, destinationMailboxId
        )
    }

    func mutateMove(
        message: MessageInfo,
        destination: FolderInfo,
        applyLocalMutation: Bool = true
    ) async throws -> MailStoreMutationResult {
        let sourceAccountId = accountId(for: message.mailboxId)
        try await moveThread(message: message, destinationMailboxId: destination.mailboxId)
        if applyLocalMutation {
            if let sourceAccountId {
                removeMessageFromMailbox(
                    accountId: sourceAccountId,
                    mailboxId: message.mailboxId,
                    messageId: message.id
                )
            }
            if message.unreadCount > 0 {
                let delta = Int32(clamping: message.unreadCount)
                if let sourceAccountId {
                    applyUnreadDelta(accountId: sourceAccountId, mailboxId: message.mailboxId, delta: -delta)
                }
                applyUnreadDelta(accountId: destination.accountId, mailboxId: destination.mailboxId, delta: delta)
            }
        }
        let postcondition = await verifyMessageRemovedPostcondition(
            message: message,
            sourceAccountId: sourceAccountId
        )
        return MailStoreMutationResult(
            action: .move,
            sourceAccountId: sourceAccountId,
            sourceMailboxId: message.mailboxId,
            destinationAccountId: destination.accountId,
            destinationMailboxId: destination.mailboxId,
            destinationFolderName: destination.name,
            postcondition: postcondition
        )
    }

    /// Delete moves the row's thread to Trash. Rows already in Trash (or
    /// in an account without one) can't be deleted permanently yet.
    func mutateDelete(message: MessageInfo, applyLocalMutation: Bool = true) async throws -> MailStoreMutationResult {
        guard let trash = trashFolder(for: message.mailboxId), message.mailboxId != trash.mailboxId else {
            throw MailStoreError.permanentDeleteUnsupported
        }
        let moved = try await mutateMove(
            message: message,
            destination: trash,
            applyLocalMutation: applyLocalMutation
        )
        return MailStoreMutationResult(
            action: .delete,
            sourceAccountId: moved.sourceAccountId,
            sourceMailboxId: moved.sourceMailboxId,
            destinationAccountId: moved.destinationAccountId,
            destinationMailboxId: moved.destinationMailboxId,
            destinationFolderName: moved.destinationFolderName,
            postcondition: moved.postcondition
        )
    }

    func beginOptimisticDelete(message: MessageInfo) -> MailStoreOptimisticDeleteContext {
        let sourceAccountId = accountId(for: message.mailboxId)
        let unreadAdjusted = message.unreadCount > 0 && sourceAccountId != nil
        if let sourceAccountId {
            removeMessageFromMailbox(
                accountId: sourceAccountId,
                mailboxId: message.mailboxId,
                messageId: message.id
            )
            if unreadAdjusted {
                applyUnreadDelta(
                    accountId: sourceAccountId,
                    mailboxId: message.mailboxId,
                    delta: -Int32(clamping: message.unreadCount)
                )
            }
        }
        return MailStoreOptimisticDeleteContext(
            sourceAccountId: sourceAccountId,
            sourceMailboxId: message.mailboxId,
            message: message,
            unreadAdjusted: unreadAdjusted
        )
    }

    func rollbackOptimisticDelete(_ context: MailStoreOptimisticDeleteContext) {
        guard let sourceAccountId = context.sourceAccountId else { return }
        upsertMessageInMailbox(
            accountId: sourceAccountId,
            mailboxId: context.sourceMailboxId,
            message: context.message
        )
        if context.unreadAdjusted {
            applyUnreadDelta(
                accountId: sourceAccountId,
                mailboxId: context.sourceMailboxId,
                delta: Int32(clamping: context.message.unreadCount)
            )
        }
    }

    /// Mark the row's thread read if anything in it is unread, else unread.
    func mutateToggleRead(message: MessageInfo) async throws -> MailStoreFlagMutationResult {
        let sourceAccountId = accountId(for: message.mailboxId)
        let markRead = message.unreadCount > 0
        try await setThreadFlag(message: message, flag: "seen", value: markRead)
        var updated = message
        updated.isRead = markRead
        // Marking unread touches every email of the thread in the mailbox;
        // the exact count arrives with the next page load.
        updated.unreadCount = markRead ? 0 : max(message.unreadCount, 1)
        if let sourceAccountId {
            upsertMessageInMailbox(
                accountId: sourceAccountId,
                mailboxId: message.mailboxId,
                message: updated
            )
            let delta = Int32(clamping: message.unreadCount)
            applyUnreadDelta(
                accountId: sourceAccountId,
                mailboxId: message.mailboxId,
                delta: markRead ? -delta : 1
            )
        }
        return MailStoreFlagMutationResult(
            sourceAccountId: sourceAccountId,
            mailboxId: message.mailboxId,
            updatedMessage: updated
        )
    }

    func mutateToggleStar(message: MessageInfo) async throws -> MailStoreFlagMutationResult {
        let sourceAccountId = accountId(for: message.mailboxId)
        let newValue = !message.isStarred
        try await setThreadFlag(message: message, flag: "flagged", value: newValue)
        var updated = message
        updated.isStarred = newValue
        if let sourceAccountId {
            upsertMessageInMailbox(
                accountId: sourceAccountId,
                mailboxId: message.mailboxId,
                message: updated
            )
        }
        return MailStoreFlagMutationResult(
            sourceAccountId: sourceAccountId,
            mailboxId: message.mailboxId,
            updatedMessage: updated
        )
    }

    /// The row's conversation from the cache, oldest first.
    func cachedConversation(for message: MessageInfo) async throws -> [MessageInfo] {
        let result = try await session(for: message).cached_conversation(message.threadKey, message.mailboxId)
        return Self.convertConversation(result)
    }

    /// The row's conversation as the server has it, oldest first.
    func loadConversation(for message: MessageInfo) async throws -> [MessageInfo] {
        let result = try await session(for: message).load_conversation(message.threadKey, message.mailboxId)
        return Self.convertConversation(result)
    }

    func search(query: String, accountHint: String?) async throws -> [MessageInfo] {
        let session: FfiJmapSession?
        if let accountHint {
            session = sessions[accountHint]
        } else {
            session = sessions.values.first
        }
        guard let session else { throw MailStoreError.noSession }
        let result = try await session.search(query)
        return Self.convertMessages(result)
    }

    func sendMessage(
        accountHint: String?,
        from: String,
        to: String,
        subject: String,
        body: String,
        inReplyTo: String?,
        references: String?
    ) async throws {
        let session: FfiJmapSession?
        if let accountHint {
            session = sessions[accountHint]
        } else {
            session = sessions.values.first
        }
        guard let session else { throw MailStoreError.noSession }
        let headers = Self.messageHeaders(
            from: from, to: to, subject: subject, inReplyTo: inReplyTo, references: references
        )
        try await session.send_message(headers, body)
    }

    func sendMessageWithAttachments(
        accountHint: String?,
        from: String,
        to: String,
        subject: String,
        body: String,
        inReplyTo: String?,
        references: String?,
        attachments: [ComposeAttachment]
    ) async throws {
        let session: FfiJmapSession?
        if let accountHint {
            session = sessions[accountHint]
        } else {
            session = sessions.values.first
        }
        guard let session else { throw MailStoreError.noSession }
        let ffiAtts = ffi_new_attachments()
        for att in attachments {
            let rustVec = RustVec<UInt8>()
            for byte in att.data {
                rustVec.push(value: byte)
            }
            ffiAtts.add(att.filename, att.mimeType, rustVec)
        }
        let headers = Self.messageHeaders(
            from: from, to: to, subject: subject, inReplyTo: inReplyTo, references: references
        )
        try await session.send_message_with_attachments(headers, body, ffiAtts)
    }

    /// Which of `recipients` (a displayed address list) to reply from: one
    /// the account's identities allow. `nil` when none is.
    func replySender(accountId: String, recipients: String) -> String? {
        guard let session = sessions[accountId] else { return nil }
        let sender = session.reply_sender(recipients).toString()
        return sender.isEmpty ? nil : sender
    }

    /// Headers for an outgoing message. An empty `from` sends as the
    /// session's default address.
    private nonisolated static func messageHeaders(
        from: String,
        to: String,
        subject: String,
        inReplyTo: String?,
        references: String?
    ) -> FfiMessageHeaders {
        FfiMessageHeaders(
            from: RustString(from),
            to: RustString(to),
            subject: RustString(subject),
            in_reply_to: inReplyTo.map { RustString($0) },
            references: references.map { RustString($0) }
        )
    }
}
