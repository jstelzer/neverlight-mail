import AppKit
import WebKit

/// A message rendered offscreen to a PNG: its whole height, at a width.
@MainActor
enum Snapshot {
    /// The tallest page rendered, in CSS pixels; longer ones are cut off.
    static let maxHeight = 32_000

    struct Rendered {
        let png: Data
        let width: Int
        let height: Int
    }

    enum Failure: Error, CustomStringConvertible {
        case noBitmap
        case noPNG

        var description: String {
            switch self {
            case .noBitmap: "couldn't make a bitmap for the snapshot"
            case .noPNG: "couldn't encode the snapshot as PNG"
            }
        }
    }

    /// Lay the message out `width` CSS pixels wide, then render all of it at
    /// `scale` device pixels per CSS pixel.
    static func render(_ config: WKWebViewConfiguration, width: Int, scale: Double) async throws -> Rendered {
        // One pixel tall to start: a page is never shorter than its viewport,
        // so the height measured below is the content's own.
        let start = CGRect(x: 0, y: 0, width: width, height: 1)
        let view = WKWebView(frame: start, configuration: config)
        // Never shown: a window so the view lays out and paints as on screen.
        let window = NSWindow(contentRect: start, styleMask: [.borderless], backing: .buffered, defer: false)
        window.contentView = view
        let navigation = OriginalNavigation { _ in }
        view.navigationDelegate = navigation
        view.load(URLRequest(url: OriginalHTML.messageURL))
        // A page has loaded only when every resource it asked for has, and a
        // host that takes a connection and never answers would hold it
        // forever. After `loadWait` it's stopped and drawn with what came.
        let deadline = Task { @MainActor in
            try await Task.sleep(for: Self.loadWait)
            view.stopLoading()
            navigation.stopWaiting()
        }
        await navigation.waitUntilLoaded()
        deadline.cancel()

        // Images load before the snapshot: lazy ones now, since a one-pixel
        // view never has them in sight, and then each one loaded or failed
        // (a blocked one fails at once). The page is sized to its height,
        // which they can change, and measured again until it settles.
        _ = try await view.evaluateJavaScript(Self.eagerImages)
        func size(to height: Int) -> CGRect {
            let frame = CGRect(x: 0, y: 0, width: width, height: height)
            window.setContentSize(frame.size)
            view.frame = frame
            return frame
        }
        var height = try await measure(view)
        for _ in 0..<3 {
            _ = size(to: height)
            await waitForImages(view)
            let settled = try await measure(view)
            if settled == height { break }
            height = settled
        }
        let frame = size(to: height)

        let pixelsWide = max(Int((Double(width) * scale).rounded()), 1)
        let pixelsHigh = max(Int((Double(height) * scale).rounded()), 1)
        let snapshot = WKSnapshotConfiguration()
        snapshot.rect = frame
        snapshot.afterScreenUpdates = true
        // In points: the image has this many times the backing scale pixels.
        snapshot.snapshotWidth = NSNumber(value: Double(pixelsWide) / window.backingScaleFactor)
        let image = try await view.takeSnapshot(configuration: snapshot)
        _ = (window, navigation)

        guard
            let bitmap = NSBitmapImageRep(
                bitmapDataPlanes: nil, pixelsWide: pixelsWide, pixelsHigh: pixelsHigh, bitsPerSample: 8,
                samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
                bytesPerRow: 0, bitsPerPixel: 0)
        else { throw Failure.noBitmap }
        bitmap.size = frame.size
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
        image.draw(in: frame)
        NSGraphicsContext.restoreGraphicsState()
        guard let png = bitmap.representation(using: .png, properties: [:]) else { throw Failure.noPNG }
        return Rendered(png: png, width: pixelsWide, height: pixelsHigh)
    }

    /// The longest wait for the page to load.
    static let loadWait: Duration = .seconds(10)

    /// The longest wait for a page's images.
    static let imageWait: Duration = .seconds(5)

    /// Our own script (the message's are off): every lazy image loads now.
    private static let eagerImages = """
        for (const img of document.querySelectorAll('img[loading]')) img.loading = 'eager'; 0
        """

    /// The page's height in CSS pixels, at least 1, at most `maxHeight`.
    private static func measure(_ view: WKWebView) async throws -> Int {
        let measured = try await view.evaluateJavaScript(
            "Math.max(document.documentElement.scrollHeight, document.body ? document.body.scrollHeight : 0)")
        return min(max(Int(((measured as? Double) ?? 1).rounded(.up)), 1), maxHeight)
    }

    /// Until every image has loaded or failed, or `imageWait` has passed;
    /// then what has loaded is drawn and the rest left as they are.
    private static func waitForImages(_ view: WKWebView) async {
        let clock = ContinuousClock()
        let deadline = clock.now + imageWait
        while clock.now < deadline {
            let done = try? await view.evaluateJavaScript(
                "Array.from(document.images).every(img => img.complete)")
            if (done as? Bool) == true { return }
            try? await Task.sleep(for: .milliseconds(50))
        }
    }
}
