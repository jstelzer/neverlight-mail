import Foundation

/// Where pushes for an account go (#311): what the settings pane lists.
enum PushAccountState: Equatable, Sendable {
    /// Subscribed and verified: the server pushes new mail.
    case subscribed(id: String)
    /// Subscribed; waiting for the server's code, which comes as a push.
    case awaitingVerification(id: String)
    /// The server, or this subscription, failed; the message says why. Mail
    /// is still found while the app runs, and in the background on iOS.
    case failed(String)
}

/// An account's current credential, as the store hands it over (#365).
struct PushAccess: Equatable, Sendable {
    let apiUrl: String
    let accountId: String
    let authorization: String
    let validUntil: Date?
}

extension MailStore {
    func connectedIds() -> Set<String> { Set(sessions.keys) }

    /// Subscribe every connected account to `endpoint` with its own key,
    /// keeping each one's subscription that `verified` names where it still
    /// fits.
    func pushSubscribeAll(endpoint: String, keys: [String: PushKeys], verified: [String: String]) async -> [String:
        PushAccountState]
    {
        var states: [String: PushAccountState] = [:]
        for (accountId, session) in sessions {
            // Connected since the keys were made: the next pass has it.
            guard let keys = keys[accountId] else { continue }
            let target = FfiPushTarget(
                device_client_id: RustString(keys.deviceClientId),
                url: RustString(endpoint),
                p256dh: RustString(keys.p256dh),
                auth: RustString(keys.auth)
            )
            do {
                let subscribed = try await session.push_subscribe(target, verified[accountId])
                states[accountId] = Self.pushState(subscribed)
            } catch {
                states[accountId] = .failed(storeErrorMessage(error))
            }
        }
        return states
    }

    /// Send back the code the server pushed for subscription `id`.
    func pushVerify(accountId: String, id: String, code: String) async throws -> PushAccountState {
        guard let session = sessions[accountId] else { throw MailStoreError.noSession }
        return Self.pushState(try await session.push_verify(id, code))
    }

    /// Destroy this install's subscriptions on one account.
    func pushUnsubscribe(accountId: String, deviceClientId: String) async throws {
        guard let session = sessions[accountId] else { throw MailStoreError.noSession }
        _ = try await session.push_unsubscribe(deviceClientId)
    }

    /// Destroy this install's subscriptions on every connected account and
    /// every account `holding` one; the accounts that failed, with why. One
    /// holding a subscription but not connected has failed: it's still there.
    func pushUnsubscribeAll(deviceClientId: String, holding: Set<String>) async -> [String: String] {
        var failed: [String: String] = [:]
        for accountId in holding.union(sessions.keys) {
            guard let session = sessions[accountId] else {
                failed[accountId] = storeErrorMessage(MailStoreError.noSession)
                continue
            }
            do {
                _ = try await session.push_unsubscribe(deviceClientId)
            } catch {
                failed[accountId] = storeErrorMessage(error)
            }
        }
        return failed
    }

    /// Each connected account's current credential, for the notification
    /// extension's own check (#365), by the app's account id.
    func pushAccesses() async -> [String: PushAccess] {
        var accesses: [String: PushAccess] = [:]
        for (accountId, session) in sessions {
            guard let access = try? await session.push_access() else { continue }
            accesses[accountId] = Self.pushAccess(access)
        }
        return accesses
    }

    nonisolated static func pushAccess(_ access: FfiPushAccess) -> PushAccess {
        PushAccess(
            apiUrl: access.api_url.toString(),
            accountId: access.account_id.toString(),
            authorization: access.authorization.toString(),
            validUntil: access.valid_until.flatMap { try? Date($0.toString(), strategy: .iso8601) }
        )
    }

    nonisolated static func pushState(_ subscribed: FfiSubscribed) -> PushAccountState {
        let id = subscribed.id.toString()
        switch subscribed.state {
        case .Verified: return .subscribed(id: id)
        case .AwaitsVerification: return .awaitingVerification(id: id)
        }
    }
}
