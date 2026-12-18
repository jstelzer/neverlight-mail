import CryptoKit
import XCTest

@testable import NeverlightMail

/// What the notification extension does with a push (#311): decrypt it, read
/// the notice, write the banner.
final class PushNoticeTests: XCTestCase {
    /// Encrypt `plain` to `keys` as a mail server would (RFC 8291, one
    /// aes128gcm record): the other half of `WebPush.decrypt`.
    private func encrypt(_ plain: Data, to keys: PushKeys) throws -> String {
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

    private func json(_ text: String) -> Data { Data(text.utf8) }

    func testNewMailIsReadFromTheCiphertext() throws {
        let keys = PushKeys.generate()
        let carried = try encrypt(
            json(#"{"@type":"StateChange","changed":{"u2":{"EmailDelivery":"J9"},"u1":{"EmailDelivery":"J8"}}}"#),
            to: keys)
        XCTAssertEqual(PushNotice(carried: carried, keys: keys), .newMail(accounts: ["u1", "u2"]))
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

    func testTheCiphertextIsFoundInThePush() {
        XCTAssertEqual(PushNotice.carried(in: ["aps": [:], "nl": ["c": "abc"]]), "abc")
        XCTAssertNil(PushNotice.carried(in: ["aps": [:]]))
    }

    func testTheBannerNamesTheAccount() {
        let names = ["u1": "Personal", "u2": "Work"]
        let one = PushBanner(.newMail(accounts: ["u1"]), names: names)
        XCTAssertEqual([one.title, one.body, one.thread], ["Personal", "New mail", "u1"])
        XCTAssertEqual(PushBanner(.newMail(accounts: ["u1", "u2"]), names: names).title, "Personal, Work")
        XCTAssertEqual(PushBanner(.newMail(accounts: ["u9"]), names: names).title, "Neverlight Mail")
        XCTAssertEqual(
            PushBanner(.verification(id: "s1", code: "c"), names: names).body, "Notifications of new mail are on.")
    }
}
