import Combine
import Foundation

struct ReceiveConfig: Equatable {
    var enabled = false
    /// Security-scoped bookmark of a folder the user chose, nil for the built-in Downloads folder.
    var bookmark: Data?
    /// Name of the chosen folder, shown in Settings.
    var folderName: String?

    /// Text shown in Settings, in the language of `s`.
    func label(_ s: Strings) -> String {
        guard enabled else { return s.filesReceiveOff }
        return folderName.map(s.filesCustomPrefix) ?? s.filesDownloadsLabel
    }
}

/// A file opened for sending; the network core takes ownership of `fd`.
struct PreparedSendFile {
    let fd: Int32
    let name: String
    let size: Int64
}

/// Where a received file ended up.
enum SavedLocation: Equatable {
    /// The folder the user chose.
    case custom
    /// `Downloads/NMDesktop` in the Files app.
    case downloads
    /// Still in the app's private area, because both moves failed.
    case app

    /// The note the host status shows for `name`.
    func note(_ name: String, _ s: Strings) -> String {
        switch self {
        case .custom: return s.filesSavedToCustom(name)
        case .downloads: return s.filesSavedToDownloads(name)
        case .app: return s.filesSavedToApp(name)
        }
    }
}

struct ReceivedFile: Equatable {
    var name: String
    var location: SavedLocation
}

enum FileTransferError: Error {
    case tooLarge, nameTooLong, unreadable
}

/// Receive folder setting and the staging/export flow. Files are written to a private
/// staging folder after the SHA-256 check, then exported; an existing file is never overwritten.
final class FileTransferStore: ObservableObject {
    static let shared = FileTransferStore()
    static let maxFileBytes: Int64 = 1024 * 1024 * 1024

    @Published private(set) var config: ReceiveConfig

    private let lock = NSRecursiveLock()
    private let defaults = UserDefaults(suiteName: "nm_desktop_prefs_v1") ?? .standard
    private var current: ReceiveConfig
    private var loaded = false

    private enum Key {
        static let enabled = "receive_enabled"
        static let bookmark = "receive_bookmark"
        static let label = "receive_label"
    }

    private init() {
        current = ReceiveConfig()
        config = current
        purgeStaging()
    }

    func ensureLoaded() {
        let snapshot = lock.locked { () -> ReceiveConfig in
            guard !self.loaded else { return self.current }
            self.loaded = true
            if self.defaults.bool(forKey: Key.enabled) {
                let bookmark = self.defaults.data(forKey: Key.bookmark)
                self.current = ReceiveConfig(enabled: true, bookmark: bookmark,
                                             folderName: bookmark == nil ? nil : self.defaults.string(forKey: Key.label))
            }
            return self.current
        }
        publish(snapshot)
    }

    /// Folder the network core writes verified files into, or empty to refuse incoming files.
    func activeNativeReceiveDir() -> String {
        ensureLoaded()
        return lock.locked { current.enabled ? AppFiles.stagingDirectory.path : "" }
    }

    func enableSystemDownloads() {
        let snapshot = lock.locked { () -> ReceiveConfig in
            ensureLoaded()
            defaults.set(true, forKey: Key.enabled)
            defaults.removeObject(forKey: Key.bookmark)
            defaults.removeObject(forKey: Key.label)
            current = ReceiveConfig(enabled: true, bookmark: nil, folderName: nil)
            return current
        }
        publish(snapshot)
    }

    /// `url` is a folder the document picker granted access to; the bookmark keeps that grant.
    func enableCustomFolder(_ url: URL) -> Bool {
        let granted = url.startAccessingSecurityScopedResource()
        let bookmark = try? url.bookmarkData(options: [], includingResourceValuesForKeys: nil, relativeTo: nil)
        if granted { url.stopAccessingSecurityScopedResource() }
        guard let bookmark else { return false }
        let name = url.lastPathComponent
        let snapshot = lock.locked { () -> ReceiveConfig in
            ensureLoaded()
            defaults.set(true, forKey: Key.enabled)
            defaults.set(bookmark, forKey: Key.bookmark)
            defaults.set(name, forKey: Key.label)
            current = ReceiveConfig(enabled: true, bookmark: bookmark, folderName: name)
            return current
        }
        publish(snapshot)
        return true
    }

    func disableReceive() {
        let snapshot = lock.locked { () -> ReceiveConfig in
            ensureLoaded()
            defaults.set(false, forKey: Key.enabled)
            defaults.removeObject(forKey: Key.bookmark)
            defaults.removeObject(forKey: Key.label)
            current = ReceiveConfig()
            return current
        }
        publish(snapshot)
    }

    private func publish(_ snapshot: ReceiveConfig) {
        onMain { self.config = snapshot }
    }

    private static func resolve(_ bookmark: Data) -> URL? {
        var stale = false
        return try? URL(resolvingBookmarkData: bookmark, options: [], relativeTo: nil, bookmarkDataIsStale: &stale)
    }

    /// Moves a verified file out of staging into the user's folder.
    func exportReceivedFile(_ fileName: String) -> ReceivedFile {
        let staged = AppFiles.stagingDirectory.appendingPathComponent(fileName)
        guard FileManager.default.fileExists(atPath: staged.path) else {
            return ReceivedFile(name: fileName, location: .app)
        }
        let state = lock.locked { current }

        if let bookmark = state.bookmark, let folder = Self.resolve(bookmark) {
            let granted = folder.startAccessingSecurityScopedResource()
            defer { if granted { folder.stopAccessingSecurityScopedResource() } }
            if let saved = Self.move(staged, into: folder) {
                return ReceivedFile(name: saved.lastPathComponent, location: .custom)
            }
        }
        if let saved = Self.move(staged, into: AppFiles.downloadsDirectory) {
            return ReceivedFile(name: saved.lastPathComponent, location: .downloads)
        }
        return ReceivedFile(name: fileName, location: .app)
    }

    /// Deletes leftovers of transfers interrupted before they could be exported: a stale
    /// file in staging would make the core reject a later file of the same name.
    func purgeStaging() {
        let directory = AppFiles.stagingDirectory
        guard let items = try? FileManager.default.contentsOfDirectory(at: directory, includingPropertiesForKeys: nil) else { return }
        for item in items { try? FileManager.default.removeItem(at: item) }
    }

    /// Renames on collision (`report.pdf`, `report (1).pdf`, …) instead of overwriting.
    private static func move(_ source: URL, into folder: URL) -> URL? {
        let base = source.deletingPathExtension().lastPathComponent
        let ext = source.pathExtension
        for attempt in 0...9999 {
            let name = attempt == 0 ? source.lastPathComponent : "\(base) (\(attempt))" + (ext.isEmpty ? "" : ".\(ext)")
            let destination = folder.appendingPathComponent(name)
            if !FileManager.default.fileExists(atPath: destination.path),
               (try? FileManager.default.moveItem(at: source, to: destination)) != nil {
                return destination
            }
        }
        return nil
    }

    /// Opens the picked file for the core. Call while holding access to a security-scoped URL.
    func prepareSendFile(url: URL) throws -> PreparedSendFile {
        let name = Self.sanitizeFileName(url.lastPathComponent)
        guard !name.isEmpty, name.utf8.count <= 240 else { throw FileTransferError.nameTooLong }
        let fd = open(url.path, O_RDONLY)
        guard fd >= 0 else { throw FileTransferError.unreadable }
        var info = stat()
        guard fstat(fd, &info) == 0, (info.st_mode & S_IFMT) == S_IFREG else {
            close(fd)
            throw FileTransferError.unreadable
        }
        let size = Int64(info.st_size)
        guard size >= 0, size <= Self.maxFileBytes else {
            close(fd)
            throw FileTransferError.tooLarge
        }
        return PreparedSendFile(fd: fd, name: name, size: size)
    }

    /// Same rules as Android: path separators, reserved characters and control
    /// characters become underscores, whitespace becomes a plain space.
    static func sanitizeFileName(_ raw: String) -> String {
        func trim(_ text: String) -> String {
            var result = text.trimmingCharacters(in: .whitespacesAndNewlines)
            while result.hasPrefix(".") { result.removeFirst() }
            while result.hasSuffix(".") || result.hasSuffix(" ") { result.removeLast() }
            return result
        }
        let reserved: Set<UInt32> = Set("/\\:*?\"<>|".unicodeScalars.map(\.value))
        var cleaned = ""
        for scalar in trim(raw).unicodeScalars {
            if CharacterSet.controlCharacters.contains(scalar) || reserved.contains(scalar.value) {
                cleaned.unicodeScalars.append("_")
            } else if CharacterSet.whitespacesAndNewlines.contains(scalar) {
                cleaned.unicodeScalars.append(" ")
            } else {
                cleaned.unicodeScalars.append(scalar)
            }
        }
        let result = trim(cleaned)
        return result.isEmpty ? "transfer.bin" : result
    }
}
