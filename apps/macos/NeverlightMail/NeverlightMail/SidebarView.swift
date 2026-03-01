import SwiftUI

struct SidebarView: View {
    @Bindable var state: MailState

    var body: some View {
        List(selection: $state.selectedFolder) {
            ForEach(state.accounts) { account in
                Section {
                    ForEach(state.foldersByAccount[account.id] ?? []) { folder in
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
                } header: {
                    Text(account.label)
                        .font(.headline)
                        .foregroundStyle(.primary)
                }
            }
        }
        .safeAreaInset(edge: .bottom) {
            StatusBar(state: state)
        }
        .onChange(of: state.selectedFolder) { _, newFolder in
            if let folder = newFolder {
                Task { await state.selectFolder(folder) }
            }
        }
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

struct StatusBar: View {
    let state: MailState

    var body: some View {
        HStack(spacing: 6) {
            Circle()
                .fill(statusColor)
                .frame(width: 8, height: 8)

            Text(state.status)
                .font(.caption)
                .foregroundStyle(.secondary)
                .lineLimit(1)

            Spacer()

            if state.isConnecting {
                ProgressView()
                    .controlSize(.mini)
            } else if isError {
                Button {
                    Task { await state.reconnect() }
                } label: {
                    Image(systemName: "arrow.clockwise")
                        .font(.caption)
                }
                .buttonStyle(.plain)
                .help("Reconnect")
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.bar)
        .contentShape(Rectangle())
        .onTapGesture {
            if !state.isConnecting {
                Task { await state.refresh() }
            }
        }
    }

    private var isError: Bool {
        state.status.hasPrefix("Error") || state.status.hasPrefix("Offline") || state.status.hasPrefix("Failed")
    }

    private var statusColor: Color {
        if isError { return .red }
        if state.isConnecting { return .orange }
        if state.status.hasPrefix("Connected") { return .green }
        if state.status.hasPrefix("Cached") { return .yellow }
        return .orange
    }
}
