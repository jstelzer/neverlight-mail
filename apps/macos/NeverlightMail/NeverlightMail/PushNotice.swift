import Foundation

/// What a mail server pushed, decrypted (RFC 8620 §7.1, §7.2.2). Read by the
/// app and by the notification extension, which writes the banner (#311).
enum PushNotice: Equatable, Sendable {
    /// New mail in these accounts, by the server's account id.
    case newMail(accounts: [String])
    /// A new subscription's code, to send back.
    case verification(id: String, code: String)

    init?(_ plain: Data) {
        guard let notice = try? JSONSerialization.jsonObject(with: plain) as? [String: Any] else { return nil }
        switch notice["@type"] as? String {
        case "StateChange":
            guard let changed = notice["changed"] as? [String: Any], !changed.isEmpty else { return nil }
            self = .newMail(accounts: changed.keys.sorted())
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

    /// The relay's ciphertext in a push's payload.
    static func carried(in userInfo: [AnyHashable: Any]) -> String? {
        (userInfo["nl"] as? [String: Any])?["c"] as? String
    }
}

/// What a banner says. The account's name only (v1): nothing about the mail
/// is in a notice anyway.
struct PushBanner: Equatable, Sendable {
    let title: String
    let body: String
    /// Groups an account's banners.
    let thread: String

    init(_ notice: PushNotice, names: [String: String]) {
        switch notice {
        case .newMail(let accounts):
            let known = accounts.compactMap { names[$0] }
            title = known.isEmpty ? "Neverlight Mail" : known.joined(separator: ", ")
            body = "New mail"
            thread = accounts.joined(separator: ",")
        case .verification:
            title = "Neverlight Mail"
            body = "Notifications of new mail are on."
            thread = "verification"
        }
    }
}
