import Combine
import CryptoKit
import Foundation

/// One successfully connected partner, kept so the user can reconnect by device ID.
struct RecentEntry: Equatable, Identifiable {
    var peer: String
    var timeEpochMs: Int64
    var watch: Bool
    var number: String?
    var name: String?
    var ticket: String?
    var protectedCode: Data?

    var id: String { peer }
    var hasRememberedCode: Bool { SealedData.isValid(protectedCode) }

    func displayName(_ s: Strings) -> String {
        if let name, !name.trimmingCharacters(in: .whitespaces).isEmpty { return name }
        return s.recentDeviceFallback(String(peer.prefix(12)))
    }

    func formattedNumber(_ s: Strings) -> String {
        if let number { return number.count == 10 ? Self.formattedDeviceId(number) : number }
        return s.recentNoNumber
    }

    var formattedTime: String {
        RecentConnectionsStore.timeFormatter.string(from: Date(timeIntervalSince1970: Double(timeEpochMs) / 1000))
    }

    /// `123 456 7890`
    static func formattedDeviceId(_ raw: String) -> String {
        raw.count == 10 ? "\(raw.prefix(3)) \(raw.dropFirst(3).prefix(3)) \(raw.dropFirst(6))" : raw
    }
}

/// The last twelve partners, in the same `peer|time|watch|number|name|ticket|code`
/// line format Android writes, so the list reads the same on both platforms.
final class RecentConnectionsStore: ObservableObject {
    static let shared = RecentConnectionsStore()
    static let limit = 12

    @Published private(set) var entries: [RecentEntry] = []

    private let lock = NSRecursiveLock()
    private var loaded = false
    private var list: [RecentEntry] = []
    private static let keyAccount = "nm-desktop-partner-long-v1"
    private static let filename = "recent-connections-v1.txt"
    private static let timeFormatter: DateFormatter = {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "MM-dd HH:mm"
        return formatter
    }()

    private var file: URL { AppFiles.supportDirectory.appendingPathComponent(Self.filename) }

    static func validPeer(_ value: String?) -> Bool { value.map(Format.peer) ?? false }
    static func validNumber(_ value: String?) -> Bool { value.map(Format.number) ?? false }
    static func validTicket(_ value: String?) -> Bool {
        guard let value, (1...8192).contains(value.count) else { return false }
        return value.utf8.allSatisfy { Format.isDigit($0) || Format.isAsciiLetter($0) }
    }

    func ensureLoaded() {
        let initial: [RecentEntry] = lock.locked {
            guard !loaded else { return [] }
            loaded = true
            guard let bytes = try? Data(contentsOf: file), bytes.count <= 128 * 1024 else { return [] }
            var result: [RecentEntry] = []
            for line in String(decoding: bytes, as: UTF8.self).split(whereSeparator: \.isNewline) {
                if result.count >= Self.limit { break }
                let fields = line.split(separator: "|", omittingEmptySubsequences: false).map(String.init)
                guard fields.count == 7 else { continue }
                let peer = fields[0]
                guard Self.validPeer(peer), !result.contains(where: { $0.peer == peer }) else { continue }
                guard let time = Int64(fields[1]) else { continue }
                let name = Data(base64Encoded: fields[4])
                    .flatMap { String(data: $0, encoding: .utf8) }
                    .flatMap { Format.name($0) ? $0 : nil }
                let code = fields[6].isEmpty || fields[6].count > 2048 ? nil : Data(base64Encoded: fields[6])
                result.append(RecentEntry(
                    peer: peer,
                    timeEpochMs: time,
                    watch: fields[2] == "1",
                    number: Self.validNumber(fields[3]) ? fields[3] : nil,
                    name: name,
                    ticket: Self.validTicket(fields[5]) ? fields[5] : nil,
                    protectedCode: code))
            }
            list = result
            return result
        }
        if !initial.isEmpty { onMain { self.entries = initial } }
    }

    func find(_ peer: String) -> RecentEntry? {
        ensureLoaded()
        return lock.locked { list.first { $0.peer == peer } }
    }

    /// The entry for a 10-digit device ID; `ambiguous` when more than one peer reported it.
    func findByNumber(_ rawNumber: String) -> (entry: RecentEntry?, ambiguous: Bool) {
        ensureLoaded()
        let matches = lock.locked { list.filter { $0.number == rawNumber && $0.ticket != nil } }
        return (matches.first, matches.count > 1)
    }

    private static func binding(_ peer: String) -> String { "NMDesktop partner v1 \(peer)" }

    private func protectCode(_ code: String, peer: String) -> Data? {
        guard let key = try? SealedData.key(account: Self.keyAccount) else { return nil }
        return try? SealedData.seal([UInt8](code.utf8), key: key, binding: Self.binding(peer))
    }

    func readCode(_ entry: RecentEntry?) -> String? {
        guard let entry, SealedData.isValid(entry.protectedCode) else { return nil }
        guard let key = try? SealedData.key(account: Self.keyAccount),
              let plain = try? SealedData.open(entry.protectedCode!, key: key, binding: Self.binding(entry.peer)) else { return nil }
        let text = String(decoding: plain, as: UTF8.self)
        return Format.alnum(text, min: 8, max: 32) ? text : nil
    }

    /// Moves `peer` to the top and updates its record. False when the list could not
    /// be saved, or when a new long code could not be protected.
    @discardableResult
    func record(peer: String, ticket: String, number: String?, name: String?, watchOnly: Bool, newLongCode: String?) -> Bool {
        let saved: Bool = lock.locked {
            ensureLoaded()
            guard Self.validPeer(peer), Self.validTicket(ticket) else { return false }
            var current = list
            let previous = current.first { $0.peer == peer }
            current.removeAll { $0.peer == peer }

            var protectedOk = true
            let protected: Data?
            if let newLongCode {
                protected = protectCode(newLongCode, peer: peer)
                if protected == nil { protectedOk = false }
            } else {
                protected = previous?.protectedCode
            }
            current.insert(RecentEntry(
                peer: peer,
                timeEpochMs: Int64(Date().timeIntervalSince1970 * 1000),
                watch: watchOnly,
                number: number.flatMap { Self.validNumber($0) ? $0 : nil } ?? previous?.number,
                name: name.flatMap { Format.name($0) ? $0 : nil } ?? previous?.name,
                ticket: ticket,
                protectedCode: protected), at: 0)
            while current.count > Self.limit { current.removeLast() }
            guard write(current) else { return false }
            list = current
            return protectedOk
        }
        publish()
        return saved
    }

    @discardableResult
    func forgetCode(peer: String) -> Bool {
        let forgotten: Bool = lock.locked {
            ensureLoaded()
            guard let index = list.firstIndex(where: { $0.peer == peer }) else { return false }
            list[index].protectedCode = nil
            guard write(list) else { return false }
            return true
        }
        publish()
        return forgotten
    }

    private func publish() {
        let snapshot = lock.locked { list }
        onMain { self.entries = snapshot }
    }

    private func write(_ entries: [RecentEntry]) -> Bool {
        var text = ""
        for entry in entries {
            let name = Data((entry.name ?? "").utf8).base64EncodedString()
            let code = entry.protectedCode?.base64EncodedString() ?? ""
            text += "\(entry.peer)|\(entry.timeEpochMs)|\(entry.watch ? 1 : 0)|\(entry.number ?? "")|\(name)|\(entry.ticket ?? "")|\(code)\n"
        }
        return (try? Data(text.utf8).write(to: file, options: .atomic)) != nil
    }
}
