// Decrypts a Web Push message (RFC 8291, aes128gcm as in RFC 8188): what the mail server sealed
// for this device, carried unread through UwUPush Relay and Apple's push service.

import Foundation
#if canImport(CryptoKit)
import CryptoKit
#else
import Crypto
#endif

enum WebPushError: Error {
    case malformed
}

enum WebPush {
    /// `body`: the whole message. `privateKey`: the device's P-256 key, 32 raw bytes.
    /// `auth`: the 16-byte authentication secret the server was given.
    static func decrypt(_ body: Data, privateKey: Data, auth: Data) throws -> Data {
        let bytes = [UInt8](body)
        // salt (16) | record size (4) | key id length (1) | key id = sender's public key (65)
        guard bytes.count > 21 + 65 + 16, bytes[20] == 65 else { throw WebPushError.malformed }
        let salt = Data(bytes[0..<16])
        let recordSize = bytes[16..<20].reduce(0) { $0 << 8 | Int($1) }
        let senderKey = Data(bytes[21..<86])
        let sealed = Data(bytes[86...])
        // One record: what a mail server sends (at most 4096 bytes) always fits in one.
        guard sealed.count <= recordSize else { throw WebPushError.malformed }

        let key = try P256.KeyAgreement.PrivateKey(rawRepresentation: privateKey)
        let sender = try P256.KeyAgreement.PublicKey(x963Representation: senderKey)
        let shared = try key.sharedSecretFromKeyAgreement(with: sender)
        var info = Data("WebPush: info".utf8)
        info.append(0)
        info.append(key.publicKey.x963Representation)
        info.append(senderKey)
        let ikm = shared.hkdfDerivedSymmetricKey(
            using: SHA256.self, salt: auth, sharedInfo: info, outputByteCount: 32)
        let cek = HKDF<SHA256>.deriveKey(
            inputKeyMaterial: ikm, salt: salt,
            info: Data("Content-Encoding: aes128gcm\u{0}".utf8), outputByteCount: 16)
        let nonce = HKDF<SHA256>.deriveKey(
            inputKeyMaterial: ikm, salt: salt,
            info: Data("Content-Encoding: nonce\u{0}".utf8), outputByteCount: 12
        ).withUnsafeBytes { Data($0) }

        let box = try AES.GCM.SealedBox(
            nonce: AES.GCM.Nonce(data: nonce),
            ciphertext: Data(sealed.dropLast(16)),
            tag: Data(sealed.suffix(16)))
        var plain = try AES.GCM.open(box, using: cek)
        // Padding: the last record ends in 0x02, then zeros.
        while plain.last == 0 { plain.removeLast() }
        guard plain.last == 2 else { throw WebPushError.malformed }
        plain.removeLast()
        return plain
    }
}

extension Data {
    init?(base64url text: String) {
        var text = text.replacingOccurrences(of: "-", with: "+").replacingOccurrences(of: "_", with: "/")
        while text.count % 4 != 0 { text += "=" }
        self.init(base64Encoded: text)
    }
}
