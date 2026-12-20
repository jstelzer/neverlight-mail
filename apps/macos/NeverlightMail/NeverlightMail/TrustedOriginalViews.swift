import SwiftUI
import WebKit

/// A loaded message's body in its conversation card: the text, or for a
/// trusted sender whose check passed, its original (#215).
struct ConversationCardBody: View {
    let state: MailState
    let message: MessageInfo
    let content: MessageBody
    @Environment(\.openURL) private var openURL

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            switch state.inlineOriginal(for: message) {
            case .loading:
                ProgressView("Loading the original…")
                    .font(.caption)
            case .shown(let html, let parts, let remote, let rules):
                shownBanner(remote)
                InlineOriginalView(html: html, parts: parts, remote: remote, rules: rules, onLink: follow)
                    // A new view when remote content is allowed.
                    .id(remote)
            case .asked(let why):
                Label(why, systemImage: "exclamationmark.shield")
                    .font(.caption)
                    .foregroundStyle(.orange)
                text
            case .failed(let why):
                text
                Text("Couldn't load the original: \(why)")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            case .asText, nil:
                text
            }
            if !content.attachments.isEmpty {
                AttachmentsSection(attachments: content.attachments, state: state)
            }
            HStack(spacing: 16) {
                // The message's own HTML, in a view that blocks remote
                // content until asked (#35).
                Button {
                    state.showOriginal(message)
                } label: {
                    Label("Show Original", systemImage: "doc.richtext")
                }
                TrustMenu(state: state, accountId: message.accountId, from: message.from)
            }
            .buttonStyle(.borderless)
            .font(.caption)
        }
        .onAppear { state.requestInlineOriginal(message) }
    }

    @ViewBuilder
    private var text: some View {
        if !content.markdown.isEmpty {
            MarkdownBody(markdown: content.markdown, onMail: state.openMailto)
                .font(.body)
        } else {
            Text(content.plain)
                .font(.body)
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func shownBanner(_ remote: RemoteContent) -> some View {
        HStack(alignment: .firstTextBaseline) {
            switch remote {
            case .blocked:
                Label(
                    "The original, as you trust this sender. Nothing in it reaches the network.",
                    systemImage: "lock.shield"
                )
                .foregroundStyle(.secondary)
            case .allowed:
                Label(
                    "The original with remote content, as you trust this sender: they can see that you opened it, and from where.",
                    systemImage: "exclamationmark.triangle"
                )
                .foregroundStyle(.orange)
            }
            Spacer()
            if case .blocked = remote {
                Button("Load Remote Content") { state.loadInlineRemoteContent(message) }
            }
            Button("Show as Text") { state.showAsText(message) }
        }
        .buttonStyle(.borderless)
        .font(.caption)
    }

    private func follow(_ url: URL) {
        if MessageLinks.isMail(url) {
            state.openMailto(url)
        } else {
            openURL(url)
        }
    }
}

/// How much this message's sender is trusted (#215), from a menu: only for
/// a From that names one address.
struct TrustMenu: View {
    let state: MailState
    let accountId: String
    let from: String

    var body: some View {
        if let address = ffi_sender_of(from)?.toString() {
            Menu {
                Picker("Messages from \(address)", selection: trust(address)) {
                    ForEach(SenderTrust.allCases, id: \.self) { Text($0.label).tag($0) }
                }
                .pickerStyle(.inline)
            } label: {
                Label("Trust Sender", systemImage: "checkmark.shield")
            }
            .menuStyle(.borderlessButton)
            .fixedSize()
            .help("Show this sender's messages as their original, when your mail server confirms who sent them")
        }
    }

    private func trust(_ address: String) -> Binding<SenderTrust> {
        Binding(
            get: { SenderTrust(ffi_trust_level(state.trustList(accountId), address)) },
            set: { state.setTrust($0, for: address, accountId: accountId) })
    }
}

/// An account's trusted senders in its settings (#215): each one's level,
/// changed or forgotten at once.
struct TrustedSendersSection: View {
    let state: MailState
    let accountId: String

    var body: some View {
        Section {
            let addresses = state.trustedAddresses(accountId)
            if addresses.isEmpty {
                Text("None yet. Trust a sender from a message's Trust Sender menu.")
                    .foregroundStyle(.secondary)
            }
            ForEach(addresses, id: \.self) { address in
                Picker(address, selection: trust(address)) {
                    ForEach(SenderTrust.allCases, id: \.self) { Text($0.label).tag($0) }
                }
            }
        } header: {
            Text("Trusted Senders")
        } footer: {
            Text(
                "Their messages show as the original by themselves, but only when your mail server confirms who sent them (DMARC), and only on a provider Neverlight Mail knows (Fastmail for now). This device's own list; changes apply at once."
            )
        }
    }

    private func trust(_ address: String) -> Binding<SenderTrust> {
        Binding(
            get: { SenderTrust(ffi_trust_level(state.trustList(accountId), address)) },
            set: { state.setTrust($0, for: address, accountId: accountId) })
    }
}
