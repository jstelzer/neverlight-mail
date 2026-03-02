import SwiftUI

struct MessageListView: View {
    @Bindable var state: MailState

    var body: some View {
        Group {
            if state.selectedFolder == nil && !state.isSearching {
                ContentUnavailableView("Select a folder", systemImage: "tray", description: Text("Choose a folder from the sidebar"))
            } else if state.messages.isEmpty {
                if state.isSearching {
                    ContentUnavailableView.search(text: state.searchQuery)
                } else {
                    ContentUnavailableView("No messages", systemImage: "envelope", description: Text("This folder is empty"))
                }
            } else {
                List(state.messages, selection: $state.selectedMessage) { message in
                    MessageRow(message: message)
                        .tag(message)
                        .draggable(message)
                        .contextMenu {
                            MessageContextMenu(message: message, state: state)
                        }
                }
                .onChange(of: state.selectedMessage) { _, newMessage in
                    if let message = newMessage {
                        Task { await state.selectMessage(message) }
                    }
                }
                .refreshable {
                    await state.refresh()
                }
            }
        }
        .searchable(text: $state.searchQuery, prompt: "Search messages")
        .onSubmit(of: .search) {
            Task { await state.performSearch(state.searchQuery) }
        }
        .onChange(of: state.searchQuery) { _, newValue in
            if newValue.isEmpty && state.isSearching {
                state.clearSearch()
            }
        }
        #if os(iOS)
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Button {
                    state.newCompose()
                } label: {
                    Label("Compose", systemImage: "square.and.pencil")
                }
            }
            ToolbarItem(placement: .primaryAction) {
                Button {
                    Task { await state.refresh() }
                } label: {
                    Label("Refresh", systemImage: "arrow.clockwise")
                }
            }
        }
        #endif
    }
}

struct MessageContextMenu: View {
    let message: MessageInfo
    let state: MailState

    var body: some View {
        Button(role: .destructive) {
            Task { await state.deleteMessage(message) }
        } label: {
            Label("Delete", systemImage: "trash")
        }

        Divider()

        Button {
            Task { await state.toggleRead(message) }
        } label: {
            Label(
                message.isRead ? "Mark as Unread" : "Mark as Read",
                systemImage: message.isRead ? "envelope.badge" : "envelope.open"
            )
        }

        Button {
            Task { await state.toggleStar(message) }
        } label: {
            Label(
                message.isStarred ? "Unstar" : "Star",
                systemImage: message.isStarred ? "star.slash" : "star.fill"
            )
        }

        Button {
            state.reply(to: message)
        } label: {
            Label("Reply", systemImage: "arrowshape.turn.up.left")
        }

        Button {
            state.forward(message)
        } label: {
            Label("Forward", systemImage: "arrowshape.turn.up.right")
        }

        Divider()

        Menu("Move to") {
            ForEach(state.currentAccountFolders) { folder in
                Button(folder.name) {
                    Task { await state.moveMessage(message, to: folder) }
                }
                .disabled(folder.mailboxHash == message.mailboxHash)
            }
        }
    }
}

struct MessageRow: View {
    let message: MessageInfo

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 4) {
                if !message.isRead {
                    Circle()
                        .fill(.blue)
                        .frame(width: 8, height: 8)
                }
                if message.isStarred {
                    Image(systemName: "star.fill")
                        .foregroundStyle(.yellow)
                        .font(.caption)
                }
                Text(message.subject.isEmpty ? "(No Subject)" : message.subject)
                    .fontWeight(message.isRead ? .regular : .semibold)
                    .lineLimit(1)
            }

            HStack {
                Text(message.from)
                Text("—")
                Text(message.date)
            }
            .font(.caption)
            .foregroundStyle(.secondary)
            .lineLimit(1)
        }
        .padding(.leading, CGFloat(min(message.threadDepth, 4)) * 16)
    }
}
