import SwiftUI

/// What each account's server holds (#366): every push subscription this
/// sign-in has, this device's and any other install's, with a way to remove
/// another's. Read when the pane opens and on Check Again.
struct ServerSubscriptionsSection: View {
    @Bindable var state: MailState
    @State private var removing: Removal?

    private struct Removal: Identifiable {
        let accountId: String
        let subscription: ServerSubscription
        var id: String { subscription.id }
    }

    var body: some View {
        Section {
            ForEach(state.accounts, id: \.id) { account in
                if let listed = state.serverSubscriptions[account.id] {
                    accountRows(account, listed)
                }
            }
            Button("Check Again") { state.requestServerSubscriptions() }
        } header: {
            Text("On your mail servers")
        } footer: {
            Text(
                "Every subscription this sign-in has, from any install. One made by an earlier sign-in isn't listed here, and keeps pushing until you revoke that sign-in at your mail provider."
            )
        }
        .task { await state.loadServerSubscriptions() }
        .confirmationDialog(
            "Remove this subscription?", isPresented: removingBinding, titleVisibility: .visible,
            presenting: removing
        ) { removal in
            Button("Remove", role: .destructive) {
                state.requestRemoveServerSubscription(accountId: removal.accountId, id: removal.subscription.id)
            }
        } message: { _ in
            Text(
                "Its server stops pushing to that install. If that install is still running with notifications on, "
                    + "it subscribes again."
            )
        }
    }

    private var removingBinding: Binding<Bool> {
        Binding(get: { removing != nil }, set: { if !$0 { removing = nil } })
    }

    @ViewBuilder
    private func accountRows(_ account: AccountInfo, _ listed: ServerSubscriptions) -> some View {
        switch listed {
        case .loading:
            LabeledContent(account.label) { ProgressView().controlSize(.small) }
        case .failed(let message):
            LabeledContent(account.label) { Text(message).foregroundStyle(.red) }
        case .listed(let subscriptions) where subscriptions.isEmpty:
            LabeledContent(account.label) { Text("None").foregroundStyle(.secondary) }
        case .listed(let subscriptions):
            ForEach(subscriptions) { subscription in
                LabeledContent {
                    if case .anotherInstall = subscription.whose {
                        Button("Remove…", role: .destructive) {
                            removing = Removal(accountId: account.id, subscription: subscription)
                        }
                    }
                } label: {
                    Text(account.label)
                    Text(Self.describe(subscription))
                }
            }
        }
    }

    static func describe(_ subscription: ServerSubscription) -> String {
        var parts: [String] = [
            subscription.whose == .thisDevice ? "This device" : "Another install"
        ]
        if !subscription.host.isEmpty { parts.append("via \(subscription.host)") }
        parts.append(subscription.types.map { $0.joined(separator: ", ") } ?? "everything")
        if let expires = subscription.expires {
            parts.append("until \(expires.formatted(date: .abbreviated, time: .omitted))")
        }
        return parts.joined(separator: " · ")
    }
}
