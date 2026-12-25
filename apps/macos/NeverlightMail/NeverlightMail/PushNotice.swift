import CryptoKit
import Foundation
import os

/// What a mail server pushed, decrypted (RFC 8620 §7.1, §7.2.2). Read by the
/// app and by the notification extension, which writes the banner (#311).
enum PushNotice: Equatable, Sendable {
    /// New mail: each account, by the server's id, with its `EmailDelivery`
    /// state ("" if the notice has none). Two notices with one state are one
    /// delivery told twice (#366).
    case newMail(states: [String: String])
    /// A new subscription's code, to send back.
    case verification(id: String, code: String)

    init?(_ plain: Data) {
        guard let notice = try? JSONSerialization.jsonObject(with: plain) as? [String: Any] else { return nil }
        switch notice["@type"] as? String {
        case "StateChange":
            guard let changed = notice["changed"] as? [String: Any], !changed.isEmpty else { return nil }
            self = .newMail(
                states: changed.mapValues { (($0 as? [String: Any])?["EmailDelivery"] as? String) ?? "" })
        case "PushVerification":
            guard let id = notice["pushSubscriptionId"] as? String,
                let code = notice["verificationCode"] as? String
            else { return nil }
            self = .verification(id: id, code: code)
        default:
            return nil
        }
    }

    /// Decrypt what the relay carried (`nl.c` in the push), with `keys`.
    init?(carried: String?, keys: PushKeys) {
        guard let carried, let body = Base64URL.decode(carried),
            let plain = try? WebPush.decrypt(body, keys: keys)
        else { return nil }
        self.init(plain)
    }

    /// The accounts a new-mail notice names, in order.
    var accounts: [String] {
        guard case .newMail(let states) = self else { return [] }
        return states.keys.sorted()
    }

    /// The relay's ciphertext in a push's payload.
    static func carried(in userInfo: [AnyHashable: Any]) -> String? {
        (userInfo["nl"] as? [String: Any])?["c"] as? String
    }
}

/// What became of a push, for the log (#366): read, or why not.
enum PushReading: Equatable, Sendable {
    /// The relay carried no ciphertext (too large, or not encrypted).
    case notCarried
    /// This install has no push keys, or they couldn't be read.
    case noKeys
    /// Not encrypted to these keys (another install's subscription), or not
    /// a notice we know.
    case unreadable
    case read(PushNotice)

    init(_ userInfo: [AnyHashable: Any], keys: () throws -> PushKeys?) {
        guard let carried = PushNotice.carried(in: userInfo) else {
            self = .notCarried
            return
        }
        guard let found = try? keys() else {
            self = .noKeys
            return
        }
        guard let notice = PushNotice(carried: carried, keys: found) else {
            self = .unreadable
            return
        }
        self = .read(notice)
    }

    /// One line, never a name or an address. Account and subscription ids
    /// are stable, so they're logged as a short hash (`tag`): enough to tell
    /// two apart, not to look one up. A delivery state is opaque and changes
    /// with each delivery.
    var logText: String {
        switch self {
        case .notCarried: return "not carried"
        case .noKeys: return "no keys"
        case .unreadable: return "unreadable"
        case .read(.verification(let id, _)): return "verification for \(Self.tag(id))"
        case .read(.newMail(let states)):
            return "new mail "
                + states.keys.sorted().map { "\(Self.tag($0))@\(states[$0] ?? "")" }.joined(separator: " ")
        }
    }

    /// The first 4 bytes of an id's SHA-256, in hex.
    static func tag(_ id: String) -> String {
        SHA256.hash(data: Data(id.utf8)).prefix(4).map { String(format: "%02x", $0) }.joined()
    }

    /// Where a push's reading goes: the unified log, subsystem
    /// com.neverlight.mail, category push.
    static let log = Logger(subsystem: "com.neverlight.mail", category: "push")
}

/// One delivery, told more than once (#366): a server resending a notice,
/// or two subscriptions reaching this device. Each new-mail banner carries
/// its delivery (every account and its `EmailDelivery` state) in its
/// `userInfo`; a push for one already shown replaces that banner instead of
/// adding one. (The extension can't drop a push without Apple's filtering
/// entitlement, but it can remove the banner shown before.)
enum PushRepeat {
    /// Where a banner keeps its delivery.
    static let key = "nl.delivery"

    /// The delivery a notice tells of; none for a verification, when an
    /// account's state is missing (two such can't be told apart), or when
    /// it isn't sure whose server sent it (another's delivery can look the
    /// same).
    static func delivery(_ notice: PushNotice, accounts: PushedAccounts) -> String? {
        guard case .newMail(let states) = notice, !states.values.contains("") else { return nil }
        let sources = states.keys.map(accounts.source)
        guard !sources.contains(.unclear), sources.contains(where: { $0.account != nil }) else { return nil }
        return states.sorted { $0.key < $1.key }
            .map { "\(accounts.source($0.key).account ?? $0.key)@\($0.value)" }
            .joined(separator: " ")
    }

    /// The banners already shown for `delivery`, by notification id.
    static func shown(_ delivery: String, in delivered: [(id: String, userInfo: [AnyHashable: Any])]) -> [String] {
        delivered.filter { ($0.userInfo[key] as? String) == delivery }.map(\.id)
    }

    /// The silent banners a push left (#365: mail filed elsewhere, or a check
    /// that couldn't be made): once the app is open they've done their job.
    /// Only push banners (they carry a delivery); never one that sounded.
    static func quiet(in delivered: [(id: String, userInfo: [AnyHashable: Any], passive: Bool)]) -> [String] {
        delivered.filter { $0.passive && $0.userInfo[key] is String }.map(\.id)
    }
}

/// One account holding a push subscription, as the app tells the extension.
struct PushedAccount: Codable, Equatable, Sendable {
    /// Its id on its server, which its notices name. Unique only there: two
    /// servers can both have an account "1". Nil: not known yet.
    let serverId: String?
    /// What a banner calls it.
    let label: String?
}

/// Every account holding a subscription, connected or not, by the app's own
/// id. A notice says only an account's id on its server, so it's an
/// account's only if no other could have sent it.
struct PushedAccounts: Equatable, Sendable {
    enum Source: Equatable, Sendable {
        case account(String)
        /// None of ours: one shared with an account of ours, say.
        case unknown
        /// More than one account's server could have sent it.
        case unclear

        var account: String? {
            if case .account(let id) = self { return id }
            return nil
        }
    }

    let byId: [String: PushedAccount]

    func source(_ serverId: String) -> Source {
        if byId.values.contains(where: { $0.serverId == nil }) && byId.count > 1 { return .unclear }
        let having = byId.filter { $0.value.serverId == serverId }.map(\.key)
        switch having.count {
        case 0: return .unknown
        case 1: return .account(having[0])
        default: return .unclear
        }
    }

    /// Each account `holding` a subscription: as it is now if it's
    /// connected (`serverIds`), else as last known.
    static func merged(
        previous: PushedAccounts, holding: Set<String>, serverIds: [String: String], labels: [String: String]
    ) -> PushedAccounts {
        PushedAccounts(
            byId: Dictionary(
                uniqueKeysWithValues: holding.map { id in
                    let last = previous.byId[id]
                    return (
                        id, PushedAccount(serverId: serverIds[id] ?? last?.serverId, label: labels[id] ?? last?.label)
                    )
                }))
    }
}

/// What a banner says. The account's name only (v1): nothing about the mail
/// is in a notice anyway.
struct PushBanner: Equatable, Sendable {
    let title: String
    let body: String
    /// Groups an account's banners.
    let thread: String

    init(_ notice: PushNotice, accounts pushed: PushedAccounts) {
        switch notice {
        case .newMail:
            let accounts = notice.accounts.compactMap { pushed.source($0).account }
            let known = accounts.compactMap { pushed.byId[$0]?.label }
            title = known.isEmpty ? "Neverlight Mail" : known.joined(separator: ", ")
            body = "New mail"
            thread = accounts.isEmpty ? "new-mail" : accounts.joined(separator: ",")
        case .verification:
            title = "Neverlight Mail"
            body = "Notifications of new mail are on."
            thread = "verification"
        }
    }
}
