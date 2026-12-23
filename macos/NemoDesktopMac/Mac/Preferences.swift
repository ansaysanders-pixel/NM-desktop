import Foundation
import Security

/// Persistent user settings for the macOS app.
///
/// `allowControl` is a durable authorization: once enabled it applies to every
/// incoming viewer session and survives viewer disconnects, capture restarts and
/// app relaunches. The user never has to click it again after one remote session.
final class Preferences {
    static let shared = Preferences()
    private let defaults = UserDefaults.standard

    private enum Key {
        static let allowControl = "nm.mac.allowControl"
        static let accessCode = "nm.mac.accessCode"
        static let longCodeEnabled = "nm.mac.longCodeEnabled"
        static let receiveDir = "nm.mac.receiveDir"
        static let quality = "nm.mac.quality"
        static let theme = "nm.mac.theme"
        static let displayIndex = "nm.mac.displayIndex"
        static let manualConfirm = "nm.mac.manualConfirm"
        static let trustPaired = "nm.mac.trustPaired"
        static let clipboardSync = "nm.mac.clipboardSync"
        static let audioEnabled = "nm.mac.audioEnabled"
    }

    var allowControl: Bool {
        get { defaults.bool(forKey: Key.allowControl) }
        set { defaults.set(newValue, forKey: Key.allowControl) }
    }

    var accessCode: String {
        get {
            if let code = defaults.string(forKey: Key.accessCode), NativeCoreSupport.validCode(code) { return code }
            let fresh = NativeCoreSupport.randomCode()
            defaults.set(fresh, forKey: Key.accessCode)
            return fresh
        }
        set { defaults.set(newValue, forKey: Key.accessCode) }
    }

    var longCodeEnabled: Bool {
        get { defaults.bool(forKey: Key.longCodeEnabled) }
        set { defaults.set(newValue, forKey: Key.longCodeEnabled) }
    }

    var receiveDir: String {
        get {
            if let dir = defaults.string(forKey: Key.receiveDir), !dir.isEmpty { return dir }
            let fallback = FileManager.default.homeDirectoryForCurrentUser
                .appendingPathComponent("Downloads/NMDesktop", isDirectory: true).path
            try? FileManager.default.createDirectory(atPath: fallback, withIntermediateDirectories: true)
            defaults.set(fallback, forKey: Key.receiveDir)
            return fallback
        }
        set { defaults.set(newValue, forKey: Key.receiveDir) }
    }

    var quality: String {
        get { defaults.string(forKey: Key.quality) ?? "auto" }
        set { defaults.set(newValue, forKey: Key.quality) }
    }

    var theme: String {
        get { defaults.string(forKey: Key.theme) ?? "light" }
        set { defaults.set(newValue, forKey: Key.theme) }
    }

    var displayIndex: Int {
        get { max(0, defaults.integer(forKey: Key.displayIndex)) }
        set { defaults.set(max(0, newValue), forKey: Key.displayIndex) }
    }

    var manualConfirm: Bool {
        get { defaults.bool(forKey: Key.manualConfirm) }
        set { defaults.set(newValue, forKey: Key.manualConfirm) }
    }

    var trustPaired: Bool {
        get { defaults.bool(forKey: Key.trustPaired) }
        set { defaults.set(newValue, forKey: Key.trustPaired) }
    }

    var clipboardSync: Bool {
        get { defaults.object(forKey: Key.clipboardSync) as? Bool ?? true }
        set { defaults.set(newValue, forKey: Key.clipboardSync) }
    }

    var audioEnabled: Bool {
        get { defaults.bool(forKey: Key.audioEnabled) }
        set { defaults.set(newValue, forKey: Key.audioEnabled) }
    }
}

enum NativeCoreSupport {
    static func validCode(_ value: String) -> Bool {
        (6...32).contains(value.count) && value.utf8.allSatisfy { ($0 >= 65 && $0 <= 90) || ($0 >= 97 && $0 <= 122) || ($0 >= 48 && $0 <= 57) }
    }

    static func randomCode() -> String {
        let alphabet = Array("ABCDEFGHJKLMNPQRSTUVWXYZ23456789")
        var bytes = [UInt8](repeating: 0, count: 10)
        guard SecRandomCopyBytes(kSecRandomDefault, bytes.count, &bytes) == errSecSuccess else {
            return "NM20261234"
        }
        return String(bytes.map { alphabet[Int($0) % alphabet.count] })
    }
}
