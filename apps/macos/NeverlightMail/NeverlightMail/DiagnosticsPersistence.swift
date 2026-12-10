import Foundation

private struct PersistedDiagnostics: Codable {
    let events: [String]
}

enum DiagnosticsPersistence {
    static func fileURL() -> URL? {
        guard let appSupport = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
        else {
            return nil
        }
        return
            appSupport
            .appendingPathComponent("neverlight-mail", isDirectory: true)
            .appendingPathComponent("diagnostics-events.json", isDirectory: false)
    }

    static func load(maxEvents: Int) -> [String] {
        guard let url = fileURL() else { return [] }
        guard let data = try? Data(contentsOf: url) else { return [] }
        guard let payload = try? JSONDecoder().decode(PersistedDiagnostics.self, from: data) else { return [] }
        if payload.events.count <= maxEvents {
            return payload.events
        }
        return Array(payload.events.suffix(maxEvents))
    }

    static func save(events: [String]) throws {
        guard let url = fileURL() else { return }
        let dir = url.deletingLastPathComponent()
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let data = try JSONEncoder().encode(PersistedDiagnostics(events: events))
        try data.write(to: url, options: .atomic)
    }
}
