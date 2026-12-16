import SwiftUI

struct MessageListView: View {
    @Bindable var state: MailState

    var body: some View {
        Group {
            if let accountId = state.outboxAccount, !state.isSearching {
                OutboxListView(state: state, accountId: accountId)
            } else if state.selectedFolder == nil && !state.isSearching {
                ContentUnavailableView(
                    "Select a folder", systemImage: "tray", description: Text("Choose a folder from the sidebar"))
            } else if state.messages.isEmpty {
                if state.isSearching {
                    SearchEmptyView(state: state)
                } else {
                    ContentUnavailableView(
                        "No conversations", systemImage: "envelope", description: Text("This folder is empty"))
                }
            } else {
                List(selection: $state.selectedMessage) {
                    ForEach(state.messages) { message in
                        MessageRow(message: message, snippet: state.searchSnippets[message.id])
                            .tag(message)
                            .draggable(message)
                            .contextMenu {
                                MessageContextMenu(message: message, state: state)
                            }
                            #if os(iOS)
                        .swipeActions(edge: .leading) {
                            Button {
                                state.reply(to: message)
                            } label: {
                                Label("Reply", systemImage: "arrowshape.turn.up.left")
                            }
                            .tint(.blue)
                        }
                        .swipeActions(edge: .trailing) {
                            Button(role: .destructive) {
                                state.requestDeleteMessage(message)
                            } label: {
                                Label("Delete", systemImage: "trash")
                            }

                            Button {
                                state.requestToggleRead(message)
                            } label: {
                                Label(
                                    message.isRead ? "Unread" : "Read",
                                    systemImage: message.isRead ? "envelope.badge" : "envelope.open"
                                )
                            }
                            .tint(.gray)
                        }
                            #endif
                    }
                    if state.hasMoreThreads {
                        LoadMoreRow(isLoading: state.isLoadingMoreThreads) {
                            state.requestLoadMoreThreads()
                        }
                    } else if state.isSearching && state.searchHasMore {
                        LoadMoreRow(isLoading: state.isLoadingMoreThreads) {
                            state.requestLoadMoreSearch()
                        }
                    }
                }
                .onChange(of: state.selectedMessage) { _, newMessage in
                    if let message = newMessage {
                        state.requestMessageSelection(message)
                    }
                }
                #if os(macOS)
                // Delete with the list focused (#12); the menu's is ⌘⌫.
                .onDeleteCommand {
                    guard let message = state.selectedMessage, state.canTriage else { return }
                    state.requestDeleteMessage(message)
                }
                #endif
                .refreshable {
                    await state.requestRefreshAndWait(force: true)
                }
            }
        }
        // Above the rows while only this device has answered (#233).
        .safeAreaInset(edge: .top) {
            if state.isSearching, let coverage = state.searchCoverage {
                Text(coverage)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal)
                    .padding(.vertical, 4)
                    .background(.bar)
            }
        }
        // Typing searches the cache; Return asks the servers (#222).
        .searchable(text: $state.searchQuery, prompt: "Search: words, from:, in:all…")
        .searchScopes($state.searchOrder) {
            ForEach(SearchOrder.allCases) { order in
                Text(order.label).tag(order)
            }
        }
        .searchSuggestions {
            if let suggestion = state.searchSuggestion {
                Label("Did you mean “\(suggestion)”?", systemImage: "text.magnifyingglass")
                    .searchCompletion(suggestion)
            }
        }
        .onSubmit(of: .search) {
            state.requestSearch(state.searchQuery, servers: .ask)
        }
        .onChange(of: state.searchQuery) { _, newValue in
            if !newValue.isEmpty {
                state.requestSearch(newValue, servers: .skip)
            } else if state.isSearching {
                state.requestSearch("", servers: .skip)
            }
        }
        .onChange(of: state.searchOrder) {
            state.requestSearchOrder()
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
                    state.requestRefresh()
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
        if state.isViewingDrafts {
            Button {
                state.requestEditDraft(message)
            } label: {
                Label("Edit Draft", systemImage: "square.and.pencil")
            }
        }

        Button(role: .destructive) {
            state.requestDeleteMessage(message)
        } label: {
            Label("Delete", systemImage: "trash")
        }

        Divider()

        Button {
            state.requestToggleRead(message)
        } label: {
            Label(
                message.isRead ? "Mark as Unread" : "Mark as Read",
                systemImage: message.isRead ? "envelope.badge" : "envelope.open"
            )
        }

        Button {
            state.requestToggleStar(message)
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
            state.reply(to: message, scope: .all)
        } label: {
            Label("Reply All", systemImage: "arrowshape.turn.up.left.2")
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
                    state.requestMoveMessage(message, to: folder)
                }
                .disabled(folder.mailboxId == message.mailboxId)
            }
        }
    }
}

/// The list's last row while more threads follow: loads the next page when
/// it scrolls into view (or is clicked).
struct LoadMoreRow: View {
    let isLoading: Bool
    let load: () -> Void

    var body: some View {
        HStack {
            Spacer()
            if isLoading {
                ProgressView()
            } else {
                Button("Load more", action: load)
                    .buttonStyle(.borderless)
            }
            Spacer()
        }
        .onAppear(perform: load)
    }
}

/// A search that found nothing: "did you mean", or what Return does.
struct SearchEmptyView: View {
    let state: MailState

    var body: some View {
        if let suggestion = state.searchSuggestion {
            ContentUnavailableView {
                Label("No results for “\(state.searchQuery)”", systemImage: "magnifyingglass")
            } description: {
                Text("Did you mean “\(suggestion)”?")
            } actions: {
                Button("Search for “\(suggestion)”") {
                    state.searchQuery = suggestion
                }
            }
        } else if state.mailboxPhase == .searching {
            ProgressView()
        } else {
            ContentUnavailableView.search(text: state.searchQuery)
        }
    }
}

/// A thread row: its newest email's subject, the participants, and how many
/// emails the conversation has.
struct MessageRow: View {
    let message: MessageInfo
    /// What a search row matched (#222); nil in a folder.
    var snippet: SearchSnippet?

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
                subject
                    .fontWeight(message.isRead ? .regular : .semibold)
                    .lineLimit(1)
            }

            if let preview = snippet?.preview {
                Text(preview)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
            }

            HStack {
                if let account = snippet?.account {
                    Text(account)
                        .foregroundStyle(.tint)
                }
                Text(message.participants)
                if message.messageCount > 1 {
                    Text("(\(message.messageCount))")
                }
                Text("—")
                Text(message.listDate())
            }
            .font(.caption)
            .foregroundStyle(.secondary)
            .lineLimit(1)
        }
    }

    private var subject: Text {
        if let matched = snippet?.subject {
            return Text(matched)
        }
        return Text(message.subject.isEmpty ? "(No Subject)" : message.subject)
    }
}
