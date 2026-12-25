import CryptoKit
import Foundation
import Security

/// A Web Push identity (RFC 8291, #311): the P-256 key a mail server
/// encrypts each push to, and the auth secret mixed into it. Only this device
/// holds them, so the relay that forwards a push (and Apple) sees ciphertext.
/// Each account has its own (`PushRoute`), all with the install's id.
struct PushKeys: Sendable {
    let privateKey: P256.KeyAgreement.PrivateKey
    let authSecret: Data
    /// The install's own id, in every subscription it makes.
    let installId: String

    init(privateKey: P256.KeyAgreement.PrivateKey, authSecret: Data, installId: String) {
        self.privateKey = privateKey
        self.authSecret = authSecret
        self.installId = installId
    }

    /// As stored; nil if it's no key.
    init?(rawKey: Data, authSecret: Data, installId: String) {
        guard let key = try? P256.KeyAgreement.PrivateKey(rawRepresentation: rawKey) else { return nil }
        self.init(privateKey: key, authSecret: authSecret, installId: installId)
    }

    /// The public key a subscription sends (`p256dh`): the uncompressed
    /// point, base64url.
    var p256dh: String { Base64URL.encode(privateKey.publicKey.x963Representation) }
    var auth: String { Base64URL.encode(authSecret) }

    var deviceClientId: String {
        #if os(macOS)
        "neverlight-macos-\(installId)"
        #else
        "neverlight-ios-\(installId)"
        #endif
    }

    /// A new identity. A reset keeps `installId`: a server it couldn't
    /// reach still has a subscription under it, which the next subscribe
    /// there replaces.
    static func generate(installId: String = UUID().uuidString.lowercased()) -> PushKeys {
        var secret = Data(count: 16)
        let status = secret.withUnsafeMutableBytes { SecRandomCopyBytes(kSecRandomDefault, 16, $0.baseAddress!) }
        precondition(status == errSecSuccess, "SecRandomCopyBytes failed: \(status)")
        return PushKeys(
            privateKey: P256.KeyAgreement.PrivateKey(),
            authSecret: secret,
            installId: installId
        )
    }
}

/// What the app and its notification extension share (#311), in the app's
/// keychain group: readable after the first unlock (a push often arrives
/// while the device is locked), never backed up or moved to another device.
/// - the identity: the install's id, and the key subscriptions up to v0.9.2
///   used;
/// - the routes: each account's key and what its banner says, by the app's
///   account id;
/// - the verification codes the extension received, for the app to send back.
enum PushKeychain {
    private static let service = "neverlight-mail-push"

    private enum Item: String {
        case identity = "web-push-identity"
        case routes = "account-routes"
        /// Up to v0.9.2: labels by the server's account id. Only deleted.
        case accountNames = "account-names"
        case verificationCodes = "verification-codes"
        case inboxChecks = "inbox-checks"
        case inboxSeen = "inbox-seen"
        case whenUnchecked = "when-unchecked"
    }

    private struct Stored: Codable {
        let key: Data
        let auth: Data
        let install: String
    }

    enum Failure: Error, CustomStringConvertible {
        case keychain(OSStatus)
        case unreadable

        var description: String {
            switch self {
            case .keychain(let status):
                let text = SecCopyErrorMessageString(status, nil) as String? ?? "status \(status)"
                return "The keychain refused the push keys: \(text)"
            case .unreadable:
                return "The stored push keys can't be read"
            }
        }
    }

    private static func query(_ item: Item) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: item.rawValue,
            kSecUseDataProtectionKeychain as String: true,
        ]
    }

    private static func read(_ item: Item) throws -> Data? {
        var query = query(item)
        query[kSecReturnData as String] = true
        var result: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        if status == errSecItemNotFound { return nil }
        guard status == errSecSuccess, let data = result as? Data else { throw Failure.keychain(status) }
        return data
    }

    private static func write(_ item: Item, _ data: Data) throws {
        let found = SecItemUpdate(query(item) as CFDictionary, [kSecValueData as String: data] as CFDictionary)
        if found == errSecSuccess { return }
        guard found == errSecItemNotFound else { throw Failure.keychain(found) }
        var add = query(item)
        add[kSecValueData as String] = data
        add[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        let status = SecItemAdd(add as CFDictionary, nil)
        guard status == errSecSuccess else { throw Failure.keychain(status) }
    }

    /// Delete every one of `items` that can be; one already gone is deleted.
    private static func remove(_ items: [Item]) throws {
        let refused = items.map { SecItemDelete(query($0) as CFDictionary) }
            .first { $0 != errSecSuccess && $0 != errSecItemNotFound }
        if let refused { throw Failure.keychain(refused) }
    }

    /// The stored identity; nil if there is none.
    static func load() throws -> PushKeys? {
        guard let data = try read(.identity) else { return nil }
        guard let stored = try? JSONDecoder().decode(Stored.self, from: data),
            let keys = PushKeys(rawKey: stored.key, authSecret: stored.auth, installId: stored.install)
        else { throw Failure.unreadable }
        return keys
    }

    /// The stored identity, made and stored first if there is none.
    static func loadOrCreate() throws -> PushKeys {
        if let keys = try load() { return keys }
        let keys = PushKeys.generate()
        try store(keys)
        return keys
    }

    static func store(_ keys: PushKeys) throws {
        let stored = Stored(key: keys.privateKey.rawRepresentation, auth: keys.authSecret, install: keys.installId)
        try write(.identity, JSONEncoder().encode(stored))
    }

    /// What opens a push; nil: this install has no push keys. Routes that
    /// can't be read name nobody.
    static func keyring() throws -> PushKeyring? {
        try load().map { PushKeyring(shared: $0, routes: (try? routes()) ?? [:]) }
    }

    /// Every account's key and name; none stored: none.
    static func routes() throws -> PushRoutes {
        guard let data = try read(.routes) else { return [:] }
        guard let routes = try? JSONDecoder().decode(PushRoutes.self, from: data) else { throw Failure.unreadable }
        return routes
    }

    static func setRoutes(_ routes: PushRoutes) throws {
        try write(.routes, JSONEncoder().encode(routes))
        try? remove([.accountNames])
    }

    static func deleteRoutes() throws { try remove([.routes, .accountNames, .inboxChecks]) }

    /// What the extension needs to ask each account's server where new mail
    /// went (#365), by the app's account id.
    static func inboxChecks() -> [String: PushCheck] { (try? storedInboxChecks()) ?? [:] }

    private static func storedInboxChecks() throws -> [String: PushCheck] {
        guard let data = try read(.inboxChecks) else { return [:] }
        guard let checks = try? JSONDecoder().decode([String: PushCheck].self, from: data) else {
            throw Failure.unreadable
        }
        // Up to v0.9.2 they were kept by the server's.
        return Dictionary(checks.values.map { ($0.appAccountId, $0) }, uniquingKeysWith: { first, _ in first })
    }

    static func setInboxChecks(_ checks: [String: PushCheck]) throws {
        try write(.inboxChecks, JSONEncoder().encode(checks))
    }

    /// Forget what's shared to ask these accounts' servers.
    static func dropInboxChecks(_ accounts: Set<String>) throws {
        let checks = try storedInboxChecks()
        let kept = checks.filter { !accounts.contains($0.key) }
        if kept != checks { try setInboxChecks(kept) }
    }

    /// What the extension's last checks found, by the app's account id:
    /// its own, never written by the app.
    static func inboxSeen() -> [String: InboxCheck.Seen] {
        guard let data = try? read(.inboxSeen) else { return [:] }
        return (try? JSONDecoder().decode([String: InboxCheck.Seen].self, from: data)) ?? [:]
    }

    static func setInboxSeen(_ seen: [String: InboxCheck.Seen]) throws {
        try write(.inboxSeen, JSONEncoder().encode(seen))
    }

    /// The user's choice for a check that couldn't be made; the app keeps it
    /// (`PushPreferences.whenUnchecked`) and copies it here.
    static func whenUnchecked() -> InboxCheck.WhenUnchecked {
        guard let data = try? read(.whenUnchecked) else { return .silent }
        return InboxCheck.WhenUnchecked(rawValue: String(decoding: data, as: UTF8.self)) ?? .silent
    }

    static func setWhenUnchecked(_ choice: InboxCheck.WhenUnchecked) throws {
        try write(.whenUnchecked, Data(choice.rawValue.utf8))
    }

    static func deleteInboxChecks() throws { try remove([.inboxChecks]) }

    /// The verification codes the extension received, for the app to send back.
    static let codes = PushCodeStash(
        read: { try read(.verificationCodes) },
        write: { try write(.verificationCodes, $0) },
        delete: { try remove([.verificationCodes]) })

    /// Forget everything (push turned off, or reset); the identity last, and
    /// replaced if there's a `replacement`: another try needs its install id.
    static func wipe(_ replacement: PushKeys?) throws {
        try remove([.routes, .accountNames, .verificationCodes, .inboxChecks, .inboxSeen, .whenUnchecked])
        guard let replacement else { return try remove([.identity]) }
        try store(replacement)
    }
}

/// One account's check, as the app shares it with the notification
/// extension (#365): where to ask, with what credential and until when, and
/// which mailbox is the Inbox. Kept in the shared keychain group, readable
/// after the first unlock (pushes come while the device is locked). The
/// extension only reads it and never renews the credential.
struct PushCheck: Codable, Equatable, Sendable {
    /// The app's own id for the account.
    let appAccountId: String
    let apiUrl: String
    /// The account's id on its server: what its notices name.
    let accountId: String
    let inboxId: String
    /// The `Authorization` header's value.
    let authorization: String
    /// Not used after this; nil: it doesn't expire.
    let validUntil: Date?

    /// The checks to keep: each `fresh` one, and the last one of an account
    /// still `holding` a subscription that this round didn't reach (not
    /// connected: its notices still come); any other is dropped.
    static func merged(previous: [String: PushCheck], fresh: [PushCheck], holding: Set<String>) -> [String: PushCheck] {
        let reached = Set(fresh.map(\.appAccountId))
        var checks: [String: PushCheck] = [:]
        for check in previous.values where holding.contains(check.appAccountId) && !reached.contains(check.appAccountId)
        {
            checks[check.appAccountId] = check
        }
        for check in fresh { checks[check.appAccountId] = check }
        return checks
    }
}

/// Decrypting a push (RFC 8291 over RFC 8188 `aes128gcm`, one record).
enum WebPush {
    enum Failure: Error, Equatable {
        case truncated
        case badSenderKey
        /// More than one record: a push this small never needs two.
        case multipleRecords
        case badPadding
    }

    static func decrypt(_ body: Data, keys: PushKeys) throws -> Data {
        try decrypt(body, privateKey: keys.privateKey, authSecret: keys.authSecret)
    }

    static func decrypt(_ body: Data, privateKey: P256.KeyAgreement.PrivateKey, authSecret: Data) throws -> Data {
        let bytes = [UInt8](body)
        guard bytes.count > 21 else { throw Failure.truncated }
        let salt = Data(bytes[0..<16])
        let recordSize = bytes[16..<20].reduce(0) { $0 << 8 | Int($1) }
        let idLength = Int(bytes[20])
        guard bytes.count >= 21 + idLength + 17 else { throw Failure.truncated }
        guard bytes.count <= 21 + idLength + recordSize else { throw Failure.multipleRecords }
        let senderPublic = Data(bytes[21..<(21 + idLength)])
        let ciphertext = Data(bytes[(21 + idLength)...])

        guard let sender = try? P256.KeyAgreement.PublicKey(x963Representation: senderPublic) else {
            throw Failure.badSenderKey
        }
        let shared = try privateKey.sharedSecretFromKeyAgreement(with: sender)
        let keyInfo = Data("WebPush: info\0".utf8) + privateKey.publicKey.x963Representation + senderPublic
        let ikm = shared.hkdfDerivedSymmetricKey(
            using: SHA256.self, salt: authSecret, sharedInfo: keyInfo, outputByteCount: 32)
        let cek = HKDF<SHA256>.deriveKey(
            inputKeyMaterial: ikm, salt: salt, info: Data("Content-Encoding: aes128gcm\0".utf8),
            outputByteCount: 16)
        let nonce = HKDF<SHA256>.deriveKey(
            inputKeyMaterial: ikm, salt: salt, info: Data("Content-Encoding: nonce\0".utf8), outputByteCount: 12)
        let box = try AES.GCM.SealedBox(
            nonce: AES.GCM.Nonce(data: nonce.withUnsafeBytes { Data($0) }),
            ciphertext: ciphertext.dropLast(16),
            tag: ciphertext.suffix(16)
        )
        let padded = try AES.GCM.open(box, using: cek)
        // The data, then the last record's delimiter (2), then zeros.
        guard let end = padded.lastIndex(where: { $0 != 0 }), padded[end] == 2 else { throw Failure.badPadding }
        return padded[padded.startIndex..<end]
    }
}

enum Base64URL {
    static func encode(_ data: Data) -> String {
        data.base64EncodedString()
            .replacingOccurrences(of: "+", with: "-")
            .replacingOccurrences(of: "/", with: "_")
            .replacingOccurrences(of: "=", with: "")
    }

    static func decode(_ text: String) -> Data? {
        var base64 = text.replacingOccurrences(of: "-", with: "+").replacingOccurrences(of: "_", with: "/")
        base64 += String(repeating: "=", count: (4 - base64.count % 4) % 4)
        return Data(base64Encoded: base64)
    }
}
