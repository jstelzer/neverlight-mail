import Foundation
import WebKit

/// The links a reader can follow from a message: the web and mail, as core's
/// `is_followable` and the Linux helper's `LINK_SCHEMES` (#281). Any other
/// scheme would go to whatever the system opens it with: an SMB mount
/// connecting to the sender's host, a local file, another app.
enum MessageLinks {
    static let schemes: Set<String> = ["http", "https", "mailto"]

    static func followable(_ url: URL) -> Bool {
        guard let scheme = url.scheme?.lowercased() else { return false }
        return schemes.contains(scheme)
    }

    /// A `mailto:` link: it opens compose here (#330), not another app.
    static func isMail(_ url: URL) -> Bool {
        url.scheme?.lowercased() == "mailto"
    }
}

/// Serves the message (`nl-msg://message/`, with its CSP as a response
/// header) and its parts (`cid:<id>`). WebKit doesn't claim `cid`, so the
/// HTML's own references work as sent (#119).
@MainActor
final class OriginalSchemeHandler: NSObject, WKURLSchemeHandler {
    private let html: Data
    private let csp: String
    private let parts: [String: OriginalPart]
    /// The parts served, by content-id, in order.
    private(set) var served: [String] = []

    init(html: String, csp: String, parts: [String: OriginalPart]) {
        self.html = Data(html.utf8)
        self.csp = csp
        self.parts = parts
    }

    func webView(_ webView: WKWebView, start task: any WKURLSchemeTask) {
        guard let url = task.request.url else {
            task.didFailWithError(URLError(.badURL))
            return
        }
        if url.scheme == "nl-msg" {
            guard url == OriginalHTML.messageURL else {
                task.didFailWithError(URLError(.fileDoesNotExist))
                return
            }
            let headers = ["Content-Type": "text/html; charset=utf-8", "Content-Security-Policy": csp]
            respond(task, url: url, headers: headers, body: html)
            return
        }
        let raw = String(url.absoluteString.dropFirst("cid:".count))
        let id = raw.removingPercentEncoding ?? raw
        guard let part = parts[id] else {
            task.didFailWithError(URLError(.fileDoesNotExist))
            return
        }
        served.append(id)
        respond(task, url: url, headers: ["Content-Type": part.mimeType], body: part.data)
    }

    func webView(_ webView: WKWebView, stop task: any WKURLSchemeTask) {}

    private func respond(_ task: any WKURLSchemeTask, url: URL, headers: [String: String], body: Data) {
        guard let response = HTTPURLResponse(url: url, statusCode: 200, httpVersion: "HTTP/1.1", headerFields: headers)
        else {
            task.didFailWithError(URLError(.cannotParseResponse))
            return
        }
        task.didReceive(response)
        task.didReceive(body)
        task.didFinish()
    }
}

/// Only the message itself loads. A link the reader follows goes to
/// `onLink` (the browser or compose); everything else a message tries, meta
/// refresh, frames, forms, objects, is refused.
@MainActor
final class OriginalNavigation: NSObject, WKNavigationDelegate {
    private let onLink: (URL) -> Void
    private var loaded = false
    private var isDone = false
    private var finished: [CheckedContinuation<Void, Never>] = []
    /// What was refused, as `main|subframe <url>`, for tests and diagnostics.
    private(set) var refused: [String] = []

    init(onLink: @escaping (URL) -> Void) {
        self.onLink = onLink
    }

    /// Returns once the message has loaded (or failed to).
    func waitUntilLoaded() async {
        if isDone { return }
        await withCheckedContinuation { finished.append($0) }
    }

    func webView(
        _ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
        decisionHandler: @escaping @MainActor @Sendable (WKNavigationActionPolicy) -> Void
    ) {
        let mainFrame = action.targetFrame?.isMainFrame ?? true
        guard let url = action.request.url else {
            decisionHandler(.cancel)
            return
        }
        if !loaded && mainFrame && url == OriginalHTML.messageURL {
            loaded = true
            decisionHandler(.allow)
            return
        }
        if action.navigationType == .linkActivated {
            // Not followed, as on Linux (#281): recorded with what else was refused.
            if MessageLinks.followable(url) {
                onLink(url)
            } else {
                refused.append("link \(url.absoluteString)")
            }
        } else {
            refused.append("\(mainFrame ? "main" : "subframe") \(url.absoluteString)")
        }
        decisionHandler(.cancel)
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) { done() }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: any Error) { done() }

    func webView(
        _ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: any Error
    ) { done() }

    /// Stops waiting for the load: the snapshot draws a page still loading
    /// after its deadline as it is.
    func stopWaiting() { done() }

    private func done() {
        isDone = true
        let waiting = finished
        finished = []
        for continuation in waiting { continuation.resume() }
    }
}
