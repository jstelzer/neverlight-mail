import Foundation

extension MailStore {
    nonisolated static func convertAccounts(_ list: FfiAccountList) -> [AccountInfo] {
        var result: [AccountInfo] = []
        for i in 0..<list.account_count() {
            if let acct = list.account_at(i) {
                result.append(AccountInfo(
                    id: acct.id.toString(),
                    label: acct.label.toString(),
                    jmapUrl: acct.jmap_url.toString(),
                    username: acct.username.toString(),
                    email: acct.email.toString()
                ))
            }
        }
        return result
    }

    nonisolated static func convertFolders(_ list: FfiFolderList, accountId: String) -> [FolderInfo] {
        var result: [FolderInfo] = []
        for i in 0..<list.folder_count() {
            if let f = list.folder_at(i) {
                result.append(FolderInfo(
                    name: f.name.toString(),
                    path: f.path.toString(),
                    unreadCount: f.unread_count,
                    totalCount: f.total_count,
                    mailboxId: f.mailbox_id.toString(),
                    accountId: accountId,
                    role: f.role?.toString(),
                    sortOrder: f.sort_order
                ))
            }
        }
        return result.sorted { folderSortKey($0) < folderSortKey($1) }
    }

    nonisolated static func folderSortKey(_ folder: FolderInfo) -> (Int, String) {
        if let role = folder.role {
            let rolePriority: [String: Int] = [
                "inbox": 0,
                "drafts": 1,
                "sent": 2,
                "archive": 3,
                "junk": 4,
                "trash": 5,
            ]
            if let rank = rolePriority[role] {
                return (rank, folder.name.lowercased())
            }
        }
        let namePriority: [String: Int] = [
            "INBOX": 0,
            "DRAFTS": 1,
            "SENT": 2, "SENT MAIL": 2, "SENT ITEMS": 2,
            "ARCHIVE": 3,
            "JUNK": 4, "SPAM": 4,
            "TRASH": 5, "DELETED ITEMS": 5,
        ]
        let rank = namePriority[folder.name.uppercased()] ?? 99
        return (rank, folder.name.lowercased())
    }

    /// One email (a search hit or a conversation email).
    nonisolated static func messageInfo(_ m: FfiMessageSummary) -> MessageInfo {
        let emailId = m.email_id.toString()
        let mailboxId = m.mailbox_id.toString()
        let accountId = m.account_id.toString()
        let from = m.from.toString()
        return MessageInfo(
            id: "\(accountId)-\(mailboxId)-\(emailId)",
            emailId: emailId,
            subject: m.subject.toString(),
            from: from,
            to: m.to.toString(),
            date: m.date.toString(),
            isRead: m.is_read,
            isStarred: m.is_starred,
            hasAttachments: m.has_attachments,
            messageCount: 1,
            unreadCount: m.is_read ? 0 : 1,
            participants: from,
            timestamp: m.timestamp,
            mailboxId: mailboxId,
            accountId: accountId,
            threadId: m.thread_id?.toString(),
            messageId: { let s = m.message_id.toString(); return s.isEmpty ? nil : s }(),
            inReplyTo: m.in_reply_to?.toString()
        )
    }

    /// Thread-list rows, in list order.
    nonisolated static func convertThreads(_ list: FfiThreadList) -> [MessageInfo] {
        var result: [MessageInfo] = []
        for i in 0..<list.thread_count() {
            guard let t = list.thread_at(i), let m = list.latest_at(i) else { continue }
            let latest = messageInfo(m)
            let threadId = t.thread_id.toString()
            let accountId = t.account_id.toString()
            let mailboxId = t.mailbox_id.toString()
            result.append(MessageInfo(
                id: "\(accountId)-\(mailboxId)-\(threadId)",
                emailId: latest.emailId,
                subject: latest.subject,
                from: latest.from,
                to: latest.to,
                date: latest.date,
                isRead: t.unread_count == 0,
                isStarred: t.is_starred,
                hasAttachments: t.has_attachments,
                messageCount: t.message_count,
                unreadCount: t.unread_count,
                participants: t.participants.toString(),
                timestamp: latest.timestamp,
                mailboxId: mailboxId,
                accountId: accountId,
                threadId: threadId,
                messageId: latest.messageId,
                inReplyTo: latest.inReplyTo
            ))
        }
        return result
    }

    /// Search hits, newest first, one per email.
    nonisolated static func convertMessages(_ list: FfiMessageList) -> [MessageInfo] {
        var byKey: [String: MessageInfo] = [:]
        for i in 0..<list.message_count() {
            guard let m = list.message_at(i) else { continue }
            let message = messageInfo(m)
            let dedupeKey = "\(message.accountId):\(message.emailId)"
            if let existing = byKey[dedupeKey], existing.timestamp > message.timestamp {
                continue
            }
            byKey[dedupeKey] = message
        }
        return byKey.values.sorted { lhs, rhs in
            if lhs.timestamp != rhs.timestamp { return lhs.timestamp > rhs.timestamp }
            return lhs.emailId > rhs.emailId
        }
    }

    /// A conversation's emails, oldest first (as the engine returns them).
    nonisolated static func convertConversation(_ list: FfiMessageList) -> [MessageInfo] {
        (0..<list.message_count()).compactMap { i in
            list.message_at(i).map(messageInfo)
        }
    }

    nonisolated static func convertBodyPayload(_ result: FfiBodyResult) -> MailStoreBodyPayload {
        var attachments: [MailStoreAttachmentPayload] = []
        for i in 0..<result.attachment_count() {
            if let info = result.attachment_info_at(i) {
                let bytes = result.attachment_bytes_at(i)
                let data = Data(bytes: bytes.as_ptr(), count: bytes.count)
                attachments.append(MailStoreAttachmentPayload(
                    id: Int(i),
                    filename: info.filename.toString(),
                    mimeType: info.mime_type.toString(),
                    dataSize: info.data_size,
                    isImage: info.is_image,
                    data: data
                ))
            }
        }
        return MailStoreBodyPayload(
            markdown: result.body_markdown().toString(),
            plain: result.body_plain().toString(),
            attachments: attachments
        )
    }
}
