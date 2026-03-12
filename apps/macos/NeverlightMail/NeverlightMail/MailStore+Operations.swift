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

    func setFlag(
        accountHint: String?,
        emailId: String,
        flag: String,
        value: Bool
    ) async throws {
        guard let session = sessionFor(accountHint: accountHint) else {
            throw MailStoreError.noSession
        }
        try await session.set_flag(emailId, flag, value)
    }

    func moveMessage(
        accountId: String,
        emailId: String,
        sourceMailboxId: String,
        destinationMailboxId: String
    ) async throws {
        guard let session = sessions[accountId] else {
            throw MailStoreError.accountSessionMissing(accountId)
        }
        try await session.move_message(emailId, sourceMailboxId, destinationMailboxId)
    }

    func mutateMove(
        message: MessageInfo,
        destination: FolderInfo,
        applyLocalMutation: Bool = true
    ) async throws -> MailStoreMutationResult {
        let sourceAccountId = accountId(for: message.mailboxId)
        try await moveMessage(
            accountId: destination.accountId,
            emailId: message.emailId,
            sourceMailboxId: message.mailboxId,
            destinationMailboxId: destination.mailboxId
        )
        if applyLocalMutation {
            if let sourceAccountId {
                removeMessageFromMailbox(
                    accountId: sourceAccountId,
                    mailboxId: message.mailboxId,
                    messageId: message.id
                )
            }
            if !message.isRead {
                if let sourceAccountId {
                    applyUnreadDelta(accountId: sourceAccountId, mailboxId: message.mailboxId, delta: -1)
                }
                applyUnreadDelta(accountId: destination.accountId, mailboxId: destination.mailboxId, delta: 1)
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

    func mutateDelete(message: MessageInfo, applyLocalMutation: Bool = true) async throws -> MailStoreMutationResult {
        if let trash = trashFolder(for: message.mailboxId), message.mailboxId != trash.mailboxId {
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

        let sourceAccountId = accountId(for: message.mailboxId)
        try await setFlag(
            accountHint: sourceAccountId,
            emailId: message.emailId,
            flag: "deleted",
            value: true
        )
        if applyLocalMutation {
            if let sourceAccountId {
                removeMessageFromMailbox(
                    accountId: sourceAccountId,
                    mailboxId: message.mailboxId,
                    messageId: message.id
                )
            }
            if !message.isRead, let sourceAccountId {
                applyUnreadDelta(accountId: sourceAccountId, mailboxId: message.mailboxId, delta: -1)
            }
        }
        let postcondition = await verifyMessageRemovedPostcondition(
            message: message,
            sourceAccountId: sourceAccountId
        )
        return MailStoreMutationResult(
            action: .delete,
            sourceAccountId: sourceAccountId,
            sourceMailboxId: message.mailboxId,
            destinationAccountId: nil,
            destinationMailboxId: nil,
            destinationFolderName: nil,
            postcondition: postcondition
        )
    }

    func beginOptimisticDelete(message: MessageInfo) -> MailStoreOptimisticDeleteContext {
        let sourceAccountId = accountId(for: message.mailboxId)
        let unreadAdjusted = !message.isRead && sourceAccountId != nil
        if let sourceAccountId {
            removeMessageFromMailbox(
                accountId: sourceAccountId,
                mailboxId: message.mailboxId,
                messageId: message.id
            )
            if unreadAdjusted {
                applyUnreadDelta(accountId: sourceAccountId, mailboxId: message.mailboxId, delta: -1)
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
            applyUnreadDelta(accountId: sourceAccountId, mailboxId: context.sourceMailboxId, delta: 1)
        }
    }

    func mutateToggleRead(message: MessageInfo) async throws -> MailStoreFlagMutationResult {
        let sourceAccountId = accountId(for: message.mailboxId)
        let newValue = !message.isRead
        try await setFlag(
            accountHint: sourceAccountId,
            emailId: message.emailId,
            flag: "seen",
            value: newValue
        )
        let updated = MessageInfo(
            id: message.id,
            emailId: message.emailId,
            subject: message.subject,
            from: message.from,
            to: message.to,
            date: message.date,
            isRead: newValue,
            isStarred: message.isStarred,
            hasAttachments: message.hasAttachments,
            threadDepth: message.threadDepth,
            timestamp: message.timestamp,
            mailboxId: message.mailboxId,
            accountId: message.accountId,
            threadId: message.threadId,
            messageId: message.messageId,
            inReplyTo: message.inReplyTo
        )
        if let sourceAccountId {
            upsertMessageInMailbox(
                accountId: sourceAccountId,
                mailboxId: message.mailboxId,
                message: updated
            )
            applyUnreadDelta(
                accountId: sourceAccountId,
                mailboxId: message.mailboxId,
                delta: newValue ? -1 : 1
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
        try await setFlag(
            accountHint: sourceAccountId,
            emailId: message.emailId,
            flag: "flagged",
            value: newValue
        )
        let updated = MessageInfo(
            id: message.id,
            emailId: message.emailId,
            subject: message.subject,
            from: message.from,
            to: message.to,
            date: message.date,
            isRead: message.isRead,
            isStarred: newValue,
            hasAttachments: message.hasAttachments,
            threadDepth: message.threadDepth,
            timestamp: message.timestamp,
            mailboxId: message.mailboxId,
            accountId: message.accountId,
            threadId: message.threadId,
            messageId: message.messageId,
            inReplyTo: message.inReplyTo
        )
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

    func loadThread(accountId: String, threadId: String, mailboxIdsCsv: String) async throws -> [MessageInfo] {
        guard let session = sessions[accountId] else {
            throw MailStoreError.noSession
        }
        let result = try await session.load_thread(threadId, mailboxIdsCsv)
        return Self.convertMessagesChronological(result)
    }

    func inboxAndSentMailboxIds(accountId: String) -> [String] {
        guard let folders = foldersByAccount[accountId] else { return [] }
        var ids: [String] = []
        if let inbox = folders.first(where: { $0.role == "inbox" || $0.name.uppercased() == "INBOX" }) {
            ids.append(inbox.mailboxId)
        }
        if let sent = folders.first(where: { $0.role == "sent" || ["SENT", "SENT MAIL", "SENT ITEMS"].contains($0.name.uppercased()) }) {
            ids.append(sent.mailboxId)
        }
        return ids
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
        try await session.send_message(to, subject, body, inReplyTo, references)
    }

    func sendMessageWithAttachments(
        accountHint: String?,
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
        try await session.send_message_with_attachments(
            to, subject, body, inReplyTo, references, ffiAtts
        )
    }
}
