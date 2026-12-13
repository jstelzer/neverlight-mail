import Foundation

/// The HTML view helper protocol, version 1 (`crates/html-view/PROTOCOL.md`):
/// one JSON object per line, tagged by `type`, bytes as base64.
let protocolVersion = 1

/// What the client sends.
enum Request: Decodable {
    case show(Show)
    case remote(RemoteContent)
    case resize(width: Int)
    case close

    private enum Keys: String, CodingKey { case type, remote, width }

    init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: Keys.self)
        switch try c.decode(String.self, forKey: .type) {
        case "show": self = .show(try Show(from: decoder))
        case "remote": self = .remote(try c.decode(RemoteContent.self, forKey: .remote))
        case "resize": self = .resize(width: try c.decode(Int.self, forKey: .width))
        case "close": self = .close
        case let other:
            throw DecodingError.dataCorruptedError(forKey: .type, in: c, debugDescription: "no request \(other)")
        }
    }
}

struct Show: Decodable {
    let html: String
    let parts: [Part]
    let remote: RemoteContent
    let mode: Mode

    /// The parts by content-id, as the view serves them.
    var partsByID: [String: OriginalPart] {
        Dictionary(
            parts.map { ($0.contentID, OriginalPart(mimeType: $0.mimeType, data: $0.data)) },
            uniquingKeysWith: { first, _ in first })
    }
}

struct Part: Decodable {
    let contentID: String
    let mimeType: String
    /// JSONDecoder reads base64 into Data by default.
    let data: Data

    /// Field names as on the wire.
    private enum CodingKeys: String, CodingKey {
        case contentID = "content_id"
        case mimeType = "mime_type"
        case data
    }
}

enum Mode: Decodable {
    case window(title: String)
    case snapshot(width: Int, scale: Double)

    private enum Keys: String, CodingKey { case kind, title, width, scale }

    init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: Keys.self)
        switch try c.decode(String.self, forKey: .kind) {
        case "window": self = .window(title: try c.decode(String.self, forKey: .title))
        case "snapshot":
            self = .snapshot(
                width: try c.decode(Int.self, forKey: .width), scale: try c.decode(Double.self, forKey: .scale))
        case let other:
            throw DecodingError.dataCorruptedError(forKey: .kind, in: c, debugDescription: "no mode \(other)")
        }
    }
}

extension RemoteContent: Decodable {
    init(from decoder: any Decoder) throws {
        switch try decoder.singleValueContainer().decode(String.self) {
        case "blocked": self = .blocked
        case "allowed": self = .allowed
        case let other:
            throw DecodingError.dataCorrupted(
                .init(codingPath: decoder.codingPath, debugDescription: "no remote \(other)"))
        }
    }
}

/// What the helper sends.
enum Event: Encodable {
    case hello(modes: [String])
    case snapshot(png: Data, width: Int, height: Int)
    case link(url: String)
    case closed
    case error(message: String)

    private enum Keys: String, CodingKey { case type, `protocol`, modes, png, width, height, url, message }

    func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: Keys.self)
        switch self {
        case .hello(let modes):
            try c.encode("hello", forKey: .type)
            try c.encode(protocolVersion, forKey: .protocol)
            try c.encode(modes, forKey: .modes)
        case .snapshot(let png, let width, let height):
            try c.encode("snapshot", forKey: .type)
            try c.encode(png, forKey: .png)
            try c.encode(width, forKey: .width)
            try c.encode(height, forKey: .height)
        case .link(let url):
            try c.encode("link", forKey: .type)
            try c.encode(url, forKey: .url)
        case .closed:
            try c.encode("closed", forKey: .type)
        case .error(let message):
            try c.encode("error", forKey: .type)
            try c.encode(message, forKey: .message)
        }
    }

    /// Write this event as one line on stdout, the client's only channel.
    func send() {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.withoutEscapingSlashes]
        guard var line = try? encoder.encode(self) else { return }
        line.append(0x0A)
        FileHandle.standardOutput.write(line)
    }
}
