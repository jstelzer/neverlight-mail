import AppKit
import WebKit

/// One client's session: the message shown, how, and with remote content
/// blocked or allowed. Requests run one at a time, in order.
@MainActor
final class HelperSession: NSObject, NSWindowDelegate {
    private var shown: Show?
    private var remote: RemoteContent = .blocked
    private var mode: Mode?
    private var rules: WKContentRuleList?
    private var window: NSWindow?
    private var navigation: OriginalNavigation?
    private var pending: Task<Void, Never>?

    /// One line from stdin, or `nil` when it ended.
    func receive(_ line: String?) {
        let previous = pending
        pending = Task {
            await previous?.value
            guard let line else { exit(0) }
            await handle(line)
        }
    }

    private func handle(_ line: String) async {
        guard !line.trimmingCharacters(in: .whitespaces).isEmpty else { return }
        let request: Request
        do {
            request = try JSONDecoder().decode(Request.self, from: Data(line.utf8))
        } catch {
            return Event.error(message: "not a request: \(error)").send()
        }
        switch request {
        case .show(let show):
            shown = show
            remote = show.remote
            mode = show.mode
        case .remote(let remote):
            guard shown != nil else { return Event.error(message: "nothing shown").send() }
            self.remote = remote
        case .resize(let width):
            guard case .snapshot(_, let scale) = mode else {
                return Event.error(message: "resize is for snapshot mode").send()
            }
            mode = .snapshot(width: width, scale: scale)
        case .close:
            exit(0)
        }
        await present()
    }

    private func present() async {
        guard let shown, let mode else { return }
        do {
            let rules = try await blockRules()
            let config = OriginalHTML.configuration(
                remote: remote, html: shown.html, parts: shown.partsByID, rules: rules)
            switch mode {
            case .window(let title):
                showWindow(config, title: title)
            case .snapshot(let width, let scale):
                let rendered = try await Snapshot.render(config, width: width, scale: scale)
                Event.snapshot(png: rendered.png, width: rendered.width, height: rendered.height).send()
            }
        } catch {
            Event.error(message: "\(error)").send()
        }
    }

    /// The message in its own window; a new view each time, in the same
    /// window once there is one.
    private func showWindow(_ config: WKWebViewConfiguration, title: String) {
        let view = WKWebView(frame: CGRect(x: 0, y: 0, width: 900, height: 1000), configuration: config)
        let navigation = OriginalNavigation { Event.link(url: $0.absoluteString).send() }
        view.navigationDelegate = navigation
        self.navigation = navigation
        let window =
            self.window
            ?? {
                let made = NSWindow(
                    contentRect: view.frame, styleMask: [.titled, .closable, .resizable, .miniaturizable],
                    backing: .buffered, defer: false)
                made.isReleasedWhenClosed = false
                made.delegate = self
                made.center()
                self.window = made
                return made
            }()
        window.title = title
        window.contentView = view
        view.load(URLRequest(url: OriginalHTML.messageURL))
        window.makeKeyAndOrderFront(nil)
        NSApp.activate()
    }

    func windowWillClose(_ notification: Notification) {
        Event.closed.send()
        exit(0)
    }

    /// The rules, compiled once into this helper's caches.
    func blockRules() async throws -> WKContentRuleList {
        if let rules { return rules }
        let caches = try FileManager.default.url(
            for: .cachesDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
        let compiled = try await OriginalHTML.compileRules(
            in: caches.appending(path: "com.neverlight.mail.html-view/rules"))
        rules = compiled
        return compiled
    }
}
