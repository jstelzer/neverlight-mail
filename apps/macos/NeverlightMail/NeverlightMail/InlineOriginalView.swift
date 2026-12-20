import SwiftUI
import WebKit

/// A trusted sender's original inside its conversation card (#215): the
/// same locked-down view as the sheet's, as tall as its content, so the
/// conversation scrolls and the page doesn't.
struct InlineOriginalView: View {
    let html: String
    let parts: [String: OriginalPart]
    let remote: RemoteContent
    let rules: WKContentRuleList
    let onLink: (URL) -> Void
    /// One point to start: a page is never shorter than its view, so the
    /// first measure is the content's own height.
    @State private var height: CGFloat = 1

    var body: some View {
        FittingWebView(html: html, parts: parts, remote: remote, rules: rules, onLink: onLink) { height = $0 }
            .frame(height: height)
            .frame(maxWidth: .infinity)
    }
}

/// A WKWebView that measures its content when it has loaded and whenever
/// its width changes.
final class MeasuringWebView: WKWebView {
    /// The tallest a page is shown, in points.
    static let maxHeight: CGFloat = 32_000
    var onHeight: ((CGFloat) -> Void)?
    var navigation: OriginalNavigation?
    private var measuredWidth: CGFloat = 0

    /// Our own script (the message's are off): the body's height, which,
    /// unlike the document's, doesn't grow to fill the view.
    private static let heightScript = """
        (() => { const b = document.body; if (!b) return 1;
          const s = getComputedStyle(b);
          return b.scrollHeight + parseFloat(s.marginTop) + parseFloat(s.marginBottom); })()
        """

    func measure() {
        Task { @MainActor in
            guard let measured = try? await evaluateJavaScript(Self.heightScript) as? Double else { return }
            onHeight?(min(max(CGFloat(measured).rounded(.up), 1), Self.maxHeight))
        }
    }

    private func widthChanged() {
        guard bounds.width != measuredWidth, bounds.width > 0 else { return }
        measuredWidth = bounds.width
        measure()
    }

    #if os(macOS)
    override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        widthChanged()
    }
    #else
    override func layoutSubviews() {
        super.layoutSubviews()
        widthChanged()
    }
    #endif
}

private struct FittingWebView {
    let html: String
    let parts: [String: OriginalPart]
    let remote: RemoteContent
    let rules: WKContentRuleList
    let onLink: (URL) -> Void
    let onHeight: (CGFloat) -> Void

    @MainActor
    private func makeWebView() -> MeasuringWebView {
        let config = OriginalHTML.configuration(remote: remote, html: html, parts: parts, rules: rules)
        let view = MeasuringWebView(frame: .zero, configuration: config)
        view.onHeight = onHeight
        // Held by the view: WKWebView keeps its delegate weakly.
        let navigation = OriginalNavigation(onLink: onLink)
        view.navigation = navigation
        view.navigationDelegate = navigation
        #if os(iOS)
        view.scrollView.isScrollEnabled = false
        #endif
        view.load(URLRequest(url: OriginalHTML.messageURL))
        Task { @MainActor [weak view] in
            await navigation.waitUntilLoaded()
            view?.measure()
        }
        return view
    }
}

#if os(macOS)
extension FittingWebView: NSViewRepresentable {
    func makeNSView(context: Context) -> MeasuringWebView { makeWebView() }
    func updateNSView(_ view: MeasuringWebView, context: Context) {}
}
#else
extension FittingWebView: UIViewRepresentable {
    func makeUIView(context: Context) -> MeasuringWebView { makeWebView() }
    func updateUIView(_ view: MeasuringWebView, context: Context) {}
}
#endif
