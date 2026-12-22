import SwiftUI

struct SidebarView: View {
    @Bindable var state: MailState

    var body: some View {
        List(selection: $state.selectedFolder) {
            ForEach(state.accounts) { account in
                Section {
                    // Nested folders sit under their parent, collapsed.
                    ForEach(FolderNode.tree(state.foldersByAccount[account.id] ?? [])) { node in
                        FolderTreeRow(node: node, state: state)
                    }
                    let waiting = state.outbox(for: account.id)
                    if !waiting.isEmpty {
                        OutboxSidebarRow(items: waiting, isOpen: state.outboxAccount == account.id) {
                            state.openOutbox(account.id)
                        }
                    }
                    // While its auto-reply is on, say so; it opens the sheet (#178).
                    if let summary = state.autoReplyByAccount[account.id]?.summary {
                        Button {
                            state.requestOpenAutoReply(account.id)
                        } label: {
                            Label("Auto-reply \(summary)", systemImage: "arrowshape.turn.up.left")
                                .foregroundStyle(.secondary)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .help("Change the auto-reply")
                    }
                } header: {
                    HStack {
                        Text(account.label)
                            .font(.headline)
                            .foregroundStyle(.primary)
                        Spacer()
                        Button {
                            state.requestNewFolder(account.id)
                        } label: {
                            Image(systemName: "folder.badge.plus")
                        }
                        .buttonStyle(.borderless)
                        .help("New folder")
                        .accessibilityLabel("New folder")
                        // Only where the server offers one.
                        if case .known = state.autoReplyByAccount[account.id] {
                            Button {
                                state.requestOpenAutoReply(account.id)
                            } label: {
                                Image(systemName: "arrowshape.turn.up.left")
                            }
                            .buttonStyle(.borderless)
                            .help("Auto-reply")
                            .accessibilityLabel("Auto-reply")
                        }
                        // Its masked addresses, or the sign-in that may get them (#177).
                        if state.maskedByAccount[account.id]?.shown == true {
                            Button {
                                state.openMaskedEmails(account.id)
                            } label: {
                                Image(systemName: "theatermasks")
                            }
                            .buttonStyle(.borderless)
                            .help("Masked Email")
                            .accessibilityLabel("Masked Email")
                        }
                        // Its address book, where the server offers contacts (#179).
                        if state.contactsOffered.contains(account.id) {
                            Button {
                                state.openContacts(account.id)
                            } label: {
                                Image(systemName: "person.crop.circle")
                            }
                            .buttonStyle(.borderless)
                            .help("Contacts")
                            .accessibilityLabel("Contacts")
                        }
                    }
                }
            }
        }
        .safeAreaInset(edge: .bottom) {
            StatusBar(state: state)
        }
        #if os(iOS)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button {
                    state.showSettings = true
                } label: {
                    Label("Settings", systemImage: "gearshape")
                }
            }
        }
        #endif
        .onChange(of: state.selectedFolder) { _, newFolder in
            if let folder = newFolder {
                state.outboxAccount = nil
                state.requestFolderSelection(folder)
            }
        }
    }
}

struct StatusBar: View {
    @Bindable var state: MailState

    var body: some View {
        VStack(spacing: 0) {
            mainStatusRow
        }
        .background(.bar)
        .contentShape(Rectangle())
        .onTapGesture {
            if !state.isConnecting {
                state.requestRefresh()
            }
        }
        .popover(isPresented: $state.showDiagnosticsPanel, arrowEdge: .top) {
            DiagnosticsPanel(state: state)
        }
    }

    private var mainStatusRow: some View {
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
                    state.requestReconnect()
                } label: {
                    Image(systemName: "arrow.clockwise")
                        .font(.caption)
                }
                .buttonStyle(.plain)
                .help("Reconnect")
            }

            Text(health.rawValue)
                .font(.caption2.weight(.semibold))
                .padding(.horizontal, 6)
                .padding(.vertical, 2)
                .background(healthColor.opacity(0.18))
                .foregroundStyle(healthColor)
                .clipShape(Capsule())
                .help("Runtime health")

            Button {
                state.showDiagnosticsPanel = true
            } label: {
                Image(systemName: "info.circle")
                    .font(.caption)
            }
            .buttonStyle(.plain)
            .help("Diagnostics")
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .frame(maxWidth: .infinity, alignment: .leading)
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

    private var health: DiagnosticsHealth {
        DiagnosticsHealth(
            .init(
                failed: isError,
                refreshStuck: state.diagnosticsRefreshStuck,
                refreshPending: state.diagnosticsRefreshPending,
                pushAvailable: state.diagnosticsIdleAvailable,
                notificationsDenied: state.diagnosticsNotificationStatus == "denied",
                reconnecting: state.reconnectTasks.count
            ))
    }

    private var healthColor: Color {
        switch health {
        case .bad: .red
        case .warn: .orange
        case .good: .green
        }
    }
}

struct DiagnosticsPanel: View {
    @Bindable var state: MailState

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Diagnostics")
                .font(.headline)

            Grid(alignment: .leading, horizontalSpacing: 12, verticalSpacing: 6) {
                row("Scene", state.diagnosticsScenePhase)
                row("Last Op", state.diagnosticsLastOperationId)
                row("Accounts", "\(state.accounts.count)")
                row("Sessions", "\(state.diagnosticsSessionCount)")
                row("Folders", "\(state.allFolders.count)")
                row("Selected", state.selectedFolder?.name ?? "none")
                row("Messages", "\(state.messages.count)")
                row("Phase", state.mailboxPhase.rawValue)
                row("Connecting", state.isConnecting ? "true" : "false")
                row("Refreshing", state.diagnosticsIsRefreshing ? "true" : "false")
                row("Refresh Pending", state.diagnosticsRefreshPending ? "true" : "false")
                row("Refresh Stuck", state.diagnosticsRefreshStuck ? "true" : "false")
                row("Refresh Stuck Count", "\(state.diagnosticsRefreshStuckCount)")
                row("Last Refresh (ms)", "\(state.diagnosticsLastRefreshDurationMs)")
                row("Reconnecting", "\(state.reconnectTasks.count)")
                row("Auto-Reconnects", "\(state.diagnosticsReconnectCount)")
                if let lastRefresh = state.diagnosticsLastRefreshAt {
                    row("Last Refresh At", Self.shortTimestamp(lastRefresh))
                }
                if let lastSync = state.diagnosticsLastSyncAt {
                    row("Last Sync At", Self.shortTimestamp(lastSync))
                }
                row("Backfill Active", "\(state.diagnosticsBackfillActive)")
                row("Backfill Paused", state.diagnosticsBackfillPaused ? "true" : "false")
                row("Idle Available", state.diagnosticsIdleAvailable ? "true" : "false")
                row("Idle Running", state.diagnosticsIdleWatcherRunning ? "true" : "false")
                row("TOC Drift", "\(state.diagnosticsTocDriftCount)")
                row("Postcondition Fail", "\(state.diagnosticsPostconditionFailureCount)")
                row("Action Retries", "\(state.diagnosticsActionRetryCount)")
                row("Send Attempts", "\(state.diagnosticsSendAttempts)")
                row("Send Success", "\(state.diagnosticsSendSuccessCount)")
                row("Send Failures", "\(state.diagnosticsSendFailureCount)")
                row("Last Send (ms)", "\(state.diagnosticsLastSendDurationMs)")
                if let lastSendSuccess = state.diagnosticsLastSendSuccessAt {
                    row("Last Send OK", Self.shortTimestamp(lastSendSuccess))
                }
                if let lastSendFailure = state.diagnosticsLastSendFailureAt {
                    row("Last Send Fail", Self.shortTimestamp(lastSendFailure))
                }
                if state.diagnosticsLastSendError != "-" {
                    row("Last Send Error", state.diagnosticsLastSendError)
                }
                row("Notification Auth", state.diagnosticsNotificationStatus)
                #if os(iOS)
                row("Share Ready", state.diagnosticsAttachmentShareReady)
                row("Share Error", state.diagnosticsAttachmentShareError)
                #endif
                row("Bundle ID", state.diagnosticsBundleId)
                row("Version", state.diagnosticsAppVersion)
                row("Build", state.diagnosticsBuildNumber)
                row("Sandboxed", state.diagnosticsSandboxed)
            }

            Text("Recent Events")
                .font(.subheadline)
                .fontWeight(.semibold)
                .padding(.top, 4)

            ScrollView {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(Array(state.diagnosticsRecentEvents.suffix(20).enumerated()), id: \.offset) { _, line in
                        Text(line)
                            .font(.caption.monospaced())
                            .foregroundStyle(.secondary)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .textSelection(.enabled)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(height: 140)
            .overlay {
                RoundedRectangle(cornerRadius: 6)
                    .stroke(.quaternary)
            }

            HStack {
                Button("Refresh Snapshot") {
                    state.requestRefreshDiagnosticsSnapshot()
                }
                Button("Copy Report") {
                    let report = state.diagnosticsReport()
                    #if os(macOS)
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(report, forType: .string)
                    #else
                    UIPasteboard.general.string = report
                    #endif
                }
                Spacer()
                Button("Close") {
                    state.showDiagnosticsPanel = false
                }
            }
            .padding(.top, 6)
        }
        .padding(12)
        .frame(width: 360)
    }

    @ViewBuilder
    private func row(_ name: String, _ value: String) -> some View {
        GridRow {
            Text(name)
                .foregroundStyle(.secondary)
            Text(value)
                .textSelection(.enabled)
                .lineLimit(1)
        }
    }

    private static func shortTimestamp(_ date: Date) -> String {
        let formatter = DateFormatter()
        formatter.dateFormat = "HH:mm:ss"
        return formatter.string(from: date)
    }
}
