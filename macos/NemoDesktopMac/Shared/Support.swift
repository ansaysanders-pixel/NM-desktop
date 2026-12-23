import Foundation

/// Runs `body` on the main thread, immediately when already there.
func onMain(_ body: @escaping () -> Void) {
    if Thread.isMainThread { body() } else { DispatchQueue.main.async(execute: body) }
}

extension NSLocking {
    func locked<T>(_ body: () throws -> T) rethrows -> T {
        lock()
        defer { unlock() }
        return try body()
    }
}

/// The format rules Android enforces with regular expressions, written out by hand.
enum Format {
    static func isDigit(_ byte: UInt8) -> Bool { byte >= 0x30 && byte <= 0x39 }

    static func isAsciiLetter(_ byte: UInt8) -> Bool {
        (byte >= 0x41 && byte <= 0x5A) || (byte >= 0x61 && byte <= 0x7A)
    }

    /// `^[A-Za-z0-9]{min,max}$`
    static func alnum(_ text: String, min minimum: Int, max maximum: Int) -> Bool {
        (minimum...maximum).contains(text.count)
            && text.utf8.allSatisfy { isDigit($0) || isAsciiLetter($0) }
    }

    /// `^[0-9a-f]{64}$`
    static func peer(_ text: String) -> Bool {
        text.count == 64 && text.utf8.allSatisfy { isDigit($0) || ($0 >= 0x61 && $0 <= 0x66) }
    }

    /// `^[1-9][0-9]{6,9}$`
    static func number(_ text: String) -> Bool {
        guard (7...10).contains(text.count), let first = text.utf8.first, first >= 0x31, first <= 0x39 else { return false }
        return text.utf8.allSatisfy(isDigit)
    }

    /// `^\d+(?:\.\d+)? ms$`
    static func latency(_ text: String) -> Bool {
        guard text.hasSuffix(" ms") else { return false }
        let parts = text.dropLast(3).split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count <= 2 else { return false }
        return !parts.isEmpty && parts.allSatisfy { !$0.isEmpty && $0.utf8.allSatisfy(isDigit) }
    }

    /// Device names may carry any text except control characters, up to 255 bytes.
    static func name(_ text: String?) -> Bool {
        guard let text, !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, text.utf8.count <= 255 else { return false }
        return text.unicodeScalars.allSatisfy { !CharacterSet.controlCharacters.contains($0) }
    }
}

/// Folders of the app sandbox that hold keys, history and received files.
enum AppFiles {
    /// `Library/Application Support/NemoDesktop`. Holds this device's identity, so it never syncs to a backup.
    static let supportDirectory: URL = {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        let directory = base.appendingPathComponent("NemoDesktop", isDirectory: true)
        try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        var excluded = directory
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? excluded.setResourceValues(values)
        return directory
    }()

    /// `Documents/Downloads/NMDesktop`, visible in the Files app under "On My iPhone".
    static var downloadsDirectory: URL {
        let directory = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("Downloads", isDirectory: true)
            .appendingPathComponent("NMDesktop", isDirectory: true)
        try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        return directory
    }

    /// `Library/Application Support/NemoDesktop/Incoming`. Files land here after the
    /// integrity check and are exported from here; being outside `Documents`, the
    /// staging never shows up in the Files app.
    static var stagingDirectory: URL {
        let directory = supportDirectory.appendingPathComponent("Incoming", isDirectory: true)
        try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        return directory
    }
}
