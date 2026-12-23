import CryptoKit
import Foundation
import Security

/// The 10-digit number other devices can reconnect by. iOS has no hardware ID apps
/// may read, so it hashes the model, memory and a random secret that lives in the
/// keychain — which survives reinstalling the app, much like ANDROID_ID.
enum DeviceNumber {
    private static let account = "nm-desktop-install-v1"
    private static let scope = "NMdesk/device-number/macos/v1"

    static func read() -> String? {
        guard let secret = try? installSecret() else { return nil }
        var digest = SHA256()
        for (index, part) in [scope, modelIdentifier, String(ProcessInfo.processInfo.physicalMemory), secret].enumerated() {
            if index > 0 { digest.update(data: Data([0])) }
            digest.update(data: Data(part.utf8))
        }
        // The full digest as a big-endian integer modulo 9e9, as on Android.
        var remainder: UInt64 = 0
        for byte in Data(digest.finalize()) { remainder = (remainder << 8 | UInt64(byte)) % 9_000_000_000 }
        return String(format: "%010lld", Int64(1_000_000_000 + remainder))
    }

    private static func installSecret() throws -> String {
        if let stored = try Keychain.read(account: account), let text = String(data: stored, encoding: .utf8) { return text }
        var bytes = [UInt8](repeating: 0, count: 16)
        guard SecRandomCopyBytes(kSecRandomDefault, bytes.count, &bytes) == errSecSuccess else { throw SealedData.Failure() }
        let text = bytes.map { String(format: "%02x", $0) }.joined()
        try Keychain.write(Data(text.utf8), account: account)
        return text
    }

    /// Hardware model such as `iPhone16,1`.
    private static var modelIdentifier: String {
        var info = utsname()
        uname(&info)
        return withUnsafePointer(to: &info.machine) { pointer in
            pointer.withMemoryRebound(to: CChar.self, capacity: Int(_SYS_NAMELEN) + 1) { String(cString: $0) }
        }
    }
}
