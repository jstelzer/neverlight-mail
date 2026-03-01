import SwiftUI

struct SidebarView: View {
    @Bindable var state: MailState

    var body: some View {
        List(selection: $state.selectedFolder) {
            if let account = state.accounts.first {
                Section(account.label) {
                    ForEach(state.folders) { folder in
                        Label(folder.name, systemImage: iconForFolder(folder.name))
                            .badge(folder.unreadCount > 0 ? Int(folder.unreadCount) : 0)
                            .tag(folder)
                            .dropDestination(for: MessageInfo.self) { messages, _ in
                                guard let message = messages.first else { return false }
                                guard message.mailboxHash != folder.mailboxHash else { return false }
                                Task { await state.moveMessage(message, to: folder) }
                                return true
                            }
                    }
                }
            }
        }
        .safeAreaInset(edge: .bottom) {
            HStack {
                Circle()
                    .fill(statusColor)
                    .frame(width: 8, height: 8)
                Text(state.status)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(.bar)
        }
        .onChange(of: state.selectedFolder) { _, newFolder in
            if let folder = newFolder {
                Task { await state.selectFolder(folder) }
            }
        }
    }

    private var statusColor: Color {
        if state.status.hasPrefix("Error") { return .red }
        if state.status.hasPrefix("Connected") { return .green }
        return .orange
    }

    private func iconForFolder(_ name: String) -> String {
        switch name.uppercased() {
        case "INBOX": return "tray.fill"
        case "SENT", "SENT MAIL", "SENT ITEMS": return "paperplane"
        case "DRAFTS": return "doc.text"
        case "TRASH", "DELETED ITEMS": return "trash"
        case "JUNK", "SPAM": return "xmark.bin"
        case "ARCHIVE": return "archivebox"
        default: return "folder"
        }
    }
}
