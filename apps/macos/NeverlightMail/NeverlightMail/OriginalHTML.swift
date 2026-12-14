import Foundation
import Network
import WebKit

/// Whether a message's original may load remote content (#35): the second,
/// explicit step after "Show original". Blocked, the view makes no request.
enum RemoteContent: Sendable {
    case blocked
    case allowed
}

/// One of the message's parts, served to its HTML as `cid:<id>`.
struct OriginalPart: Sendable {
    let mimeType: String
    let data: Data
}

/// The locked-down WKWebView a message's own HTML is shown in (#35, #119).
///
/// Every load is blocked by three layers, each alone enough for most of what
/// a message can do, with a gap the others close (#119):
/// - a content rule list blocking every network scheme (it alone also stops
///   `<link rel=preconnect>`, which a CSP doesn't cover);
/// - a CSP response header on the message itself (`nl-msg://message/`);
/// - a proxy that goes nowhere, with no failover (loopback and private
///   addresses bypass any proxy; the other two layers cover them).
///
/// In the app, App Transport Security also refuses plain-HTTP loads to a
/// host (not to an address); with remote content allowed, those images
/// don't load either (#35 decides).
///
/// And always: JavaScript off, a non-persistent data store, no navigation
/// but the message itself (links go to `onLink`), no fraud-warning lookups.
/// The HTML has been through core's `prepare_original` (resource hints gone).
@MainActor
enum OriginalHTML {
    static let messageURL = URL(string: "nl-msg://message/")!

    /// Every scheme that reaches a network. One rule each: WebKit's
    /// `url-filter` has no alternation. The message (`nl-msg:`) and its parts
    /// (`cid:`) aren't on it.
    static let blockRules = """
        [
          {"trigger": {"url-filter": "^https?:"}, "action": {"type": "block"}},
          {"trigger": {"url-filter": "^wss?:"}, "action": {"type": "block"}},
          {"trigger": {"url-filter": "^ftp:"}, "action": {"type": "block"}},
          {"trigger": {"url-filter": "^file:"}, "action": {"type": "block"}},
          {"trigger": {"url-filter": "^blob:"}, "action": {"type": "block"}}
        ]
        """

    /// Nothing from outside the message: its parts and inline data only.
    static let blockedCSP =
        "default-src 'none'; img-src cid: data:; media-src cid: data:; style-src 'unsafe-inline'; "
        + "font-src data:; form-action 'none'; base-uri 'none'"

    /// Remote images, media, styles and fonts too, every one over HTTPS: a
    /// plain `http:` URL is asked for as `https:` (upgrade-insecure-requests),
    /// so nothing from the message travels in the clear, and ATS, which
    /// refuses plain HTTP to a host, sees only HTTPS (#202). Still no scripts,
    /// frames, forms or objects.
    static let allowedCSP =
        "default-src 'none'; img-src cid: data: http: https:; media-src cid: data: http: https:; "
        + "style-src 'unsafe-inline' http: https:; font-src data: http: https:; form-action 'none'; base-uri 'none'; "
        + "upgrade-insecure-requests"

    /// Nothing listens on the discard port: a load sent through it fails.
    static let deadProxy = NWEndpoint.hostPort(host: "127.0.0.1", port: 9)

    /// The rule list, compiled into a store at `directory` (WebKit keeps the
    /// compiled form there and reuses it).
    static func compileRules(in directory: URL) async throws -> WKContentRuleList {
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        guard let store = WKContentRuleListStore(url: directory) else {
            throw CocoaError(.fileWriteUnknown)
        }
        guard
            let rules = try await store.compileContentRuleList(
                forIdentifier: "nl-original-block-remote", encodedContentRuleList: blockRules)
        else {
            throw CocoaError(.coderInvalidValue)
        }
        return rules
    }

    /// A configuration showing `html` with `parts`. `observer`, for tests
    /// only: send every proxied load there instead, to watch what's tried.
    static func configuration(
        remote: RemoteContent, html: String, parts: [String: OriginalPart], rules: WKContentRuleList,
        observer: NWEndpoint? = nil
    ) -> WKWebViewConfiguration {
        let config = WKWebViewConfiguration()
        let store = WKWebsiteDataStore.nonPersistent()
        let csp: String
        switch remote {
        case .blocked:
            config.userContentController.add(rules)
            store.proxyConfigurations = [proxy(to: observer ?? deadProxy)]
            csp = blockedCSP
        case .allowed:
            if let observer {
                store.proxyConfigurations = [proxy(to: observer)]
            }
            csp = allowedCSP
        }
        config.websiteDataStore = store
        config.defaultWebpagePreferences.allowsContentJavaScript = false
        config.preferences.javaScriptCanOpenWindowsAutomatically = false
        config.preferences.isFraudulentWebsiteWarningEnabled = false
        config.mediaTypesRequiringUserActionForPlayback = .all
        let handler = OriginalSchemeHandler(html: html, csp: csp, parts: parts)
        config.setURLSchemeHandler(handler, forURLScheme: "nl-msg")
        config.setURLSchemeHandler(handler, forURLScheme: "cid")
        return config
    }

    private static func proxy(to endpoint: NWEndpoint) -> ProxyConfiguration {
        var proxy = ProxyConfiguration(httpCONNECTProxy: endpoint)
        proxy.allowFailover = false
        return proxy
    }
}
