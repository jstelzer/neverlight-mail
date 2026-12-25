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
    /// `account`: whose key opened it, by the app's id; nil: can't be told.
    case read(PushNotice, account: String?)

    init(_ userInfo: [AnyHashable: Any], keyring: () throws -> PushKeyring?) {
        guard let carried = PushNotice.carried(in: userInfo) else {
            self = .notCarried
            return
        }
        guard let found = try? keyring() else {
            self = .noKeys
            return
        }
        guard let opened = found.open(carried) else {
            self = .unreadable
            return
        }
        self = .read(opened.notice, account: opened.account)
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
        case .read(.verification(let id, _), _): return "verification for \(Self.tag(id))"
        case .read(.newMail(let states), let account):
            return "new mail for \(account.map(Self.tag) ?? "an unknown account"): "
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

    /// The delivery a notice from `account` tells of; none for a
    /// verification, when an account's state is missing (two such can't be
    /// told apart), or when it isn't sure whose server sent it (another's
    /// delivery can look the same).
    static func delivery(_ notice: PushNotice, account: String?) -> String? {
        guard let account, case .newMail(let states) = notice, !states.values.contains("") else { return nil }
        let delivered = states.sorted { $0.key < $1.key }.map { "\($0.key)@\($0.value)" }
        return ([account] + delivered).joined(separator: " ")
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

/// What a banner says. The account's name only (v1): nothing about the mail
/// is in a notice anyway.
struct PushBanner: Equatable, Sendable {
    let title: String
    let body: String
    /// Groups an account's banners.
    let thread: String

    /// `account`: whose notice it is, and what it's called; nil: can't be told.
    init(_ notice: PushNotice, account: String?, label: String?) {
        switch notice {
        case .newMail:
            title = label ?? "Neverlight Mail"
            body = "New mail"
            thread = account ?? "new-mail"
        case .verification:
            title = "Neverlight Mail"
            body = "Notifications of new mail are on."
            thread = "verification"
        }
    }
}
