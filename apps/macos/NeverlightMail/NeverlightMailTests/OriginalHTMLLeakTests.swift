import WebKit
import XCTest

@testable import NeverlightMail

#if os(macOS)
import AppKit
#else
import UIKit
#endif

/// The original view makes no request with remote content blocked (#35,
/// #119): a hostile message points each way HTML can reach the network at
/// a watcher, by hostname and by loopback address, and nothing reaches it.
///
/// The view runs with the app's own configuration, but its proxy points at
/// the watcher instead of nowhere, so a load by hostname arrives as a
/// `CONNECT` without any DNS (the dead proxy's job is to fail those).
/// Loopback addresses skip any proxy (and ATS): they reach the watcher
/// directly, and only the rule list and the CSP stop them. The control (remote content
/// allowed) shows the watcher sees what gets through.
@MainActor
final class OriginalHTMLLeakTests: XCTestCase {
    private var watcher: LoadWatcher!
    private var port: UInt16 = 0
    private var rulesDirectory: URL!
    private var rules: WKContentRuleList!

    /// A name nothing resolves; only the watcher, as the proxy, sees it.
    /// HTTPS: App Transport Security refuses an app's plain-HTTP loads to a
    /// host before any proxy, which would test ATS rather than the view.
    private let host = "https://leak.nl-test.invalid"
    private var loopback: String { "http://127.0.0.1:\(port)" }

    override func setUp() async throws {
        watcher = try LoadWatcher()
        port = try await watcher.start()
        rulesDirectory = FileManager.default.temporaryDirectory.appending(path: "nl-original-rules-\(UUID())")
        rules = try await OriginalHTML.compileRules(in: rulesDirectory)
    }

    override func tearDown() async throws {
        watcher.stop()
        try? FileManager.default.removeItem(at: rulesDirectory)
    }

    func testBlockedMakesNoRequestToAHost() async {
        _ = await show(OriginalHTMLCorpus.hostile(host), remote: .blocked)
        XCTAssertEqual(watcher.seen, [])
    }

    func testBlockedMakesNoRequestToALoopbackAddress() async {
        _ = await show(OriginalHTMLCorpus.hostile(loopback), remote: .blocked)
        XCTAssertEqual(watcher.seen, [])
    }

    /// The control: what the watcher sees once remote content is allowed.
    func testTheWatcherSeesWhatAllowedLoads() async {
        _ = await show(OriginalHTMLCorpus.hostile(host), remote: .allowed)
        XCTAssertTrue(watcher.seen.contains("CONNECT leak.nl-test.invalid:443"), "\(watcher.seen)")

        // Plain HTTP is asked for over HTTPS (#202): the watcher sees only
        // TLS handshakes from the loopback address, never a request in the clear.
        _ = await show(OriginalHTMLCorpus.hostile(loopback), remote: .allowed)
        XCTAssertTrue(watcher.seen.contains("TLS"), "\(watcher.seen)")
        XCTAssertFalse(watcher.seen.contains { $0.hasPrefix("GET ") }, "\(watcher.seen)")
    }

    /// Allowed is remote images, media, styles and fonts: scripts (JavaScript
    /// is off), frames, objects and a script's image reach nothing.
    func testAllowedStillLoadsNoScriptFrameOrObject() async {
        _ = await show(OriginalHTMLCorpus.noImages(loopback), remote: .allowed)
        XCTAssertEqual(watcher.seen, [])
    }

    func testScriptsDontRun() async {
        let shown = await show("<title>as sent</title><script>document.title = 'ran'</script>", remote: .blocked)
        XCTAssertEqual(shown.view.title, "as sent")
    }

    func testInlinePartsComeFromTheMessage() async {
        let png = OriginalHTMLCorpus.png1px
        let parts = ["logo@shop.example": OriginalPart(mimeType: "image/png", data: png)]
        let html = #"<img src="cid:logo@shop.example"><img src="cid:missing">"#
        let shown = await show(html, remote: .blocked, parts: parts)
        XCTAssertEqual(shown.handler.served, ["logo@shop.example"])
        XCTAssertEqual(watcher.seen, [])
    }

    /// The meta refresh is refused, not followed. (Frames and objects never
    /// get as far as a navigation: the rule list blocks their loads.)
    func testOnlyTheMessageLoads() async {
        let shown = await show(OriginalHTMLCorpus.hostile(host), remote: .blocked)
        XCTAssertTrue(shown.navigation.refused.contains("main \(host)/meta-refresh"), "\(shown.navigation.refused)")
        XCTAssertEqual(shown.view.url, OriginalHTML.messageURL)
    }

    func testAFollowedLinkGoesToTheApp() async throws {
        let shown = await show(#"<a id="go" href="https://shop.example/order">Order</a>"#, remote: .blocked)
        // The app's own script, which content settings don't stop; the
        // message's can't run.
        _ = try await shown.view.evaluateJavaScript("document.getElementById('go').click()")
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertEqual(shown.links.urls, [URL(string: "https://shop.example/order")!])
        XCTAssertEqual(shown.view.url, OriginalHTML.messageURL)
    }

    /// Only web and mail links go to the app, as on Linux (the helper's
    /// LINK_SCHEMES): any other scheme would be opened by whatever the
    /// system has for it, an SMB mount connecting to the sender's host.
    func testALinkToAnotherSchemeIsntFollowed() async throws {
        let html = #"""
            <a id="smb" href="smb://files.nl-test.invalid/share">Invoice</a>
            <a id="web" href="https://shop.example/order">Order</a>
            """#
        let shown = await show(html, remote: .blocked)
        _ = try await shown.view.evaluateJavaScript(
            "document.getElementById('smb').click(); document.getElementById('web').click()")
        let web = URL(string: "https://shop.example/order")!
        for _ in 0..<100 where !shown.links.urls.contains(web) {
            try await Task.sleep(for: .milliseconds(20))
        }
        XCTAssertEqual(shown.links.urls, [web])
        XCTAssertTrue(
            shown.navigation.refused.contains("link smb://files.nl-test.invalid/share"),
            "\(shown.navigation.refused)")
    }

    func testOnlyWebAndMailLinksAreFollowable() {
        for link in ["https://a.example/", "HTTP://a.example/", "mailto:a@example.com"] {
            XCTAssertTrue(MessageLinks.followable(URL(string: link)!), link)
        }
        for link in ["smb://h/s", "file:///etc/hosts", "ms-word:ofe|u|https://d.example/x", "javascript:x()"] {
            guard let url = URL(string: link) else { continue }
            XCTAssertFalse(MessageLinks.followable(url), link)
        }
    }

    // MARK: - Showing a message

    /// The links the view handed to the app.
    private final class Links {
        var urls: [URL] = []
    }

    private struct Shown {
        let view: WKWebView
        let window: TestWindow
        let navigation: OriginalNavigation
        let handler: OriginalSchemeHandler
        let links: Links
    }

    /// Shows `html` in an offscreen window, then waits for what it loads.
    private func show(
        _ html: String, remote: RemoteContent, parts: [String: OriginalPart] = [:]
    ) async -> Shown {
        let config = OriginalHTML.configuration(
            remote: remote, html: html, parts: parts, rules: rules, observer: watcher.endpoint)
        guard let handler = config.urlSchemeHandler(forURLScheme: "nl-msg") as? OriginalSchemeHandler else {
            fatalError("the configuration serves the message")
        }
        let frame = CGRect(x: 0, y: 0, width: 800, height: 1200)
        let view = WKWebView(frame: frame, configuration: config)
        let window = TestWindow.holding(view, frame: frame)
        let links = Links()
        let navigation = OriginalNavigation { links.urls.append($0) }
        view.navigationDelegate = navigation
        view.load(URLRequest(url: OriginalHTML.messageURL))
        await navigation.waitUntilLoaded()
        // Lazy loads, the meta refresh (1 s) and anything late.
        try? await Task.sleep(for: .seconds(2))
        return Shown(view: view, window: window, navigation: navigation, handler: handler, links: links)
    }
}

/// An offscreen window holding the view, so it lays out and loads as it would
/// on screen.
#if os(macOS)
typealias TestWindow = NSWindow

extension NSWindow {
    @MainActor
    static func holding(_ view: NSView, frame: CGRect) -> NSWindow {
        let window = NSWindow(contentRect: frame, styleMask: [.borderless], backing: .buffered, defer: false)
        window.contentView = view
        return window
    }
}
#else
typealias TestWindow = UIWindow

extension UIWindow {
    /// In the host app's scene where there is one.
    @MainActor
    static func holding(_ view: UIView, frame: CGRect) -> UIWindow {
        let scene = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first
        let window = scene.map { UIWindow(windowScene: $0) } ?? UIWindow(frame: frame)
        window.frame = frame
        window.addSubview(view)
        window.isHidden = false
        return window
    }
}
#endif
