import SwiftUI

struct ContentView: View {
    @State private var state = MailState()

    var body: some View {
        NavigationSplitView {
            SidebarView(state: state)
        } content: {
            MessageListView(state: state)
        } detail: {
            MessagePreview(state: state)
        }
        .toolbar {
            ToolbarItemGroup(placement: .primaryAction) {
                Button {
                    Task { await state.refresh() }
                } label: {
                    Label("Refresh", systemImage: "arrow.clockwise")
                }
                .keyboardShortcut("r", modifiers: .command)
                .help("Refresh folder")
            }

            ToolbarItemGroup(placement: .secondaryAction) {
                if let message = state.selectedMessage {
                    Button {
                        Task { await state.deleteMessage(message) }
                    } label: {
                        Label("Delete", systemImage: "trash")
                    }
                    .help("Move to Trash")

                    Button {
                        Task { await state.toggleRead(message) }
                    } label: {
                        Label(
                            message.isRead ? "Mark Unread" : "Mark Read",
                            systemImage: message.isRead ? "envelope.badge" : "envelope.open"
                        )
                    }
                    .help(message.isRead ? "Mark as unread" : "Mark as read")

                    Button {
                        Task { await state.toggleStar(message) }
                    } label: {
                        Label(
                            message.isStarred ? "Unstar" : "Star",
                            systemImage: message.isStarred ? "star.slash" : "star.fill"
                        )
                    }
                    .help(message.isStarred ? "Remove star" : "Star message")
                }
            }
        }
        .task { await state.connect() }
        .focusedSceneValue(\.mailState, state)
    }
}

// MARK: - Keyboard Shortcuts (Menu Bar)

struct MailCommands: Commands {
    @FocusedValue(\.mailState) var state

    var body: some Commands {
        CommandGroup(after: .toolbar) {
            Section {
                Button("Refresh") {
                    guard let state else { return }
                    Task { await state.refresh() }
                }
                .keyboardShortcut("r", modifiers: .command)
            }
        }

        CommandGroup(after: .pasteboard) {
            Section {
                Button("Delete Message") {
                    guard let state, let message = state.selectedMessage else { return }
                    Task { await state.deleteMessage(message) }
                }
                .keyboardShortcut(.delete, modifiers: [])

                Button("Archive Message") {
                    guard let state, let message = state.selectedMessage else { return }
                    if let archive = state.folders.first(where: {
                        $0.name.uppercased() == "ARCHIVE"
                    }) {
                        Task { await state.moveMessage(message, to: archive) }
                    }
                }
                .keyboardShortcut("e", modifiers: .command)

                Button("Toggle Read") {
                    guard let state, let message = state.selectedMessage else { return }
                    Task { await state.toggleRead(message) }
                }
                .keyboardShortcut("u", modifiers: .command)

                Button("Toggle Star") {
                    guard let state, let message = state.selectedMessage else { return }
                    Task { await state.toggleStar(message) }
                }
                .keyboardShortcut("s", modifiers: [.command, .shift])
            }
        }
    }
}

// MARK: - FocusedValues

struct MailStateFocusedKey: FocusedValueKey {
    typealias Value = MailState
}

extension FocusedValues {
    var mailState: MailState? {
        get { self[MailStateFocusedKey.self] }
        set { self[MailStateFocusedKey.self] = newValue }
    }
}
