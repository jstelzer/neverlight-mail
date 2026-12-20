import SwiftUI
import WebKit

/// A message's own HTML (#35), in the locked-down view. A banner says
/// what the reader is looking at: remote content blocked, with the step that
/// allows it, or allowed, with what that tells the sender.
struct OriginalMessageView: View {
    let state: MailState
    let sheet: OriginalSheet
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL

    var body: some View {
        VStack(spacing: 0) {
            header
            Divider()
            content
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        #if os(macOS)
        .frame(minWidth: 720, minHeight: 640)
        #endif
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text(sheet.subject.isEmpty ? "(No Subject)" : sheet.subject)
                    .font(.headline)
                    .lineLimit(1)
                Spacer()
                TrustMenu(state: state, accountId: sheet.accountId, from: sheet.from)
                Button("Done") { dismiss() }
                    .keyboardShortcut(.cancelAction)
            }
            if case .ready(.html, _) = sheet.load {
                banner
            }
        }
        .padding()
    }

    @ViewBuilder
    private var banner: some View {
        switch sheet.remote {
        case .blocked:
            HStack(alignment: .firstTextBaseline) {
                Label(
                    "Original HTML. Remote content is blocked: nothing in this message can reach the network.",
                    systemImage: "lock.shield"
                )
                .font(.callout)
                .foregroundStyle(.secondary)
                Spacer()
                Button("Load Remote Content") { state.loadRemoteContent() }
            }
        case .allowed:
            Label(
                "Remote content loaded. The sender's servers can see that you opened this message, and from where.",
                systemImage: "exclamationmark.triangle"
            )
            .font(.callout)
            .foregroundStyle(.orange)
        }
    }

    @ViewBuilder
    private var content: some View {
        switch sheet.load {
        case .loading:
            ProgressView("Loading the original...")
        case .failed(let message):
            ContentUnavailableView(
                "Couldn't load the original", systemImage: "exclamationmark.triangle", description: Text(message))
        case .ready(.noHTML, _):
            ContentUnavailableView(
                "No HTML version", systemImage: "doc.plaintext",
                description: Text("This message was sent as plain text; the message view shows all of it."))
        case .ready(.unshowable(let why), _):
            ContentUnavailableView(
                "This original can't be shown", systemImage: "exclamationmark.triangle", description: Text(why))
        case .ready(.html(let html, let parts), let rules):
            OriginalWebView(html: html, parts: parts, remote: sheet.remote, rules: rules) { url in
                guard MessageLinks.isMail(url) else {
                    openURL(url)
                    return
                }
                // Compose opens once this sheet is closed (#330).
                state.openMailto(url)
                dismiss()
            }
            // A new configuration when remote content is allowed.
            .id(sheet.remote)
        }
    }
}

/// The WKWebView, made from `OriginalHTML`'s configuration.
private struct OriginalWebView {
    let html: String
    let parts: [String: OriginalPart]
    let remote: RemoteContent
    let rules: WKContentRuleList
    let onLink: (URL) -> Void

    final class Coordinator {
        var navigation: OriginalNavigation?
    }

    func makeCoordinator() -> Coordinator { Coordinator() }

    @MainActor
    private func makeWebView(_ coordinator: Coordinator) -> WKWebView {
        let config = OriginalHTML.configuration(remote: remote, html: html, parts: parts, rules: rules)
        let view = WKWebView(frame: .zero, configuration: config)
        // Held here: WKWebView keeps its delegate weakly.
        let navigation = OriginalNavigation(onLink: onLink)
        coordinator.navigation = navigation
        view.navigationDelegate = navigation
        view.load(URLRequest(url: OriginalHTML.messageURL))
        return view
    }
}

#if os(macOS)
extension OriginalWebView: NSViewRepresentable {
    func makeNSView(context: Context) -> WKWebView { makeWebView(context.coordinator) }
    func updateNSView(_ view: WKWebView, context: Context) {}
}
#else
extension OriginalWebView: UIViewRepresentable {
    func makeUIView(context: Context) -> WKWebView { makeWebView(context.coordinator) }
    func updateUIView(_ view: WKWebView, context: Context) {}
}
#endif
