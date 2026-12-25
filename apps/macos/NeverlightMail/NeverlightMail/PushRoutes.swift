import Foundation

/// One account's pushes: the key its server encrypts them to, and what a
/// banner calls it. A notice says only an account's id on its server, and two
/// servers can use the same one (or name an account shared with this one), so
/// nothing in a notice proves who sent it. The key does: only the account's
/// own server was given it.
struct PushRoute: Codable, Equatable, Sendable {
    /// Raw P-256 private key and auth secret (`PushKeys`).
    let key: Data
    let auth: Data
    /// What a banner calls the account.
    var label: String?

    init(_ keys: PushKeys, label: String?) {
        key = keys.privateKey.rawRepresentation
        auth = keys.authSecret
        self.label = label
    }

    func keys(installId: String) -> PushKeys? {
        PushKeys(rawKey: key, authSecret: auth, installId: installId)
    }
}

/// Every account's route, by the app's own account id: written whole by the
/// app, read by the notification extension.
typealias PushRoutes = [String: PushRoute]

extension PushRoutes {
    /// These, with a new key for each of `connected` that has none.
    func adding(_ connected: Set<String>, installId: String) -> PushRoutes {
        var routes = self
        for id in connected where routes[id]?.keys(installId: installId) == nil {
            routes[id] = PushRoute(PushKeys.generate(installId: installId), label: nil)
        }
        return routes
    }

    /// Those of the accounts `holding` a subscription, as they're called now
    /// (an account not in `labels` keeps its last name).
    func kept(holding: Set<String>, labels: [String: String]) -> PushRoutes {
        var routes = filter { holding.contains($0.key) }
        for (id, label) in labels { routes[id]?.label = label }
        return routes
    }
}

/// A server's code for a new subscription, to send back to that server only:
/// the account's whose key opened it.
struct PushCode: Codable, Equatable, Sendable {
    let accountId: String
    /// Unique only on the account's server.
    let subscriptionId: String
    let code: String

    /// `codes` with `new`, which replaces an earlier one for its subscription.
    static func adding(_ new: PushCode, to codes: [PushCode]) -> [PushCode] {
        codes.filter { ($0.accountId, $0.subscriptionId) != (new.accountId, new.subscriptionId) } + [new]
    }
}

/// Where the extension keeps codes for the app. Codes that can't be read are
/// neither overwritten nor deleted.
struct PushCodeStash: Sendable {
    var read: @Sendable () throws -> Data?
    var write: @Sendable (Data) throws -> Void
    var delete: @Sendable () throws -> Void

    func stash(_ code: PushCode) throws {
        try write(JSONEncoder().encode(PushCode.adding(code, to: kept())))
    }

    /// The codes kept, now the caller's. One that can't be deleted comes
    /// again, and by then no account waits for it.
    func take() throws -> [PushCode] {
        let codes = try kept()
        try? delete()
        return codes
    }

    /// Up to v0.9.2 they had no account: those aren't read.
    private func kept() throws -> [PushCode] {
        guard let data = try read() else { return [] }
        return (try? JSONDecoder().decode([PushCode].self, from: data)) ?? []
    }
}

/// What opens a push.
struct PushKeyring: Sendable {
    /// The install's id and the key every account's subscription shared up to
    /// v0.9.2. It proves only that one of them sent the notice, so nothing
    /// opened with it is any account's.
    let shared: PushKeys
    let routes: PushRoutes

    struct Opened: Equatable, Sendable {
        let notice: PushNotice
        /// The account it's from, by the app's id; nil: can't be told.
        let account: String?

        /// The verification code it brings; none if it can't be told whose.
        var code: PushCode? {
            guard let account, case .verification(let id, let code) = notice else { return nil }
            return PushCode(accountId: account, subscriptionId: id, code: code)
        }
    }

    func open(_ carried: String?) -> Opened? {
        for (account, route) in routes {
            guard let keys = route.keys(installId: shared.installId),
                let notice = PushNotice(carried: carried, keys: keys)
            else { continue }
            return Opened(notice: notice, account: account)
        }
        return PushNotice(carried: carried, keys: shared).map { Opened(notice: $0, account: nil) }
    }
}

/// Where the routes are kept, and the credentials that go with them: the
/// keychain, or a test's own.
struct PushRouteStore: Sendable {
    /// The install's keys; nil: it has none. An error isn't "none".
    var identity: @Sendable () throws -> PushKeys?
    var read: @Sendable () throws -> PushRoutes
    var write: @Sendable (PushRoutes) throws -> Void
    /// Forget the credentials shared to ask these accounts' servers.
    var dropChecks: @Sendable (Set<String>) throws -> Void
    /// Forget the routes and the credentials shared for checks: no notice is
    /// then any account's, and no server is asked about one.
    var invalidate: @Sendable () throws -> Void
    /// Forget everything, the install's keys too, or put others in their place.
    var wipe: @Sendable (PushKeys?) throws -> Void

    static let keychain = PushRouteStore(
        identity: { try PushKeychain.load() },
        read: { try PushKeychain.routes() },
        write: { try PushKeychain.setRoutes($0) },
        dropChecks: { try PushKeychain.dropInboxChecks($0) },
        invalidate: { try PushKeychain.deleteRoutes() },
        wipe: { try PushKeychain.wipe($0) })

    /// Store `routes` if they changed. If that fails, what's stored is out of
    /// date (an old name): it goes too. A key that must go isn't left to this
    /// (`drop`).
    func publish(_ routes: PushRoutes, over previous: PushRoutes) throws {
        guard routes != previous else { return }
        do {
            try write(routes)
        } catch {
            try? invalidate()
            throw error
        }
    }

    /// These accounts' keys and shared credentials are gone when this returns,
    /// with every other account's if they can't go alone.
    func drop(_ accounts: Set<String>) throws {
        do {
            let routes = try read()
            let kept = routes.filter { !accounts.contains($0.key) }
            if kept != routes { try write(kept) }
            try dropChecks(accounts)
        } catch {
            try invalidate()
        }
    }
}
