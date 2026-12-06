import SwiftUI

struct SidebarView: View {
    @Bindable var state: MailState

    var body: some View {
        List(selection: $state.selectedFolder) {
            ForEach(state.accounts) { account in
                Section {
                    ForEach(state.foldersByAccount[account.id] ?? []) { folder in
                        VStack(alignment: .leading, spacing: 2) {
                            Label(folder.name, systemImage: iconForFolder(folder.name))
                                .badge(folder.unreadCount > 0 ? Int(folder.unreadCount) : 0)
                            if let progress = state.backfillProgress[folder.mailboxId] {
                                Text("syncing \(progress.position)/\(progress.total)")
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)
                            }
                        }
                        .tag(folder)
                        .dropDestination(for: MessageInfo.self) { messages, _ in
                            guard let message = messages.first else { return false }
                            guard message.mailboxId != folder.mailboxId else { return false }
                            state.requestMoveMessage(message, to: folder)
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
                state.requestFolderSelection(folder)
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
    @Bindable var state: MailState

    var body: some View {
        VStack(spacing: 0) {
            if let backfillStatus = state.backfillStatus {
                BackfillProgressBar(status: backfillStatus, progress: state.backfillProgress)
            }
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

            Text(healthLabel)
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

    private var healthLabel: String {
        if isError { return "Bad" }
        if state.diagnosticsRefreshStuck || state.diagnosticsRefreshPending || !state.diagnosticsIdleAvailable || state.diagnosticsNotificationStatus == "denied" || state.diagnosticsReconnectCount > 0 {
            return "Warn"
        }
        return "Good"
    }

    private var healthColor: Color {
        switch healthLabel {
        case "Bad": return .red
        case "Warn": return .orange
        default: return .green
        }
    }
}

struct BackfillProgressBar: View {
    let status: String
    let progress: [String: (position: UInt32, total: UInt32)]

    var body: some View {
        HStack(spacing: 6) {
            ProgressView()
                .controlSize(.mini)
            Text(status)
                .font(.caption2)
                .foregroundStyle(.secondary)
                .lineLimit(1)
            Spacer()
            if !progress.isEmpty {
                Text("\(progress.count) active")
                    .font(.caption2)
                    .foregroundStyle(.tertiary)
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 4)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.bar.opacity(0.5))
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
                if state.diagnosticsReconnectCount > 0 {
                    row("Auto-Reconnects", "\(state.diagnosticsReconnectCount)")
                }
                if let lastRefresh = state.diagnosticsLastRefreshAt {
                    row("Last Refresh At", Self.shortTimestamp(lastRefresh))
                }
                if let lastSync = state.diagnosticsLastSyncAt {
                    row("Last Sync At", Self.shortTimestamp(lastSync))
                }
                row("Backfill Active", "\(state.diagnosticsBackfillActive)")
                row("Backfill Paused", state.diagnosticsBackfillPaused ? "true" : "false")
                row("Backfill Progress", "\(state.backfillProgress.count) entries")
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
