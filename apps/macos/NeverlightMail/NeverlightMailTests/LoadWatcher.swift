import Foundation
import Network

/// A listener on 127.0.0.1 that records what reaches it: each connection's
/// first request line (`GET /path`, or `CONNECT host:port` when it stands in
/// for the proxy), or that a connection came with none (a preconnect).
/// Everything it records is a load the view tried to make (#119).
final class LoadWatcher: @unchecked Sendable {
    private let lock = NSLock()
    private var lines: [String] = []
    private let listener: NWListener

    init() throws {
        let params = NWParameters.tcp
        params.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: .any)
        listener = try NWListener(using: params)
        listener.newConnectionHandler = { [weak self] connection in self?.handle(connection) }
    }

    /// Starts listening; returns the port.
    func start() async throws -> UInt16 {
        try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<UInt16, Error>) in
            let once = Once()
            listener.stateUpdateHandler = { [listener] state in
                switch state {
                case .ready:
                    guard let port = listener.port?.rawValue, once.first() else { return }
                    continuation.resume(returning: port)
                case .failed(let error):
                    guard once.first() else { return }
                    continuation.resume(throwing: error)
                default:
                    break
                }
            }
            listener.start(queue: .global())
        }
    }

    func stop() { listener.cancel() }

    /// As an endpoint, for the view's proxy configuration.
    var endpoint: NWEndpoint {
        .hostPort(host: "127.0.0.1", port: listener.port ?? .any)
    }

    /// What has reached it so far.
    var seen: [String] { lock.withLock { lines } }

    private func record(_ line: String) { lock.withLock { lines.append(line) } }

    private func handle(_ connection: NWConnection) {
        connection.start(queue: .global())
        connection.receive(minimumIncompleteLength: 1, maximumLength: 65536) { [weak self] data, _, _, _ in
            guard let self else { return }
            guard let data, let text = String(data: data, encoding: .utf8),
                let line = text.split(separator: "\r\n").first
            else {
                self.record("(a connection, no request)")
                connection.cancel()
                return
            }
            let words = line.split(separator: " ")
            self.record(words.prefix(2).joined(separator: " "))
            // Refuse it: nothing a message asks for is served.
            let reply = "HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            connection.send(content: Data(reply.utf8), completion: .contentProcessed { _ in connection.cancel() })
        }
    }
}

/// True the first time only.
private final class Once: @unchecked Sendable {
    private let lock = NSLock()
    private var done = false

    func first() -> Bool {
        lock.withLock {
            defer { done = true }
            return !done
        }
    }
}
