import AppKit
import CoreGraphics

// nl-html-view: a message's original HTML in WKWebView, for clients that
// don't link WebKit (the TUI; crates/html-view/PROTOCOL.md, #36).
//
//   nl-html-view                    the protocol on stdin/stdout
//   nl-html-view snapshot --width N [--scale S] [--allow-remote] < message.html > page.png

/// WebKit needs a logged-in GUI session, even offscreen (none over ssh into
/// a Mac nobody is logged into).
let hasSession = CGSessionCopyCurrentDictionary() != nil
let arguments = Array(CommandLine.arguments.dropFirst())

if arguments.first == "snapshot" {
    guard hasSession else {
        FileHandle.standardError.write(Data("nl-html-view: no GUI session to render in\n".utf8))
        exit(1)
    }
    let app = NSApplication.shared
    app.setActivationPolicy(.prohibited)
    Task { await CommandLineSnapshot.run(Array(arguments.dropFirst())) }
    app.run()
} else if hasSession {
    let app = NSApplication.shared
    app.setActivationPolicy(.accessory)
    let session = HelperSession()
    Event.hello(modes: ["window", "snapshot"]).send()
    Thread.detachNewThread {
        while let line = readLine() {
            DispatchQueue.main.async { MainActor.assumeIsolated { session.receive(line) } }
        }
        DispatchQueue.main.async { MainActor.assumeIsolated { session.receive(nil) } }
    }
    app.run()
} else {
    // Nothing can be shown here: say so, then refuse every request.
    Event.hello(modes: []).send()
    while let line = readLine() {
        if line.contains("\"close\"") { break }
        Event.error(message: "no GUI session to render in").send()
    }
}
