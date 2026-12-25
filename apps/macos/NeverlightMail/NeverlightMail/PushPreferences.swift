import Foundation

/// Whether this install asked for push through the relay (#311). Off until
/// the user turns it on in Settings.
enum PushChoice: String, Sendable {
    case on
    case off
}

/// What the settings pane shows about push as a whole.
enum PushPhase: Equatable, Sendable {
    case off
    /// Turning on, or subscribing the accounts.
    case starting
    case on
    /// Turning off, unsubscribing the accounts.
    case stopping
    /// Unsubscribing the accounts and forgetting everything, to start over.
    case resetting
    case failed(String)
}

/// Push's bookkeeping, none of it secret (the keys are in the keychain,
/// `PushKeychain`): the choice, each account's verified subscription, the
/// subscriptions waiting for their code, and the relay endpoint for the
/// current device token. The endpoint is kept because the relay seals each
/// one afresh: a new endpoint every launch would replace every subscription
/// and wait for its code again.
struct PushPreferences {
    private let defaults: UserDefaults

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
    }

    private enum Key {
        static let choice = "push.choice"
        static let verified = "push.verified"
        static let awaiting = "push.awaiting"
        /// Up to v0.9.2: subscription id → account.
        static let pending = "push.pending"
        static let leftover = "push.leftover"
        static let cleanup = "push.cleanup"
        static let wiping = "push.wiping"
        static let endpointToken = "push.endpoint.token"
        static let endpointURL = "push.endpoint.url"
        static let whenUnchecked = "push.when-unchecked"
    }

    var choice: PushChoice {
        get { defaults.string(forKey: Key.choice).flatMap(PushChoice.init(rawValue:)) ?? .off }
        nonmutating set { defaults.set(newValue.rawValue, forKey: Key.choice) }
    }

    /// What a banner does when the extension couldn't check where the mail
    /// went (#365): kept through a reset, like the choice.
    var whenUnchecked: InboxCheck.WhenUnchecked {
        get { defaults.string(forKey: Key.whenUnchecked).flatMap(InboxCheck.WhenUnchecked.init(rawValue:)) ?? .silent }
        nonmutating set { defaults.set(newValue.rawValue, forKey: Key.whenUnchecked) }
    }

    /// Account id → the subscription it verified.
    var verified: [String: String] {
        get { defaults.dictionary(forKey: Key.verified) as? [String: String] ?? [:] }
        nonmutating set { defaults.set(newValue, forKey: Key.verified) }
    }

    /// Account id → its subscription waiting for its code. Never by the
    /// subscription's id alone: two servers can use the same one.
    var pending: [String: String] {
        get {
            if let kept = defaults.dictionary(forKey: Key.awaiting) as? [String: String] { return kept }
            let old = defaults.dictionary(forKey: Key.pending) as? [String: String] ?? [:]
            return Dictionary(old.map { ($0.value, $0.key) }, uniquingKeysWith: { first, _ in first })
        }
        nonmutating set {
            defaults.set(newValue, forKey: Key.awaiting)
            defaults.removeObject(forKey: Key.pending)
        }
    }

    /// Whether `code` is for the subscription its own account waits on.
    func awaits(_ code: PushCode) -> Bool { pending[code.accountId] == code.subscriptionId }

    /// The accounts whose server pushes new mail: verified subscriptions.
    /// Their banners come from the push, not the app's refresh (#311).
    var pushedAccounts: Set<String> {
        choice == .on ? Set(verified.keys) : []
    }

    /// Accounts a reset or a subscribe pass couldn't reach (or that failed
    /// there): their server may still have this install's old subscription,
    /// until it's next told.
    var leftover: Set<String> {
        get { Set(defaults.stringArray(forKey: Key.leftover) ?? []) }
        nonmutating set { defaults.set(newValue.sorted(), forKey: Key.leftover) }
    }

    /// The accounts this install made a subscription on, verified or not,
    /// and those a reset left one on.
    var holding: Set<String> {
        Set(verified.keys).union(pending.keys).union(leftover)
    }

    /// Accounts whose key and shared credential must leave the keychain
    /// (their subscription is gone, or was another credential's). Until they
    /// have, no server is given a key for them. One in `holding` too still
    /// has a subscription to destroy or replace.
    var cleanup: Set<String> {
        get { Set(defaults.stringArray(forKey: Key.cleanup) ?? []) }
        nonmutating set { defaults.set(newValue.sorted(), forKey: Key.cleanup) }
    }

    /// Turning push off, or a reset, began and hasn't deleted everything yet.
    var wiping: Bool {
        get { defaults.bool(forKey: Key.wiping) }
        nonmutating set { defaults.set(newValue, forKey: Key.wiping) }
    }

    /// An account's subscription is gone, or out of reach; its key is next.
    func retire(accountId: String) {
        cleanup.insert(accountId)  // First: a crash between forgets nothing.
        forget(accountId: accountId)
    }

    /// An account needs a new key, whether or not its server still has the
    /// subscription made with this one.
    func rotate(accountId: String) {
        cleanup.insert(accountId)
        supersede(accountId: accountId)
    }

    /// An account's subscription was made with another key: its server still
    /// has it, but the next subscribe there replaces it.
    func supersede(accountId: String) {
        guard holding.contains(accountId) else { return }
        forget(accountId: accountId)
        leftover.insert(accountId)
    }

    /// An account's subscription is gone.
    func forget(accountId: String) {
        verified[accountId] = nil
        pending[accountId] = nil
        leftover.remove(accountId)
    }

    /// What a subscribe pass made of each account it reached. One that held a
    /// subscription and isn't subscribed now (not connected, or it failed)
    /// still has it on its server: it stays held, as left over, so turning
    /// off or the next subscribe there still reaches it.
    func record(_ states: [String: PushAccountState]) {
        let held = holding
        var verified: [String: String] = [:]
        var pending: [String: String] = [:]
        for (accountId, state) in states {
            switch state {
            case .subscribed(let id): verified[accountId] = id
            case .awaitingVerification(let id): pending[accountId] = id
            case .failed: break
            }
        }
        let subscribed = Set(verified.keys).union(pending.keys)
        self.verified = verified
        self.pending = pending
        // A subscribe replaces what was left: same install id.
        leftover = held.subtracting(subscribed)
    }

    /// The endpoint made for `token`, if it's the last one made.
    func endpoint(for token: Data) -> String? {
        guard defaults.data(forKey: Key.endpointToken) == token else { return nil }
        return defaults.string(forKey: Key.endpointURL)
    }

    func remember(endpoint: String, for token: Data) {
        defaults.set(token, forKey: Key.endpointToken)
        defaults.set(endpoint, forKey: Key.endpointURL)
    }

    /// Forget everything but the choice.
    func clear() {
        for key in [
            Key.verified, Key.awaiting, Key.pending, Key.leftover, Key.cleanup, Key.wiping, Key.endpointToken,
            Key.endpointURL,
        ] {
            defaults.removeObject(forKey: key)
        }
    }
}
