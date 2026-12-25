import CryptoKit
import XCTest

@testable import NeverlightMail

/// What the notification extension does with a push (#311): decrypt it, read
/// the notice, write the banner.
final class PushNoticeTests: XCTestCase {
    /// #365 step 4: only a push's silent banners go when the app opens.
    func testOpeningRemovesOnlyAPushsSilentBanners() {
        let delivery: [AnyHashable: Any] = [PushRepeat.key: "u1=s1"]
        let delivered: [(id: String, userInfo: [AnyHashable: Any], passive: Bool)] = [
            ("filed", delivery, true),
            ("sounded", delivery, false),
            ("apps-own", [:], true),
            ("no-delivery", ["other": 1], false),
        ]
        XCTAssertEqual(PushRepeat.quiet(in: delivered), ["filed"])
    }

    private func json(_ text: String) -> Data { Data(text.utf8) }

    func testNewMailIsReadFromTheCiphertext() throws {
        let keys = PushKeys.generate()
        let carried = try pushed(
            json(#"{"@type":"StateChange","changed":{"u2":{"EmailDelivery":"J9"},"u1":{"EmailDelivery":"J8"}}}"#),
            to: keys)
        XCTAssertEqual(PushNotice(carried: carried, keys: keys), .newMail(states: ["u1": "J8", "u2": "J9"]))
        XCTAssertNil(PushNotice(carried: carried, keys: PushKeys.generate()), "another install can't read it")
        XCTAssertNil(PushNotice(carried: nil, keys: keys))
    }

    func testAVerificationIsRead() {
        let notice = PushNotice(
            json(#"{"@type":"PushVerification","pushSubscriptionId":"s1","verificationCode":"c0de"}"#))
        XCTAssertEqual(notice, .verification(id: "s1", code: "c0de"))
    }

    func testAnythingElseIsNoNotice() {
        XCTAssertNil(PushNotice(json(#"{"@type":"StateChange","changed":{}}"#)))
        XCTAssertNil(PushNotice(json(#"{"@type":"PushVerification","pushSubscriptionId":"s1"}"#)))
        XCTAssertNil(PushNotice(json(#"{"@type":"Other"}"#)))
        XCTAssertNil(PushNotice(json("not json")))
    }

    func testAStateChangeWithoutADeliveryStateStillCounts() {
        XCTAssertEqual(
            PushNotice(json(#"{"@type":"StateChange","changed":{"u1":{"Email":"E4"}}}"#)), .newMail(states: ["u1": ""]))
    }

    /// The log line (#366) says why a push wasn't read, and for new mail each
    /// account's delivery state: the same state twice is one delivery told twice.
    func testAPushIsLoggedAsReadOrWhyNot() throws {
        let keys = PushKeys.generate()
        let keyring = PushKeyring(shared: .generate(), routes: ["a": PushRoute(keys, label: "Work")])
        let other = PushKeyring(shared: .generate(), routes: [:])
        let carried = try pushed(
            json(#"{"@type":"StateChange","changed":{"u2":{"EmailDelivery":"J9"},"u1":{"EmailDelivery":"J8"}}}"#),
            to: keys)
        let push: [AnyHashable: Any] = ["aps": [:], "nl": ["c": carried]]
        let read = PushReading(push, keyring: { keyring })
        XCTAssertEqual(read, .read(.newMail(states: ["u1": "J8", "u2": "J9"]), account: "a"))
        XCTAssertEqual(
            read.logText,
            "new mail for \(PushReading.tag("a")): \(PushReading.tag("u1"))@J8 \(PushReading.tag("u2"))@J9",
            "account ids as a hash, never in the clear")
        XCTAssertEqual(PushReading.tag("u1").count, 8)
        XCTAssertNotEqual(PushReading.tag("u1"), PushReading.tag("u2"))
        XCTAssertFalse(read.logText.contains("u1"))
        XCTAssertEqual(PushReading(["aps": [:]], keyring: { keyring }), .notCarried)
        XCTAssertEqual(PushReading(push, keyring: { nil }), .noKeys)
        XCTAssertEqual(PushReading(push, keyring: { throw CocoaError(.fileReadUnknown) }), .noKeys)
        XCTAssertEqual(PushReading(push, keyring: { other }), .unreadable)
        XCTAssertEqual(PushReading(push, keyring: { other }).logText, "unreadable")
        let code = try pushed(
            json(#"{"@type":"PushVerification","pushSubscriptionId":"s1","verificationCode":"c0de"}"#), to: keys)
        let verification = PushReading(["nl": ["c": code]], keyring: { keyring })
        XCTAssertEqual(
            verification.logText, "verification for \(PushReading.tag("s1"))", "the code itself is never logged")
    }

    /// A delivery told twice replaces its banner (#366); another delivery,
    /// or a notice without a state, doesn't.
    func testARepeatedDeliveryIsFoundAmongTheBannersShown() {
        let notice = PushNotice.newMail(states: ["u2": "J9", "u1": "J8"])
        XCTAssertEqual(PushRepeat.delivery(notice, account: "a"), "a u1@J8 u2@J9")
        XCTAssertNotEqual(
            PushRepeat.delivery(notice, account: "a"), PushRepeat.delivery(notice, account: "b"),
            "another server's delivery can look the same")
        XCTAssertNil(PushRepeat.delivery(notice, account: nil))
        XCTAssertNil(
            PushRepeat.delivery(.newMail(states: ["u1": ""]), account: "a"), "no state: can't tell repeats apart")
        XCTAssertNil(PushRepeat.delivery(.verification(id: "s1", code: "c"), account: "a"))
        let shown: [(id: String, userInfo: [AnyHashable: Any])] = [
            ("a", [PushRepeat.key: "u1@J8 u2@J9"]),
            ("b", [PushRepeat.key: "u1@J7"]),
            ("c", ["aps": [:]]),
            ("d", [PushRepeat.key: "u1@J8 u2@J9"]),
        ]
        XCTAssertEqual(PushRepeat.shown("u1@J8 u2@J9", in: shown), ["a", "d"])
        XCTAssertEqual(PushRepeat.shown("u1@J6", in: shown), [])
    }

    func testTheCiphertextIsFoundInThePush() {
        XCTAssertEqual(PushNotice.carried(in: ["aps": [:], "nl": ["c": "abc"]]), "abc")
        XCTAssertNil(PushNotice.carried(in: ["aps": [:]]))
    }

    func testTheBannerNamesTheAccount() {
        let mail = PushNotice.newMail(states: ["u1": "J1"])
        let one = PushBanner(mail, account: "a", label: "Personal")
        XCTAssertEqual([one.title, one.body, one.thread], ["Personal", "New mail", "a"])
        let unknown = PushBanner(mail, account: nil, label: nil)
        XCTAssertEqual([unknown.title, unknown.body, unknown.thread], ["Neverlight Mail", "New mail", "new-mail"])
        XCTAssertEqual(
            PushBanner(.verification(id: "s1", code: "c"), account: "a", label: "Personal").body,
            "Notifications of new mail are on.")
    }
}

extension XCTestCase {
    /// Encrypt `plain` to `keys` as a mail server would (RFC 8291, one
    /// aes128gcm record): the other half of `WebPush.decrypt`.
    func pushed(_ plain: Data, to keys: PushKeys) throws -> String {
        let sender = P256.KeyAgreement.PrivateKey()
        let senderPublic = sender.publicKey.x963Representation
        let receiverPublic = keys.privateKey.publicKey.x963Representation
        let shared = try sender.sharedSecretFromKeyAgreement(with: keys.privateKey.publicKey)
        let ikm = shared.hkdfDerivedSymmetricKey(
            using: SHA256.self, salt: keys.authSecret,
            sharedInfo: Data("WebPush: info\0".utf8) + receiverPublic + senderPublic, outputByteCount: 32)
        let salt = Data((0..<16).map { _ in UInt8.random(in: 0...255) })
        let cek = HKDF<SHA256>.deriveKey(
            inputKeyMaterial: ikm, salt: salt, info: Data("Content-Encoding: aes128gcm\0".utf8),
            outputByteCount: 16)
        let nonce = HKDF<SHA256>.deriveKey(
            inputKeyMaterial: ikm, salt: salt, info: Data("Content-Encoding: nonce\0".utf8), outputByteCount: 12)
        let sealed = try AES.GCM.seal(
            plain + Data([2]), using: cek, nonce: AES.GCM.Nonce(data: nonce.withUnsafeBytes { Data($0) }))
        var header = salt
        header += Data([0, 0, 16, 0, UInt8(senderPublic.count)])
        header += senderPublic
        return Base64URL.encode(header + sealed.ciphertext + sealed.tag)
    }
}
