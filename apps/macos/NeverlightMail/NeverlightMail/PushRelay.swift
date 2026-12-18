import Foundation

/// The APNs relay (#311, `apps/push-relay`): it turns a mail server's push
/// into an APNs push to this device. It can't read one: each is encrypted to
/// this install's key (`PushKeys`), which never leaves the device. It
/// stores nothing and logs nothing.
///
/// To run your own: build the app under your own Apple team and bundle ID,
/// deploy `apps/push-relay` with that team's APNs key, and change `base`
/// (docs/push-notifications.md, "Running your own relay"). APNs takes pushes
/// only from the team that owns the app, so this build works with this relay.
enum PushRelay {
    static let base = URL(string: "https://apn.neverlight.com")!

    /// The APNs environment this build's device token belongs to.
    static var environment: String {
        #if DEBUG
        "development"
        #else
        "production"
        #endif
    }

    enum Failure: Error, CustomStringConvertible {
        case status(Int)
        case noURL

        var description: String {
            switch self {
            case .status(let code): "The push relay answered \(code)"
            case .noURL: "The push relay gave no endpoint"
            }
        }
    }

    /// The URL a mail server pushes to for this device: the device token,
    /// sealed by the relay so only it can read it.
    static func endpoint(deviceToken: Data) async throws -> String {
        var request = URLRequest(url: base.appending(path: "v1/endpoints"))
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        let token = deviceToken.map { String(format: "%02x", $0) }.joined()
        request.httpBody = try JSONEncoder().encode(["token": token, "environment": environment])
        let (data, response) = try await URLSession.shared.data(for: request)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard status == 201 else { throw Failure.status(status) }
        struct Endpoint: Decodable { let url: String }
        guard let url = try? JSONDecoder().decode(Endpoint.self, from: data).url else { throw Failure.noURL }
        return url
    }
}
