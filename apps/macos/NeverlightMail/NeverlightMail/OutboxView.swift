import SwiftUI

/// The Outbox row under an account's folders, while anything waits or
/// failed (#11).
struct OutboxSidebarRow: View {
    let items: [OutboxItem]
    let isOpen: Bool
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            HStack {
                Label("Outbox", systemImage: failed > 0 ? "exclamationmark.triangle" : "tray.and.arrow.up")
                    .foregroundStyle(failed > 0 ? .red : .primary)
                Spacer()
                Text("\(items.count)")
                    .foregroundStyle(.secondary)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .fontWeight(isOpen ? .semibold : .regular)
        .help(failed > 0 ? "\(failed) not sent" : "Waiting to send")
    }

    private var failed: Int {
        items.filter {
            if case .failed = $0.state { return true }
            return false
        }.count
    }
}

/// An account's outbox, in the list column: each message with where it
/// stands, and Retry, Edit and Discard.
struct OutboxListView: View {
    @Bindable var state: MailState
    let accountId: String

    var body: some View {
        let items = state.outbox(for: accountId)
        List(items) { item in
            VStack(alignment: .leading, spacing: 4) {
                Text(item.subject.isEmpty ? "(no subject)" : item.subject)
                    .font(.headline)
                Text("To \(item.to)")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                Text(Self.status(item.state))
                    .font(.caption)
                    .foregroundStyle(Self.isFailed(item.state) ? .red : .secondary)
                if item.state != .sending {
                    HStack {
                        Button("Retry") { state.requestRetryOutbox(item) }
                        Button("Edit") { state.requestEditOutbox(item) }
                        Button("Discard", role: .destructive) { state.requestDiscardOutbox(item) }
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                }
            }
            .padding(.vertical, 4)
        }
        .navigationTitle("Outbox")
    }

    /// What a message's state says in its row.
    static func status(_ state: OutboxState) -> String {
        switch state {
        case .queued(0, _, _):
            return "Waiting to send"
        case .queued(_, let next, let error):
            let at = next.map { $0.formatted(date: .omitted, time: .shortened) } ?? "soon"
            return "Retrying at \(at): \(error ?? "not sent")"
        case .sending:
            return "Sending…"
        case .failed(_, let error):
            return "Not sent: \(error)"
        }
    }

    private static func isFailed(_ state: OutboxState) -> Bool {
        if case .failed = state { return true }
        return false
    }
}
