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
        static let pending = "push.pending"
        static let leftover = "push.leftover"
        static let endpointToken = "push.endpoint.token"
        static let endpointURL = "push.endpoint.url"
    }

    var choice: PushChoice {
        get { defaults.string(forKey: Key.choice).flatMap(PushChoice.init(rawValue:)) ?? .off }
        nonmutating set { defaults.set(newValue.rawValue, forKey: Key.choice) }
    }

    /// Account id → the subscription it verified.
    var verified: [String: String] {
        get { defaults.dictionary(forKey: Key.verified) as? [String: String] ?? [:] }
        nonmutating set { defaults.set(newValue, forKey: Key.verified) }
    }

    /// Subscription id → its account, until its code is sent back.
    var pending: [String: String] {
        get { defaults.dictionary(forKey: Key.pending) as? [String: String] ?? [:] }
        nonmutating set { defaults.set(newValue, forKey: Key.pending) }
    }

    /// The accounts whose server pushes new mail: verified subscriptions.
    /// Their banners come from the push, not the app's refresh (#311).
    var pushedAccounts: Set<String> {
        choice == .on ? Set(verified.keys) : []
    }

    /// Accounts a reset couldn't reach: their server still has this
    /// install's old subscription, until it's next told.
    var leftover: Set<String> {
        get { Set(defaults.stringArray(forKey: Key.leftover) ?? []) }
        nonmutating set { defaults.set(newValue.sorted(), forKey: Key.leftover) }
    }

    /// The accounts this install made a subscription on, verified or not,
    /// and those a reset left one on.
    var holding: Set<String> {
        Set(verified.keys).union(pending.values).union(leftover)
    }

    /// An account's subscription is gone.
    func forget(accountId: String) {
        verified[accountId] = nil
        pending = pending.filter { $0.value != accountId }
        leftover.remove(accountId)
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
        for key in [Key.verified, Key.pending, Key.leftover, Key.endpointToken, Key.endpointURL] {
            defaults.removeObject(forKey: key)
        }
    }
}
