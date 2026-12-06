#if os(macOS)
import AppKit
#else
import UIKit
#endif
import Foundation

extension MailState {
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
        return result.sorted { folderSortKey($0.name) < folderSortKey($1.name) }
    }

    nonisolated static func folderSortKey(_ name: String) -> (Int, String) {
        let priority: [String: Int] = [
            "INBOX": 0,
            "DRAFTS": 1,
            "SENT": 2, "SENT MAIL": 2, "SENT ITEMS": 2,
            "ARCHIVE": 3,
            "JUNK": 4, "SPAM": 4,
            "TRASH": 5, "DELETED ITEMS": 5,
        ]
        let rank = priority[name.uppercased()] ?? 99
        return (rank, name.lowercased())
    }

    nonisolated static func convertMessages(_ list: FfiMessageList) -> [MessageInfo] {
        var byKey: [String: MessageInfo] = [:]
        for i in 0..<list.message_count() {
            if let m = list.message_at(i) {
                let emailId = m.email_id.toString()
                let mailboxId = m.mailbox_id.toString()
                let accountId = m.account_id.toString()
                let message = MessageInfo(
                    id: "\(accountId)-\(mailboxId)-\(emailId)",
                    emailId: emailId,
                    subject: m.subject.toString(),
                    from: m.from.toString(),
                    to: m.to.toString(),
                    date: m.date.toString(),
                    isRead: m.is_read,
                    isStarred: m.is_starred,
                    hasAttachments: m.has_attachments,
                    threadDepth: m.thread_depth,
                    timestamp: m.timestamp,
                    mailboxId: mailboxId,
                    accountId: accountId,
                    threadId: m.thread_id?.toString(),
                    messageId: { let s = m.message_id.toString(); return s.isEmpty ? nil : s }(),
                    inReplyTo: m.in_reply_to?.toString()
                )
                let dedupeKey = "\(accountId):\(emailId)"
                if let existing = byKey[dedupeKey] {
                    if message.timestamp >= existing.timestamp {
                        byKey[dedupeKey] = message
                    }
                } else {
                    byKey[dedupeKey] = message
                }
            }
        }
        return byKey.values.sorted { lhs, rhs in
            if lhs.timestamp != rhs.timestamp { return lhs.timestamp > rhs.timestamp }
            return lhs.emailId > rhs.emailId
        }
    }

    nonisolated static func convertBody(_ result: MailStoreBodyPayload) -> MessageBody {
        var attachments: [AttachmentInfo] = []
        for info in result.attachments {
            var image: PlatformImage?
            if info.isImage {
                #if os(macOS)
                image = NSImage(data: info.data)
                #else
                image = UIImage(data: info.data)
                #endif
            }

            attachments.append(AttachmentInfo(
                id: info.id,
                filename: info.filename,
                mimeType: info.mimeType,
                dataSize: info.dataSize,
                isImage: info.isImage,
                image: image,
                data: info.data
            ))
        }

        return MessageBody(
            markdown: result.markdown,
            plain: result.plain,
            attachments: attachments
        )
    }
}
