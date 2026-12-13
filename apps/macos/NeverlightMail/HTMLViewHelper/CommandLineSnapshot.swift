import AppKit

/// `nl-html-view snapshot`: the HTML on stdin rendered to a PNG on stdout,
/// without a client (fidelity checks by hand, `| wezterm imgcat`).
@MainActor
enum CommandLineSnapshot {
    static let usage = "usage: nl-html-view snapshot --width N [--scale S] [--allow-remote] < message.html > page.png\n"

    static func run(_ arguments: [String]) async {
        var width: Int?
        var scale = 1.0
        var remote = RemoteContent.blocked
        var rest = arguments[...]
        while let flag = rest.popFirst() {
            switch flag {
            case "--width": width = rest.popFirst().flatMap { Int($0) }
            case "--scale": scale = rest.popFirst().flatMap { Double($0) } ?? 0
            case "--allow-remote": remote = .allowed
            default: fail(usage)
            }
        }
        guard let width, width > 0, scale > 0 else { fail(usage) }
        let html = String(decoding: FileHandle.standardInput.readDataToEndOfFile(), as: UTF8.self)
        do {
            let rules = try await HelperSession().blockRules()
            let config = OriginalHTML.configuration(remote: remote, html: html, parts: [:], rules: rules)
            let rendered = try await Snapshot.render(config, width: width, scale: scale)
            FileHandle.standardOutput.write(rendered.png)
            exit(0)
        } catch {
            fail("nl-html-view: \(error)\n")
        }
    }

    static func fail(_ message: String) -> Never {
        FileHandle.standardError.write(Data(message.utf8))
        exit(2)
    }
}
