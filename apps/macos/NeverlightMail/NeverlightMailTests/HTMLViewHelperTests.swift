#if os(macOS)
import AppKit
import XCTest

/// The HTML view helper (#36) as the TUI runs it: the real `nl-html-view`
/// from the app's `Contents/Helpers`, spoken to over its pipes in
/// `crates/html-view/PROTOCOL.md`'s protocol.
final class HTMLViewHelperTests: XCTestCase {
    private var helper: HelperProcess!

    override func setUp() async throws {
        helper = try HelperProcess()
    }

    override func tearDown() async throws {
        helper.stop()
    }

    func testHelloComesFirstWithBothModes() async throws {
        let hello = try await helper.next()
        XCTAssertEqual(hello["type"] as? String, "hello")
        XCTAssertEqual(hello["protocol"] as? Int, 1)
        XCTAssertEqual(hello["modes"] as? [String], ["window", "snapshot"])
    }

    func testASnapshotIsTheWholePageAtItsScale() async throws {
        let page = try await snapshot("<body style='margin:0'><div style='height:3000px;background:#88c'></div></body>")
        XCTAssertEqual(page.width, 600)
        XCTAssertGreaterThanOrEqual(page.height, 6000)
        XCTAssertEqual(page.image.pixelsWide, 600)
    }

    /// A short message is as tall as its content, not a screenful.
    func testAShortMessageIsShort() async throws {
        let page = try await snapshot("<body style='margin:0'><p style='margin:0;height:40px'>Hi</p></body>", scale: 1)
        XCTAssertEqual(page.height, 40)
    }

    func testInlinePartsAreDrawn() async throws {
        let html = "<body style='margin:0'><img src='cid:red@x' style='display:block;width:100px;height:100px'></body>"
        let parts: [[String: Any]] = [
            ["content_id": "red@x", "mime_type": "image/png", "data": Self.redPixel.base64EncodedString()]
        ]
        let page = try await snapshot(html, parts: parts, scale: 1)
        let color = try XCTUnwrap(page.image.colorAt(x: 50, y: 50)?.usingColorSpace(.sRGB))
        XCTAssertGreaterThan(color.redComponent, 0.9, "\(color)")
        // Clearly red, not the white of a missing image (color management
        // moves pure red a little).
        XCTAssertLessThan(color.greenComponent, 0.3, "\(color)")
        XCTAssertLessThan(color.blueComponent, 0.3, "\(color)")
    }

    /// An image far down the page that loads lazily is drawn: the page lays
    /// out one pixel tall first, where a lazy image is never in view.
    func testALazyImageFarDownIsDrawn() async throws {
        let html = """
            <body style='margin:0'><div style='height:2000px'></div>
            <img loading='lazy' src='cid:red@x' style='display:block;width:100px;height:100px'></body>
            """
        let parts: [[String: Any]] = [
            ["content_id": "red@x", "mime_type": "image/png", "data": Self.redPixel.base64EncodedString()]
        ]
        let page = try await snapshot(html, parts: parts, scale: 1)
        XCTAssertEqual(page.height, 2100)
        let color = try XCTUnwrap(page.image.colorAt(x: 50, y: 2050)?.usingColorSpace(.sRGB))
        XCTAssertGreaterThan(color.redComponent, 0.9, "\(color)")
        XCTAssertLessThan(color.greenComponent, 0.3, "\(color)")
    }

    /// The leak test, through the helper: a hostile message aimed at a
    /// loopback watcher (which no proxy covers), blocked, makes no request.
    func testBlockedMakesNoRequest() async throws {
        let watcher = try LoadWatcher()
        let port = try await watcher.start()
        defer { watcher.stop() }
        _ = try await snapshot(OriginalHTMLCorpus.hostile("http://127.0.0.1:\(port)"))
        try await Task.sleep(for: .seconds(1))
        XCTAssertEqual(watcher.seen, [])
    }

    /// The control: allowed, the same message reaches the watcher, and every
    /// plain-HTTP URL in it is asked for over HTTPS (#202).
    func testAllowedReachesTheWatcherOverHTTPSOnly() async throws {
        let watcher = try LoadWatcher()
        let port = try await watcher.start()
        defer { watcher.stop() }
        _ = try await snapshot(OriginalHTMLCorpus.hostile("http://127.0.0.1:\(port)"), remote: "allowed")
        try await Task.sleep(for: .seconds(1))
        XCTAssertTrue(watcher.seen.contains("TLS"), "\(watcher.seen)")
        // Nothing in the clear: handshakes, and preconnects that sent nothing.
        let inTheClear = watcher.seen.filter { !["TLS", "(a connection, no request)"].contains($0) }
        XCTAssertEqual(inTheClear, [], "\(watcher.seen)")
    }

    /// Allowed is remote images, media, styles and fonts: scripts, frames,
    /// objects and a script's image reach nothing.
    func testAllowedStillLoadsNoScriptFrameOrObject() async throws {
        let watcher = try LoadWatcher()
        let port = try await watcher.start()
        defer { watcher.stop() }
        _ = try await snapshot(OriginalHTMLCorpus.noImages("http://127.0.0.1:\(port)"), remote: "allowed")
        try await Task.sleep(for: .seconds(1))
        XCTAssertEqual(watcher.seen, [])
    }

    /// Allowed: an image whose host takes the connection and never answers.
    /// The page is drawn anyway, after the load's deadline.
    func testAHostThatNeverAnswersDoesntHoldTheSnapshot() async throws {
        let watcher = try LoadWatcher(answers: false)
        let port = try await watcher.start()
        defer { watcher.stop() }
        let clock = ContinuousClock()
        let started = clock.now
        _ = try await snapshot(
            "<p>x</p><img src='http://127.0.0.1:\(port)/img' width=10 height=10>", remote: "allowed")
        XCTAssertLessThan(clock.now - started, .seconds(30))
    }

    func testResizeAndRemoteRenderAgain() async throws {
        _ = try await snapshot("<p>Hi</p>")
        try helper.send(["type": "resize", "width": 500])
        let resized = try await helper.next()
        XCTAssertEqual(resized["type"] as? String, "snapshot")
        XCTAssertEqual(resized["width"] as? Int, 1000)
        try helper.send(["type": "remote", "remote": "allowed"])
        let again = try await helper.next()
        XCTAssertEqual(again["type"] as? String, "snapshot")
        XCTAssertEqual(again["width"] as? Int, 1000)
    }

    func testABadRequestIsAnErrorAndTheHelperGoesOn() async throws {
        _ = try await helper.next()
        try helper.send(["type": "launch"])
        let error = try await helper.next()
        XCTAssertEqual(error["type"] as? String, "error")
        try helper.send(["type": "resize", "width": 10])
        let nothingShown = try await helper.next()
        XCTAssertEqual(nothingShown["type"] as? String, "error")
        try helper.send(["type": "close"])
        helper.process.waitUntilExit()
        XCTAssertEqual(helper.process.terminationStatus, 0)
    }

    func testTheCommandLineWritesAPNG() throws {
        let process = Process()
        process.executableURL = HelperProcess.url
        process.arguments = ["snapshot", "--width", "320", "--scale", "2"]
        let input = Pipe()
        let output = Pipe()
        process.standardInput = input
        process.standardOutput = output
        process.standardError = FileHandle.nullDevice
        try process.run()
        input.fileHandleForWriting.write(Data("<p>Hello</p>".utf8))
        try input.fileHandleForWriting.close()
        let png = output.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        XCTAssertEqual(process.terminationStatus, 0)
        XCTAssertEqual(NSBitmapImageRep(data: png)?.pixelsWide, 640)
    }

    // MARK: - Helpers

    private struct Page {
        let width: Int
        let height: Int
        let image: NSBitmapImageRep
    }

    /// Show `html` in snapshot mode, 300 CSS pixels wide, and decode the PNG.
    private func snapshot(
        _ html: String, parts: [[String: Any]] = [], remote: String = "blocked", scale: Double = 2
    ) async throws -> Page {
        let hello = try await helper.next()
        XCTAssertEqual(hello["type"] as? String, "hello")
        try helper.send([
            "type": "show", "html": html, "parts": parts, "remote": remote,
            "mode": ["kind": "snapshot", "width": 300, "scale": scale],
        ])
        let event = try await helper.next()
        XCTAssertEqual(event["type"] as? String, "snapshot", "\(event)")
        let png = try XCTUnwrap(Data(base64Encoded: try XCTUnwrap(event["png"] as? String)))
        let image = try XCTUnwrap(NSBitmapImageRep(data: png))
        return Page(
            width: try XCTUnwrap(event["width"] as? Int), height: try XCTUnwrap(event["height"] as? Int),
            image: image)
    }

    /// A 1×1 PNG, pure red (RGB, no alpha).
    private static let redPixel = Data(
        base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVQI12P4z8AAAAMBAQAY3Y2wAAAAAElFTkSuQmCC")!
}

/// The helper as a child process, one JSON line at a time.
private final class HelperProcess {
    static var url: URL {
        Bundle.main.bundleURL.appending(path: "Contents/Helpers/nl-html-view")
    }

    let process = Process()
    private let input = Pipe()
    private let output = Pipe()
    private var lines: AsyncLineSequence<FileHandle.AsyncBytes>.AsyncIterator

    init() throws {
        process.executableURL = Self.url
        process.standardInput = input
        process.standardOutput = output
        process.standardError = FileHandle.nullDevice
        lines = output.fileHandleForReading.bytes.lines.makeAsyncIterator()
        try process.run()
    }

    func send(_ message: [String: Any]) throws {
        var line = try JSONSerialization.data(withJSONObject: message)
        line.append(0x0A)
        input.fileHandleForWriting.write(line)
    }

    func next() async throws -> [String: Any] {
        guard let line = try await lines.next() else {
            throw CocoaError(.fileReadUnknown)
        }
        return try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any])
    }

    func stop() {
        if process.isRunning { process.terminate() }
    }
}
#endif
