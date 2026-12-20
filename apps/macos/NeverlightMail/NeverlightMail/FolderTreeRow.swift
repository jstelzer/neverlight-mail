import SwiftUI

/// A folder row and, under a disclosure triangle, its children. Collapsed,
/// it counts the unread mail of the whole subtree so none is hidden.
struct FolderTreeRow: View {
    let node: FolderNode
    let state: MailState

    var body: some View {
        if let children = node.children {
            DisclosureGroup(isExpanded: isExpanded) {
                ForEach(children) { child in
                    FolderTreeRow(node: child, state: state)
                }
            } label: {
                row(unread: state.expandedFolders.contains(node.id) ? node.folder.unreadCount : node.subtreeUnread)
            }
        } else {
            row(unread: node.folder.unreadCount)
        }
    }

    private var isExpanded: Binding<Bool> {
        Binding(
            get: { state.expandedFolders.contains(node.id) },
            set: { open in
                if open { state.expandedFolders.insert(node.id) } else { state.expandedFolders.remove(node.id) }
            }
        )
    }

    private func row(unread: UInt32) -> some View {
        let folder = node.folder
        return Label(folder.name, systemImage: iconForFolder(folder))
            .badge(unread > 0 ? Int(unread) : 0)
            .tag(folder)
            .dropDestination(for: MessageInfo.self) { messages, _ in
                guard let message = messages.first else { return false }
                guard message.mailboxId != folder.mailboxId else { return false }
                state.requestMoveMessage(message, to: folder)
                return true
            }
            .contextMenu {
                FolderContextMenu(node: node, state: state)
            }
    }
}

/// What the folder's rights and role allow (#331); no menu when nothing is.
private struct FolderContextMenu: View {
    let node: FolderNode
    let state: MailState

    var body: some View {
        let folder = node.folder
        if folder.allowsSubfolders {
            Button {
                state.folderSheet = FolderSheet(accountId: folder.accountId, action: .create(parent: folder))
            } label: {
                Label("New Subfolder…", systemImage: "folder.badge.plus")
            }
        }
        if folder.allowsRename {
            Button {
                state.folderSheet = FolderSheet(accountId: folder.accountId, action: .rename(folder))
            } label: {
                Label("Rename…", systemImage: "pencil")
            }
        }
        if folder.allowsDelete {
            Button(role: .destructive) {
                state.folderToDelete = folder
            } label: {
                Label(
                    node.children == nil ? "Delete…" : "Delete (has subfolders)",
                    systemImage: "trash")
            }
            .disabled(node.children != nil)
        }
    }
}

/// By the server's role, so only the real Drafts, Sent, etc. get their
/// icon; a leftover folder that shares a name looks like any folder.
private func iconForFolder(_ folder: FolderInfo) -> String {
    switch folder.role {
    case "inbox": return "tray.fill"
    case "sent": return "paperplane"
    case "drafts": return "doc.text"
    case "trash": return "trash"
    case "junk": return "xmark.bin"
    case "archive": return "archivebox"
    default: return "folder"
    }
}
