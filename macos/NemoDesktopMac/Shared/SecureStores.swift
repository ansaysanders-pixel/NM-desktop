import CryptoKit
import Foundation
import Security

/// Password items of the device keychain. `ThisDeviceOnly` items never migrate to
/// another device, and `AfterFirstUnlock` keeps them readable while the app hosts
/// in the background.
enum Keychain {
    struct Failure: Error { let status: OSStatus }

    static let service = "com.nmdesktop.NemoDesktop.keys"
    private static let lock = NSLock()

    static func read(account: String) throws -> Data? {
        try lock.locked {
            var query = base(account: account)
            query[kSecReturnData as String] = true
            query[kSecMatchLimit as String] = kSecMatchLimitOne
            var item: CFTypeRef?
            let status = SecItemCopyMatching(query as CFDictionary, &item)
            if status == errSecItemNotFound { return nil }
            guard status == errSecSuccess else { throw Failure(status: status) }
            return item as? Data
        }
    }

    static func write(_ data: Data, account: String) throws {
        try lock.locked {
            let attributes: [String: Any] = [
                kSecValueData as String: data,
                kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
            ]
            let status = SecItemUpdate(base(account: account) as CFDictionary, attributes as CFDictionary)
            if status == errSecItemNotFound {
                var insertion = base(account: account)
                for (key, value) in attributes { insertion[key] = value }
                let added = SecItemAdd(insertion as CFDictionary, nil)
                guard added == errSecSuccess else { throw Failure(status: added) }
            } else if status != errSecSuccess {
                throw Failure(status: status)
            }
        }
    }

    private static func base(account: String) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
    }
}

/// AES-GCM keys kept in the keychain and the data sealed with them.
enum SealedData {
    struct Failure: Error {}

    private static let nonceLength = 12
    private static let tagLength = 16

    /// Seals to `01 || nonce (12) || ciphertext || tag (16)`, the layout the Android stores write.
    static func seal(_ plain: [UInt8], key: SymmetricKey) throws -> Data {
        let box = try AES.GCM.seal(Data(plain), using: key)
        guard let combined = box.combined else { throw Failure() }
        return Data([1]) + combined
    }

    static func open(_ blob: Data, key: SymmetricKey, expectedLength: Int) throws -> [UInt8] {
        let plain = [UInt8](try AES.GCM.open(box(blob), using: key))
        guard plain.count == expectedLength else { throw Failure() }
        return plain
    }

    /// Seals a code for one peer. The peer's device ID authenticates the blob, so a
    /// saved code cannot be moved to another entry — the role AAD plays on Android.
    static func seal(_ plain: [UInt8], key: SymmetricKey, binding: String) throws -> Data {
        let box = try AES.GCM.seal(Data(plain), using: key, authenticating: Data(binding.utf8))
        guard let combined = box.combined else { throw Failure() }
        return Data([1]) + combined
    }

    static func open(_ blob: Data, key: SymmetricKey, binding: String) throws -> [UInt8] {
        [UInt8](try AES.GCM.open(box(blob), using: key, authenticating: Data(binding.utf8)))
    }

    static func isValid(_ blob: Data?) -> Bool {
        guard let blob else { return false }
        return blob.count >= 1 + nonceLength + tagLength && blob.first == 1
    }

    /// Loads the AES-GCM key of `account`, creating it on first use.
    static func key(account: String) throws -> SymmetricKey {
        if let stored = try Keychain.read(account: account), stored.count == 32 {
            return SymmetricKey(data: stored)
        }
        let key = SymmetricKey(size: .bits256)
        try Keychain.write(key.withUnsafeBytes { Data($0) }, account: account)
        return key
    }

    private static func box(_ blob: Data) throws -> AES.GCM.SealedBox {
        guard isValid(blob), blob.count > 1 + nonceLength + tagLength else { throw Failure() }
        let nonce = blob.subdata(in: 1..<(1 + nonceLength))
        let body = blob.subdata(in: (1 + nonceLength)..<(blob.count - tagLength))
        let tag = blob.subdata(in: (blob.count - tagLength)..<blob.count)
        return try AES.GCM.SealedBox(nonce: AES.GCM.Nonce(data: nonce), ciphertext: body, tag: tag)
    }
}

/// This device's Iroh identity, sealed with a keychain key the way Android uses Android Keystore.
enum IdentityStore {
    private static let account = "nm-desktop-identity-v1"
    private static let lock = NSLock()
    private static var file: URL { AppFiles.supportDirectory.appendingPathComponent("identity-v1.bin") }

    /// The 32-byte secret key. A damaged file or a lost key fails closed rather than
    /// silently minting a second identity: peers would no longer recognize this device.
    static func loadOrCreate() throws -> [UInt8] {
        try lock.locked {
            let key = try SealedData.key(account: account)
            if FileManager.default.fileExists(atPath: file.path) {
                return try SealedData.open(try Data(contentsOf: file), key: key, expectedLength: 32)
            }
            var identity = [UInt8](repeating: 0, count: 32)
            guard SecRandomCopyBytes(kSecRandomDefault, identity.count, &identity) == errSecSuccess else { throw SealedData.Failure() }
            try SealedData.seal(identity, key: key).write(to: file, options: .atomic)
            return identity
        }
    }
}

/// The Argon2id credential of the long code: 16 salt bytes + 32 key bytes, or nothing.
enum LongCodeStore {
    private static let account = "nm-desktop-long-code-v1"
    private static let lock = NSLock()
    private static var file: URL { AppFiles.supportDirectory.appendingPathComponent("long-code-v1.bin") }

    static func exists() -> Bool { FileManager.default.fileExists(atPath: file.path) }

    /// Empty when no long code is configured.
    static func read() throws -> [UInt8] {
        try lock.locked {
            guard exists() else { return [] }
            let key = try SealedData.key(account: account)
            return try SealedData.open(try Data(contentsOf: file), key: key, expectedLength: 48)
        }
    }

    static func save(_ credential: [UInt8]) throws {
        precondition(credential.count == 48, "a long code credential is 48 bytes")
        try lock.locked {
            let key = try SealedData.key(account: account)
            try SealedData.seal(credential, key: key).write(to: file, options: .atomic)
        }
    }

    static func clear() throws {
        try lock.locked {
            do {
                try FileManager.default.removeItem(at: file)
            } catch let error as NSError where error.code == NSFileNoSuchFileError {
                return
            }
            if exists() { throw SealedData.Failure() }
        }
    }
}
