import Foundation

/// One push subscription an account's server holds for its sign-in (#366).
/// Only this sign-in's are listed: a subscription belongs to the credential
/// that made it (RFC 8620 §7.2).
struct ServerSubscription: Identifiable, Equatable, Sendable {
    enum Whose: Equatable, Sendable {
        case thisDevice
        case anotherInstall
    }

    let id: String
    let whose: Whose
    /// Where it pushes: the endpoint's host, "" when the server doesn't say.
    let host: String
    /// RFC 3339; nil: it doesn't expire.
    let expires: Date?
    /// What it's pushed for; nil: everything.
    let types: [String]?
}

/// An account's list, as the Notifications pane shows it.
enum ServerSubscriptions: Equatable, Sendable {
    case loading
    case listed([ServerSubscription])
    case failed(String)
}

extension MailStore {
    /// The subscriptions this account's sign-in has, any install's.
    func serverSubscriptions(accountId: String, thisDevice: String?) async throws -> [ServerSubscription] {
        guard let session = sessions[accountId] else { throw MailStoreError.noSession }
        return Self.serverSubscriptions(try await session.push_subscriptions(), thisDevice: thisDevice)
    }

    /// Destroy one, whichever install made it.
    func destroyServerSubscription(accountId: String, id: String) async throws {
        guard let session = sessions[accountId] else { throw MailStoreError.noSession }
        _ = try await session.push_destroy(id)
    }

    nonisolated static func serverSubscriptions(_ list: FfiSubscriptionList, thisDevice: String?)
        -> [ServerSubscription]
    {
        (0..<list.subscription_count()).compactMap { list.subscription_at($0) }.map { listed in
            let device = listed.device_client_id.toString()
            return ServerSubscription(
                id: listed.id.toString(),
                whose: device == thisDevice ? .thisDevice : .anotherInstall,
                host: listed.host.toString(),
                expires: listed.expires.flatMap { try? Date($0.toString(), strategy: .iso8601) },
                types: listed.types.map { $0.toString().split(separator: ",").map(String.init) }
            )
        }
    }
}

extension MailState {
    /// List every connected account's subscriptions on its server.
    func loadServerSubscriptions() async {
        let thisDevice = try? PushKeychain.load()?.deviceClientId
        for account in accounts {
            show(.loading, of: account.id)
            do {
                let listed = try await store.serverSubscriptions(accountId: account.id, thisDevice: thisDevice)
                show(.listed(listed), of: account.id)
            } catch {
                show(.failed(errorMessage(error)), of: account.id)
            }
        }
    }

    /// Keep what an account's server listed, unless it was removed meanwhile.
    func show(_ listed: ServerSubscriptions, of accountId: String) {
        guard !removedAccounts.contains(accountId) else { return }
        serverSubscriptions[accountId] = listed
    }

    /// Remove one subscription from an account's server, then list it again.
    /// In the push lane, so it can't race a subscribe.
    func removeServerSubscription(accountId: String, id: String) async {
        var failure: String?
        await inPushLane {
            do {
                try await self.store.destroyServerSubscription(accountId: accountId, id: id)
            } catch {
                failure = errorMessage(error)
            }
        }
        await loadServerSubscriptions()
        if let failure { status = "The subscription wasn't removed: \(failure)" }
    }

    func requestRemoveServerSubscription(accountId: String, id: String) {
        Task { await removeServerSubscription(accountId: accountId, id: id) }
    }

    func requestServerSubscriptions() {
        Task { await loadServerSubscriptions() }
    }
}
