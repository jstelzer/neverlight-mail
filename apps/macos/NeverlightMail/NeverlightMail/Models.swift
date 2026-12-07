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
    /// The default From address: the configured one, else the server
    /// identity the session resolved after connecting.
    let email: String
    /// From addresses to offer in compose, filled after connecting.
    var senderAddresses: [String] = []
}

/// How an account signs in: a stored token, or OAuth in the browser.
enum AccountAuthKind: Hashable, Sendable {
    case token
    case oauth
}

/// Background sync of older mail. `maxPerMailbox` nil means no limit.
enum HistorySyncSetting: Hashable, Sendable {
    case off
    case on(maxPerMailbox: UInt32?)
}

/// An account as its config file has it, edited in Settings.
struct AccountSettings: Identifiable, Hashable, Sendable {
    let id: String
    var label: String
    var jmapUrl: String
    var username: String
    /// Comma-separated; the first is the default From address.
    var emailAddresses: String
    let auth: AccountAuthKind
    var historySync: HistorySyncSetting
}

/// The settings screen's last save or removal.
enum SettingsStatus: Equatable, Sendable {
    case idle
    case working
    case saved(accountId: String)
    case failed(String)
}

/// What to do once the iOS settings sheet has closed.
enum SettingsFollowUp: Sendable {
    case none
    case addAccount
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

/// A list row or a conversation email.
///
/// As a mailbox list row it stands for a thread: the email fields are the
/// thread's newest email in the mailbox, `id` is keyed by thread, and the
/// flags and counts are the thread's in that mailbox (`isRead` means nothing
/// unread). Actions on a row apply to the thread's emails in the mailbox. As
/// a search hit or conversation email it is that one email
/// (`messageCount` 1).
struct MessageInfo: Identifiable, Hashable, Codable, Transferable, Sendable {
    let id: String
    let emailId: String
    let subject: String
    let from: String
    let to: String
    let date: String
    var isRead: Bool
    var isStarred: Bool
    let hasAttachments: Bool
    /// Emails in the whole conversation (all mailboxes).
    let messageCount: UInt32
    /// Unread emails of the thread in the mailbox.
    var unreadCount: UInt32
    /// Distinct senders, newest first, ", "-joined.
    let participants: String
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

extension MessageInfo {
    /// The key thread actions and conversations use: the thread ID, or the
    /// email ID for an email without one (as the engine keys such rows).
    var threadKey: String { threadId ?? emailId }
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
