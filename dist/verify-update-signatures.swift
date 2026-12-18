// Check a release's update feed the way the app will (Sparkle), with only the
// public key: the key the app ships (its SUPublicEDKey), never the private one.
//
//   swift dist/verify-update-signatures.swift PUBLIC_KEY APPCAST DMG
//
// - The feed's own signature: Sparkle signs every byte before the last
//   "<!-- sparkle-signatures:\n" block, and that block's length must be their
//   count (Sparkle's SPUExtractAppcastContent and SUAppcastDriver).
// - The DMG's: the enclosure whose url ends in the DMG's name carries an
//   Ed25519 signature of the whole file and its length.
// Exits 1 with the reason on the first failure. Run by verify-artifacts.sh.
import CryptoKit
import Foundation

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data("verify-update-signatures: \(message)\n".utf8))
    exit(1)
}

let args = CommandLine.arguments
guard args.count == 4 else { fail("usage: verify-update-signatures.swift PUBLIC_KEY APPCAST DMG") }
guard let keyData = Data(base64Encoded: args[1]),
    let key = try? Curve25519.Signing.PublicKey(rawRepresentation: keyData)
else { fail("the public key isn't a base64 Ed25519 key") }

func verify(_ signature: String, of data: Data, what: String) {
    guard let sig = Data(base64Encoded: signature) else { fail("\(what): the signature isn't base64") }
    guard key.isValidSignature(sig, for: data) else { fail("\(what): the signature doesn't verify with the app's key") }
}

// The feed.
guard let feed = FileManager.default.contents(atPath: args[2]) else { fail("can't read \(args[2])") }
let prefix = Data("<!-- sparkle-signatures:\n".utf8)
guard let start = feed.range(of: prefix, options: .backwards) else { fail("appcast.xml isn't signed") }
guard let end = feed.range(of: Data("-->".utf8), in: start.upperBound..<feed.endIndex) else {
    fail("appcast.xml's signature block isn't closed")
}
let content = feed.subdata(in: feed.startIndex..<start.lowerBound)
guard let block = String(data: feed.subdata(in: start.upperBound..<end.lowerBound), encoding: .utf8) else {
    fail("appcast.xml's signature block isn't UTF-8")
}
var feedSignature: String?
var feedLength: Int?
for line in block.split(separator: "\n") {
    let text = line.trimmingCharacters(in: .whitespaces)
    if text.hasPrefix("edSignature:") {
        feedSignature = String(text.dropFirst("edSignature:".count)).trimmingCharacters(in: .whitespaces)
    } else if text.hasPrefix("length:") {
        feedLength = Int(text.dropFirst("length:".count).trimmingCharacters(in: .whitespaces))
    }
}
guard let feedSignature else { fail("appcast.xml's signature block has no edSignature") }
guard feedLength == content.count else {
    let signed = feedLength.map(String.init) ?? "missing"
    fail("appcast.xml's signed length is \(signed), its content is \(content.count) bytes")
}
verify(feedSignature, of: content, what: "appcast.xml")

// The DMG, from the enclosure that offers it.
let dmgPath = args[3]
let dmgName = (dmgPath as NSString).lastPathComponent
guard let dmg = FileManager.default.contents(atPath: dmgPath) else { fail("can't read \(dmgPath)") }
guard let xml = try? XMLDocument(data: content),
    let enclosures = try? xml.nodes(forXPath: "//item/enclosure") as? [XMLElement]
else { fail("appcast.xml doesn't parse") }
guard
    let enclosure = enclosures.first(where: {
        $0.attribute(forName: "url")?.stringValue?.hasSuffix("/\(dmgName)") == true
    })
else { fail("appcast.xml has no enclosure for \(dmgName)") }
guard let dmgSignature = enclosure.attribute(forName: "sparkle:edSignature")?.stringValue else {
    fail("the enclosure for \(dmgName) has no sparkle:edSignature")
}
guard enclosure.attribute(forName: "length")?.stringValue == String(dmg.count) else {
    fail("the enclosure's length isn't the DMG's (\(dmg.count) bytes)")
}
verify(dmgSignature, of: dmg, what: dmgName)
print("appcast.xml and \(dmgName) verify with the app's update key")
