#if os(macOS)
import AppKit
typealias PlatformImage = NSImage
#else
import UIKit
typealias PlatformImage = UIImage
#endif
import CoreTransferable
import Foundation
import UniformTypeIdentifiers

extension UTType {
    static let neverlightMessage = UTType(exportedAs: "com.neverlight.mail.message")
}

struct AccountInfo: Identifiable, Hashable, Sendable {
    let id: String
    let label: String
    let jmapUrl: String
    let username: String
    let email: String
}

struct FolderInfo: Identifiable, Hashable, Sendable {
    var id: String { "\(accountId)-\(mailboxId)" }
    let name: String
    let path: String
    var unreadCount: UInt32
    let totalCount: UInt32
    let mailboxId: String
    let accountId: String
    let role: String?
    let sortOrder: UInt32

    static func == (lhs: FolderInfo, rhs: FolderInfo) -> Bool {
        lhs.accountId == rhs.accountId && lhs.mailboxId == rhs.mailboxId
    }

    func hash(into hasher: inout Hasher) {
        hasher.combine(accountId)
        hasher.combine(mailboxId)
    }
}

struct MessageBody {
    let markdown: String
    let plain: String
    let attachments: [AttachmentInfo]
}

struct AttachmentInfo: Identifiable {
    let id: Int
    let filename: String
    let mimeType: String
    let dataSize: UInt64
    let isImage: Bool
    let image: PlatformImage?
    let data: Data
}

extension AttachmentInfo {
    var humanSize: String {
        let formatter = ByteCountFormatter()
        formatter.countStyle = .file
        return formatter.string(fromByteCount: Int64(dataSize))
    }
}

struct ComposeAttachment: Identifiable, Sendable {
    let id: String
    let filename: String
    let mimeType: String
    let data: Data
}

struct MessageInfo: Identifiable, Hashable, Codable, Transferable, Sendable {
    let id: String
    let emailId: String
    let subject: String
    let from: String
    let to: String
    let date: String
    let isRead: Bool
    let isStarred: Bool
    let hasAttachments: Bool
    let threadDepth: UInt32
    let timestamp: Int64
    let mailboxId: String
    let accountId: String
    let threadId: String?
    let messageId: String?
    let inReplyTo: String?

    static var transferRepresentation: some TransferRepresentation {
        CodableRepresentation(contentType: .neverlightMessage)
    }
}

struct ConversationEntry: Identifiable, Sendable {
    let id: String  // email_id
    let message: MessageInfo
    var body: MessageBody?
    var isSent: Bool
    var loaded: Bool
}

enum MailboxPhase: String, Sendable {
    case idle
    case loading
    case refreshing
    case searching
    case error
}

struct MailboxSnapshot: Sendable {
    let accounts: [AccountInfo]
    let foldersByAccount: [String: [FolderInfo]]
    let messages: [MessageInfo]
    let selectedFolder: FolderInfo?
    let selectedMessage: MessageInfo?
    let phase: MailboxPhase
    let status: String
}
