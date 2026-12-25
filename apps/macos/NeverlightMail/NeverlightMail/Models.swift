import CoreTransferable
import Foundation
import UniformTypeIdentifiers

#if os(macOS)
import AppKit
typealias PlatformImage = NSImage
#else
import UIKit
typealias PlatformImage = UIImage
#endif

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

/// Whether a settings save keeps the account's credential (#366).
enum CredentialChange: Equatable, Sendable {
    case kept
    case replaced
}

/// The settings screen's last save or removal.
enum SettingsStatus: Equatable, Sendable {
    case idle
    case working
    case saved(accountId: String)
    case failed(String)
}

/// What to do once the iOS settings sheet has closed.
enum SettingsFollowUp {
    case none
    case addAccount
    case askMailbox(MailboxQuestion)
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
    /// The parent folder's mailbox ID; nil for a top-level folder.
    var parentId: String? = nil
    /// What the user may do here (`myRights`, #103), as core's bits: pass
    /// them to the store's refusal checks, don't read them.
    var rights: UInt16 = ffi_all_rights()

    /// JMAP role wins, including when the display name is localized.
    /// Older cached folder lists may have no roles.
    static func inbox(in folders: [FolderInfo]) -> FolderInfo? {
        folders.first { $0.role == "inbox" }
            ?? folders.first { $0.role == nil && $0.name.uppercased() == "INBOX" }
    }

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
struct MessageInfo: Identifiable, Hashable, Codable, Sendable {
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
    /// Address lists, ", "-joined; for reply all (#39).
    var cc: String = ""
    var replyTo: String?
}

/// What a drag from the list carries (#333): the row, or the selection it's in.
struct MessageDrag: Codable, Transferable, Sendable {
    let messages: [MessageInfo]

    static var transferRepresentation: some TransferRepresentation {
        CodableRepresentation(contentType: .neverlightMessage)
    }

    /// The rows dropped, once each: the list may hand over every selected
    /// row's own drag, and each carries the whole selection.
    static func rows(_ drags: [MessageDrag]) -> [MessageInfo] {
        var seen: Set<MessageInfo.ID> = []
        return drags.flatMap(\.messages).filter { seen.insert($0.id).inserted }
    }
}

/// Reply to the author, or to everyone the original went to.
enum ReplyScope: Sendable {
    case sender
    case all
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

// MARK: - Display dates

extension MessageInfo {
    /// `receivedAt` as a Date; nil when it didn't parse (timestamp 0).
    var receivedDate: Date? {
        timestamp == 0 ? nil : Date(timeIntervalSince1970: TimeInterval(timestamp))
    }

    /// Short form for a list row, in the user's locale: the time today, the
    /// weekday within the last week, month and day this year, else the date.
    func listDate(now: Date = .now, calendar: Calendar = .current) -> String {
        guard let received = receivedDate else { return date }
        let days =
            calendar.dateComponents(
                [.day],
                from: calendar.startOfDay(for: received),
                to: calendar.startOfDay(for: now)
            ).day ?? .max
        switch days {
        case 0:
            return received.formatted(date: .omitted, time: .shortened)
        case 1...6:
            return received.formatted(.dateTime.weekday(.abbreviated))
        case _ where calendar.isDate(received, equalTo: now, toGranularity: .year):
            return received.formatted(.dateTime.month(.abbreviated).day())
        default:
            return received.formatted(date: .numeric, time: .omitted)
        }
    }

    /// Full form for a header or a reply quote, in the user's locale.
    var fullDate: String {
        guard let received = receivedDate else { return date }
        return received.formatted(
            .dateTime.weekday(.abbreviated).month(.abbreviated).day().year().hour().minute()
        )
    }
}

// MARK: - Folder tree

/// A folder and the folders nested under it, for the sidebar outline.
struct FolderNode: Identifiable {
    let folder: FolderInfo
    /// nil for a folder with no children (no disclosure triangle).
    let children: [FolderNode]?
    var id: String { folder.id }

    /// Unread mail in this folder and every folder under it: what a
    /// collapsed parent shows.
    var subtreeUnread: UInt32 {
        (children ?? []).reduce(folder.unreadCount) { $0 + $1.subtreeUnread }
    }

    /// Nest folders under their parents, keeping list order (core sends tree
    /// order). A folder whose parent isn't listed, or that sits in a parent
    /// cycle, is top-level, so every folder appears once.
    static func tree(_ folders: [FolderInfo]) -> [FolderNode] {
        let ids = Set(folders.map(\.mailboxId))
        var childrenOf: [String: [FolderInfo]] = [:]
        for folder in folders {
            guard let parent = folder.parentId, ids.contains(parent) else { continue }
            childrenOf[parent, default: []].append(folder)
        }

        var placed = Set<String>()
        func node(_ folder: FolderInfo) -> FolderNode {
            placed.insert(folder.mailboxId)
            let kids = (childrenOf[folder.mailboxId] ?? [])
                .filter { !placed.contains($0.mailboxId) }
                .map(node)
            return FolderNode(folder: folder, children: kids.isEmpty ? nil : kids)
        }

        var roots =
            folders
            .filter { folder in folder.parentId.map { !ids.contains($0) } ?? true }
            .map(node)
        roots +=
            folders
            .filter { !placed.contains($0.mailboxId) }
            .map { FolderNode(folder: $0, children: nil) }
        return roots
    }
}
