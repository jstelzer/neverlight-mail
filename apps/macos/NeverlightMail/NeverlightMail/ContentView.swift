import SwiftUI

struct ContentView: View {
    @Bindable var state: MailState
    @Environment(\.scenePhase) private var scenePhase

    private var allRead: Bool {
        !state.selectedRows.isEmpty && state.selectedRows.allSatisfy { $0.unreadCount == 0 }
    }
    private var allStarred: Bool {
        !state.selectedRows.isEmpty && state.selectedRows.allSatisfy(\.isStarred)
    }

    var body: some View {
        NavigationSplitView(preferredCompactColumn: $state.compactColumn) {
            SidebarView(state: state)
        } content: {
            MessageListView(state: state)
        } detail: {
            MessagePreview(state: state)
        }
        .sheet(isPresented: $state.isComposing, onDismiss: { state.composeDismissed() }) {
            ComposeView(state: state)
        }
        .sheet(isPresented: $state.needsSetup, onDismiss: state.deliverPendingMailto) {
            SetupView(state: state)
        }
        .sheet(item: $state.folderSheet, onDismiss: state.deliverPendingMailto) { sheet in
            FolderNameView(state: state, sheet: sheet)
        }
        .alert(
            "Delete “\(state.folderToDelete?.name ?? "")”?",
            isPresented: Binding(
                get: { state.folderToDelete != nil },
                set: { shown in if !shown { state.folderToDelete = nil } }),
            presenting: state.folderToDelete
        ) { folder in
            Button("Delete", role: .destructive) {
                state.requestDeleteFolder(folder)
            }
            Button("Cancel", role: .cancel) {}
        } message: { folder in
            Text(folder.deleteWarning)
        }
        .sheet(item: $state.autoReplySheet, onDismiss: state.deliverPendingMailto) { sheet in
            AutoReplyView(state: state, sheet: sheet)
        }
        .sheet(item: $state.maskedEmailSheet, onDismiss: state.deliverPendingMailto) { sheet in
            MaskedEmailView(state: state, sheet: sheet)
        }
        .sheet(item: $state.contactsSheet, onDismiss: state.deliverPendingMailto) { sheet in
            ContactsView(state: state, sheet: sheet)
        }
        .sheet(item: $state.originalSheet, onDismiss: state.deliverPendingMailto) { sheet in
            OriginalMessageView(state: state, sheet: sheet)
        }
        #if os(iOS)
        .sheet(
            isPresented: $state.showSettings,
            onDismiss: {
                state.settingsSheetDismissed()
                state.deliverPendingMailto()
            }
        ) {
            AccountSettingsView(state: state)
        }
        .sheet(
            isPresented: $state.showShareSheet,
            onDismiss: {
                state.clearPendingShareItems()
                state.deliverPendingMailto()
            }
        ) {
            ShareSheet(items: state.pendingShareItems)
        }
        #endif
        .alert("Token Required", isPresented: $state.needsToken) {
            SecureField("Token / App Password", text: $state.tokenInput)
            Button("Connect") {
                state.requestSubmitToken()
            }
            Button("Cancel", role: .cancel) {
                state.needsToken = false
                state.tokenInput = ""
            }
        } message: {
            Text("Enter token for \(state.tokenPromptUsername) at \(state.tokenPromptJmapUrl)")
        }
        .alert(
            "Is This Your Mailbox?",
            isPresented: Binding(
                get: { state.mailboxQuestion != nil },
                set: { shown in if !shown { state.mailboxQuestion = nil } }),
            presenting: state.mailboxQuestion
        ) { question in
            Button("Yes, It's Mine") { state.requestConfirmMailbox(question) }
            Button("Add as a New Account…") { state.declineMailbox(addingInstead: true) }
            Button("Cancel", role: .cancel) { state.declineMailbox(addingInstead: false) }
        } message: { question in
            Text(question.text)
        }
        .alert("Re-Authorization Required", isPresented: $state.needsOAuthReauth) {
            Button("Sign In Again") {
                state.requestOAuthReauth()
            }
            Button("Cancel", role: .cancel) {
                state.needsOAuthReauth = false
            }
        } message: {
            Text("OAuth session expired for \(state.reauthLabel). Sign in again to reconnect.")
        }
        #if os(iOS)
        .alert(state.actionErrorTitle, isPresented: $state.showActionError) {
            if state.hasRetryableActionError {
                Button("Retry") {
                    state.retryLastAction()
                }
            }
            Button("Dismiss", role: .cancel) {
                state.clearActionError()
            }
        } message: {
            Text(state.actionErrorMessage)
        }
        #endif
        .toolbar {
            ToolbarItem(placement: .navigation) {
                Button {
                    state.newCompose()
                } label: {
                    Label("Compose", systemImage: "square.and.pencil")
                }
                .help("New message")
            }

            ToolbarItemGroup(placement: .primaryAction) {
                Button {
                    state.requestRefresh()
                } label: {
                    Label("Refresh", systemImage: "arrow.clockwise")
                }
                .help("Refresh folder")

                Button {
                    state.requestDelete(state.selectedRows)
                } label: {
                    Label("Delete", systemImage: "trash")
                }
                .help("Move to Trash")
                .disabled(state.selectedRows.isEmpty)

                Button {
                    state.requestToggleRead(state.selectedRows)
                } label: {
                    Label(
                        allRead ? "Mark Unread" : "Mark Read",
                        systemImage: allRead ? "envelope.badge" : "envelope.open"
                    )
                }
                .help(allRead ? "Mark as unread" : "Mark as read")
                .disabled(state.selectedRows.isEmpty)

                Button {
                    state.requestToggleStar(state.selectedRows)
                } label: {
                    Label(
                        allStarred ? "Unstar" : "Star",
                        systemImage: allStarred ? "star.slash" : "star.fill"
                    )
                }
                .help(allStarred ? "Remove star" : "Star message")
                .disabled(state.selectedRows.isEmpty)
            }
        }
        .task { await state.connect(opId: "initial-connect") }
        .onChange(of: scenePhase) { _, newPhase in
            state.requestScenePhase(newPhase)
        }
        #if os(macOS)
        .focusedSceneValue(\.mailState, state)
        #endif
    }
}

// MARK: - Keyboard Shortcuts (Menu Bar)

#if os(macOS)
struct MailCommands: Commands {
    @FocusedValue(\.mailState) var state

    var body: some Commands {
        CommandGroup(replacing: .newItem) {
            Button("New Message") {
                guard let state else { return }
                state.newCompose()
            }
            .keyboardShortcut("n", modifiers: .command)

            Button("Reply") {
                guard let state, let message = state.selectedMessage else { return }
                state.reply(to: message)
            }
            .keyboardShortcut("r", modifiers: [.command, .shift])

            Button("Reply All") {
                guard let state, let message = state.selectedMessage else { return }
                state.reply(to: message, scope: .all)
            }
            .keyboardShortcut("r", modifiers: [.command, .option, .shift])

            Button("Forward") {
                guard let state, let message = state.selectedMessage else { return }
                state.forward(message)
            }
            .keyboardShortcut("f", modifiers: [.command, .shift])
        }

        CommandGroup(after: .toolbar) {
            Section {
                Button("Refresh") {
                    guard let state else { return }
                    state.requestRefresh()
                }
                .keyboardShortcut("r", modifiers: .command)
            }
            Section {
                // The selected row's newest email; each card in the
                // conversation has its own button (#35).
                Button("Show Original") {
                    guard let state, let message = state.selectedMessage else { return }
                    state.showOriginal(message)
                }
                .keyboardShortcut("u", modifiers: [.command, .option])
                .disabled(state?.selectedMessage == nil || (state?.isComposing ?? true))
            }
        }

        CommandGroup(after: .pasteboard) {
            Section {
                Button("Next Message") { state?.selectAdjacentMessage(.next) }
                    .keyboardShortcut(.downArrow, modifiers: [.command, .option])
                    .disabled(state?.isComposing ?? true)

                Button("Previous Message") { state?.selectAdjacentMessage(.previous) }
                    .keyboardShortcut(.upArrow, modifiers: [.command, .option])
                    .disabled(state?.isComposing ?? true)
            }
            Section {
                // ⌘⌫ here; a bare Delete only in the list (onDeleteCommand),
                // so it never reaches a text field (#12).
                Button("Delete Message") { triage { $0.requestDelete($1) } }
                    .keyboardShortcut(.delete, modifiers: .command)
                    .disabled(!(state?.canTriage ?? false))

                Button("Archive Message") { triage { $0.requestArchive($1) } }
                    .keyboardShortcut("e", modifiers: .command)
                    .disabled(!(state?.canTriage ?? false))

                Button("Toggle Read") { triage { $0.requestToggleRead($1) } }
                    .keyboardShortcut("u", modifiers: .command)
                    .disabled(!(state?.canTriage ?? false))

                Button("Toggle Star") { triage { $0.requestToggleStar($1) } }
                    .keyboardShortcut("s", modifiers: [.command, .shift])
                    .disabled(!(state?.canTriage ?? false))
            }
        }
    }

    /// Run a triage action on the selected conversations.
    private func triage(_ action: (MailState, [MessageInfo]) -> Void) {
        guard let state, state.canTriage else { return }
        action(state, state.selectedRows)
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
#endif
