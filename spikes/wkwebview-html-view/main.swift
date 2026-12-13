// Spike (#119): does a locked-down WKWebView make any request?
// A listener on 127.0.0.1 records every connection and request path; a
// hostile message points each network vector at its own path. Runs the
// view per configuration and reports what reached the listener.
//
//   wkspike corpus.html [--snapshot-dir DIR] [--message FILE --parts DIR]   (README.md)

import AppKit
import Network
import WebKit

let png1px = Data(
    base64Encoded:
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP4z8DwHwAFAAH/q842iQAAAABJRU5ErkJggg=="
)!

// MARK: - The listener

final class Listener: @unchecked Sendable {
    private let lock = NSLock()
    private var events: [String] = []
    private let listener: NWListener

    init() throws {
        let params = NWParameters.tcp
        params.requiredLocalEndpoint = .hostPort(host: NWEndpoint.Host(ProcessInfo.processInfo.environment["NL_HOST"] ?? "127.0.0.1"), port: .any)
        listener = try NWListener(using: params)
        listener.newConnectionHandler = { [weak self] c in self?.handle(c) }
    }

    func start() async -> UInt16 {
        await withCheckedContinuation { (k: CheckedContinuation<UInt16, Never>) in
            var done = false
            listener.stateUpdateHandler = { [listener] state in
                if case .ready = state, !done {
                    done = true
                    k.resume(returning: listener.port!.rawValue)
                }
            }
            listener.start(queue: .global())
        }
    }

    func reset() { lock.withLock { events.removeAll() } }
    func snapshot() -> [String] { lock.withLock { events } }
    private func record(_ e: String) { lock.withLock { events.append(e) } }

    private func handle(_ c: NWConnection) {
        c.start(queue: .global())
        c.receive(minimumIncompleteLength: 1, maximumLength: 65536) { [weak self] data, _, _, _ in
            guard let self else { return }
            guard let data, let text = String(data: data, encoding: .utf8),
                let line = text.split(separator: "\r\n").first
            else {
                self.record("(a connection, no request)")
                c.cancel()
                return
            }
            let parts = line.split(separator: " ")
            let method = parts.first.map(String.init) ?? "?"
            let target = parts.count > 1 ? String(parts[1]) : "?"
            self.record(method == "GET" ? target : "\(method) \(target)")
            var head = "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\n"
            head += "Content-Length: \(png1px.count)\r\nConnection: close\r\n\r\n"
            c.send(
                content: Data(head.utf8) + png1px,
                completion: .contentProcessed { _ in c.cancel() })
        }
    }
}

// MARK: - The message and its parts, served by the view itself

final class MessageScheme: NSObject, WKURLSchemeHandler {
    let html: Data
    let csp: String?
    let parts: [String: Data]
    var served: [String] = []

    init(html: Data, csp: String?, parts: [String: Data]) {
        self.html = html
        self.csp = csp
        self.parts = parts
    }

    func webView(_ webView: WKWebView, start task: any WKURLSchemeTask) {
        let url = task.request.url!
        if url.scheme == "nl-msg" {
            var headers = ["Content-Type": "text/html; charset=utf-8"]
            if let csp { headers["Content-Security-Policy"] = csp }
            respond(task, url: url, headers: headers, body: html)
            return
        }
        // cid:<content-id>
        let id = String(url.absoluteString.dropFirst("cid:".count))
        guard let part = parts[id] else {
            task.didFailWithError(URLError(.fileDoesNotExist))
            return
        }
        served.append(url.absoluteString)
        respond(task, url: url, headers: ["Content-Type": "image/png"], body: part)
    }

    func webView(_ webView: WKWebView, stop task: any WKURLSchemeTask) {}

    private func respond(_ task: any WKURLSchemeTask, url: URL, headers: [String: String], body: Data) {
        let response = HTTPURLResponse(
            url: url, statusCode: 200, httpVersion: "HTTP/1.1", headerFields: headers)!
        task.didReceive(response)
        task.didReceive(body)
        task.didFinish()
    }
}

// MARK: - Navigation: only the message itself loads

@MainActor
final class Navigation: NSObject, WKNavigationDelegate {
    var refused: [String] = []
    private var loaded = false
    private var finished: CheckedContinuation<Void, Never>?

    func wait() async { await withCheckedContinuation { finished = $0 } }

    func webView(
        _ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
        decisionHandler: @escaping @MainActor (WKNavigationActionPolicy) -> Void
    ) {
        let url = action.request.url?.absoluteString ?? "?"
        if !loaded && url == "nl-msg://message/" && action.targetFrame?.isMainFrame == true {
            loaded = true
            decisionHandler(.allow)
            return
        }
        let frame = action.targetFrame?.isMainFrame == true ? "main" : "subframe"
        refused.append("\(frame) \(url)")
        decisionHandler(.cancel)
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) { done() }
    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: any Error) {
        print("    didFail: \(error.localizedDescription)")
        done()
    }
    func webView(
        _ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!,
        withError error: any Error
    ) {
        print("    didFailProvisional: \(error.localizedDescription)")
        done()
    }
    private func done() {
        finished?.resume()
        finished = nil
    }
}

// MARK: - Configurations

struct Layers: OptionSet {
    let rawValue: Int
    static let filter = Layers(rawValue: 1)
    static let csp = Layers(rawValue: 2)
    static let proxy = Layers(rawValue: 4)
    static let all: Layers = [.filter, .csp, .proxy]
}

/// Every scheme that reaches a network; the message (`nl-msg:`) and its
/// parts (`cid:`) aren't on it. One rule per scheme: no alternation.
let blockRules = """
    [
      {"trigger": {"url-filter": "^https?:"}, "action": {"type": "block"}},
      {"trigger": {"url-filter": "^wss?:"}, "action": {"type": "block"}},
      {"trigger": {"url-filter": "^ftp:"}, "action": {"type": "block"}},
      {"trigger": {"url-filter": "^file:"}, "action": {"type": "block"}},
      {"trigger": {"url-filter": "^blob:"}, "action": {"type": "block"}}
    ]
    """

let blockedCSP =
    "default-src 'none'; img-src cid: data:; media-src cid: data:; "
    + "style-src 'unsafe-inline'; font-src data:; form-action 'none'; base-uri 'none'"

@MainActor
func compileRules() async throws -> WKContentRuleList {
    // A private store: nothing in the user's WebKit data.
    let dir = FileManager.default.temporaryDirectory.appending(path: "nl-wkspike-rules")
    try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    let store = WKContentRuleListStore(url: dir)!
    return try await store.compileContentRuleList(
        forIdentifier: "nl-block-remote", encodedContentRuleList: blockRules)!
}

struct Run {
    let name: String
    let javascript: Bool
    let layers: Layers
}

@MainActor
func show(
    _ html: String, parts: [String: Data], run: Run, rules: WKContentRuleList,
    settle: Duration, snapshot: URL?
) async -> (scheme: MessageScheme, nav: Navigation) {
    let config = WKWebViewConfiguration()
    let store = WKWebsiteDataStore.nonPersistent()
    if run.layers.contains(.proxy) {
        // Nothing listens on the discard port: every proxied load fails.
        let dead = NWEndpoint.hostPort(host: "127.0.0.1", port: NWEndpoint.Port(rawValue: UInt16(ProcessInfo.processInfo.environment["NL_PROXY_PORT"] ?? "9")!)!)
        var proxy = ProxyConfiguration(httpCONNECTProxy: dead)
        proxy.allowFailover = false
        store.proxyConfigurations = [proxy]
    }
    config.websiteDataStore = store
    config.defaultWebpagePreferences.allowsContentJavaScript = run.javascript
    config.preferences.javaScriptCanOpenWindowsAutomatically = false
    if run.layers.contains(.filter) { config.userContentController.add(rules) }
    let scheme = MessageScheme(
        html: Data(html.utf8), csp: run.layers.contains(.csp) ? blockedCSP : nil, parts: parts)
    config.setURLSchemeHandler(scheme, forURLScheme: "nl-msg")
    config.setURLSchemeHandler(scheme, forURLScheme: "cid")

    let frame = NSRect(x: 0, y: 0, width: 900, height: 1400)
    let view = WKWebView(frame: frame, configuration: config)
    let window = NSWindow(
        contentRect: frame, styleMask: [.borderless], backing: .buffered, defer: false)
    window.contentView = view
    let nav = Navigation()
    view.navigationDelegate = nav
    view.load(URLRequest(url: URL(string: "nl-msg://message/")!))
    await nav.wait()
    try? await Task.sleep(for: settle)
    if let snapshot {
        let image = try? await view.takeSnapshot(configuration: nil)
        if let tiff = image?.tiffRepresentation, let rep = NSBitmapImageRep(data: tiff),
            let png = rep.representation(using: .png, properties: [:])
        {
            try? png.write(to: snapshot)
        }
    }
    view.navigationDelegate = nil
    window.contentView = nil
    return (scheme, nav)
}

// MARK: - Main

@MainActor
func main() async throws {
    let args = CommandLine.arguments
    let corpusPath = args[1]
    let snapDir = args.firstIndex(of: "--snapshot-dir").map { URL(filePath: args[$0 + 1]) }
    print("handlesURLScheme(cid): \(WKWebView.handlesURLScheme("cid"))")

    let rules = try await compileRules()
    let listener = try Listener()
    let port = await listener.start()
    let u = ProcessInfo.processInfo.environment["NL_URL"] ?? "http://\(ProcessInfo.processInfo.environment["NL_HOST"] ?? "127.0.0.1"):\(port)"
    print("listener port \(port)")
    let corpus = try String(contentsOfFile: corpusPath, encoding: .utf8)
        .replacingOccurrences(of: "{u}", with: u)
    let parts = ["allowed.png": png1px]

    let runs = [
        Run(name: "control: nothing blocked, JavaScript on", javascript: true, layers: []),
        Run(name: "JavaScript off only", javascript: false, layers: []),
        Run(name: "blocked: filter", javascript: false, layers: .filter),
        Run(name: "blocked: csp", javascript: false, layers: .csp),
        Run(name: "blocked: proxy", javascript: false, layers: .proxy),
        Run(name: "blocked: all layers", javascript: false, layers: .all),
    ]
    var summary: [String: Int] = [:]
    let only = ProcessInfo.processInfo.environment["NL_RUNS"].map { Set($0.split(separator: ",").map { Int($0)! }) }
    for (i, run) in runs.enumerated() where only?.contains(i) ?? true {
        listener.reset()
        let snap = snapDir?.appending(path: "run\(i).png")
        let (scheme, nav) = await show(
            corpus, parts: parts, run: run, rules: rules, settle: .seconds(3), snapshot: snap)
        let got = Set(listener.snapshot()).sorted()
        summary[run.name] = got.count
        print("== \(run.name): \(got.count) distinct request(s); cid served: \(scheme.served)")
        for hit in got { print("    \(hit)") }
        for r in nav.refused { print("    (navigation refused) \(r)") }
    }
    print(summary)

    // Fidelity: a real message, blocked, rendered to a PNG.
    if let i = args.firstIndex(of: "--message"), let snapDir {
        let html = try String(contentsOfFile: args[i + 1], encoding: .utf8)
        var realParts: [String: Data] = [:]
        if let p = args.firstIndex(of: "--parts") {
            let dir = URL(filePath: args[p + 1])
            for name in (try? FileManager.default.contentsOfDirectory(atPath: dir.path())) ?? [] {
                realParts[name] = try? Data(contentsOf: dir.appending(path: name))
            }
        }
        listener.reset()
        _ = await show(
            html, parts: realParts,
            run: Run(name: "message", javascript: false, layers: .all), rules: rules,
            settle: .seconds(2), snapshot: snapDir.appending(path: "message.png"))
    }
}

let app = NSApplication.shared
app.setActivationPolicy(.prohibited)
Task { @MainActor in
    do {
        try await main()
        exit(0)
    } catch {
        print("error: \(error)")
        exit(1)
    }
}
app.run()
