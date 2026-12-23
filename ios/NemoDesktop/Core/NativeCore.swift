import Foundation
import NMCore

/// Failures of the network core, with what the core reported.
enum CoreError: Error {
    /// The partner did not accept the code.
    case authRejected
    /// Any other failure of a call.
    case failed(String)
    /// The view session ended and cannot be resumed from this end.
    case sessionEnded(String)
}

/// What the host reported when the view session opened.
struct OpenedView: Equatable {
    var width: Int
    var height: Int
    var allowsInput: Bool
    var peer: String
    var number: String?
    var name: String?
}

/// Swift face of the Rust core (`core-net/src/ios.rs`, header `NMCore.h`).
/// One function per C entry point. Calls that talk to the network block for up
/// to 30 seconds and belong on a background queue, as they do on Android.
enum NativeCore {
    // MARK: - Marshalling

    /// `ok:...` yields the rest, `AUTH_REJECTED` becomes `authRejected`,
    /// anything else `failed` with the message after `err:`.
    private static func unwrap(_ raw: UnsafeMutablePointer<CChar>?) throws -> String {
        guard let raw else { throw CoreError.failed("network core returned nothing") }
        let text = String(cString: raw)
        nm_core_string_free(raw)
        if text.hasPrefix("ok:") { return String(text.dropFirst(3)) }
        if text.contains("AUTH_REJECTED") { throw CoreError.authRejected }
        throw CoreError.failed(text.hasPrefix("err:") ? String(text.dropFirst(4)) : text)
    }

    private static func takeString(_ raw: UnsafeMutablePointer<CChar>?) -> String? {
        guard let raw else { return nil }
        let text = String(cString: raw)
        nm_core_string_free(raw)
        return text
    }

    private static func takeBytes(_ buffer: UnsafeMutablePointer<nm_buffer>?) -> Data? {
        guard let buffer else { return nil }
        let length = Int(buffer.pointee.len)
        var bytes = Data()
        if let pointer = buffer.pointee.ptr, length > 0 {
            bytes = Data(bytes: pointer, count: length)
        }
        nm_core_buffer_free(buffer)
        return bytes
    }

    /// Runs `body` with NUL-terminated copies of `values`; the copies are freed afterwards.
    private static func withCStrings<R>(_ values: [String], _ body: ([UnsafeMutablePointer<CChar>]) throws -> R) throws -> R {
        var copies: [UnsafeMutablePointer<CChar>] = []
        for value in values {
            guard let copy = strdup(value) else {
                copies.forEach { free($0) }
                throw CoreError.failed("out of memory")
            }
            copies.append(copy)
        }
        defer { copies.forEach { free($0) } }
        return try body(copies)
    }

    // MARK: - Endpoint

    /// Device ID of the node a ticket points at, without connecting to it.
    static func ticketPeer(_ ticket: String) throws -> String {
        try ticket.withCString { try unwrap(nm_core_ticket_peer($0)) }
    }

    /// Argon2id credential of a long code: 16 salt bytes + 32 key bytes, nil for an invalid code.
    static func deriveLong(_ code: String) -> [UInt8]? {
        var credential: [UInt8]?
        code.withCString { pointer in
            if let bytes = takeBytes(nm_core_derive_long(pointer)) { credential = [UInt8](bytes) }
        }
        return credential
    }

    /// Starts the endpoint and returns its connection ticket.
    /// `identity` is 32 bytes; an empty `longCode` means no long code is configured.
    static func start(identity: [UInt8], code: String, longCode: [UInt8], deviceId: String,
                      deviceName: String, receiveDir: String) throws -> String {
        precondition(identity.count == 32, "an identity key is 32 bytes")
        precondition(longCode.isEmpty || longCode.count == 48, "a long code credential is 48 bytes")
        return try withCStrings([code, deviceId, deviceName, receiveDir]) { text in
            try identity.withUnsafeBufferPointer { identityBytes in
                try longCode.withUnsafeBufferPointer { longBytes in
                    try unwrap(nm_core_start(identityBytes.baseAddress, identity.count, text[0],
                                             longBytes.baseAddress, longCode.count, text[1], text[2], text[3]))
                }
            }
        }
    }

    /// Swaps the receive folder of a running endpoint; empty disables reception.
    static func setReceiveDir(_ receiveDir: String) -> Bool {
        receiveDir.withCString { nm_core_set_receive_dir($0) }
    }

    /// Next host event, or nil when none is queued.
    static func pollHostEvent() -> String? { takeString(nm_core_poll_host_event()) }

    /// Round trip of an authenticated PING/PONG exchange, e.g. `12.3 ms`.
    static func ping(ticket: String, code: String, longCode: Bool) throws -> String {
        try withCStrings([ticket, code]) { text in
            try unwrap(nm_core_ping(text[0], text[1], longCode))
        }
    }

    /// Sends one already opened file. The core closes `fd`, whatever the outcome.
    static func sendFileFd(ticket: String, code: String, longCode: Bool, fd: Int32,
                           fileName: String, fileSize: Int64) throws -> String {
        do {
            return try withCStrings([ticket, code, fileName]) { text in
                try unwrap(nm_core_send_file_fd(text[0], text[1], longCode, fd, text[2], fileSize))
            }
        } catch {
            close(fd)
            throw error
        }
    }

    /// Stops the endpoint and closes any open viewer session.
    static func stop() throws -> String { try unwrap(nm_core_stop()) }

    // MARK: - Viewer

    static func openView(ticket: String, code: String, longCode: Bool) throws -> OpenedView {
        let result = try withCStrings([ticket, code]) { text in
            try unwrap(nm_core_open_view(text[0], text[1], longCode))
        }
        // `width:height:allowsInput:peer:number:name`; only the first five colons separate.
        let parts = result.split(separator: ":", maxSplits: 5, omittingEmptySubsequences: false).map(String.init)
        guard parts.count >= 3, let width = Int(parts[0]), let height = Int(parts[1]),
              (1...4096).contains(width), (1...4096).contains(height), width * height <= 3840 * 2160 else {
            throw CoreError.failed("invalid view session header")
        }
        return OpenedView(
            width: width,
            height: height,
            allowsInput: parts[2] == "1",
            peer: parts.count > 3 && Format.peer(parts[3]) ? parts[3] : "",
            number: parts.count > 4 && parts[4] != "0" && Format.number(parts[4]) ? parts[4] : nil,
            name: parts.count > 5 && !parts[5].trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? parts[5] : nil)
    }

    /// Re-establishes the view session after the connection dropped.
    static func reconnectView() throws -> String { try unwrap(nm_core_reconnect_view()) }

    /// Waits briefly for the next decodable frame: `pts_us (8) | keyframe (1) | Annex B bytes`.
    /// Nil means nothing is decodable yet; `sessionEnded` ends the session.
    static func nextFrame() throws -> Data? {
        var error: UnsafeMutablePointer<CChar>?
        guard let buffer = nm_core_next_frame(&error) else {
            if let error {
                defer { nm_core_string_free(error) }
                throw CoreError.sessionEnded(String(cString: error))
            }
            return nil
        }
        guard let bytes = takeBytes(buffer), bytes.count > 9 else { return nil }
        return bytes
    }

    static func requestKeyframe() throws -> String { try unwrap(nm_core_request_keyframe()) }

    /// Closes the view session.
    static func closeView() throws -> String { try unwrap(nm_core_close_view()) }

    /// Selected path of the open session, e.g. `NMV2 P2P RTT 12 ms`; nil without a path.
    static func pathInfo() -> String? {
        (try? unwrap(nm_core_path_info())).flatMap { $0.contains("RTT") ? $0 : nil }
    }

    // MARK: - Remote input

    /// action: 0 move, 1 left down, 2 left up, 3 right down, 4 right up, 5 middle down, 6 middle up.
    static func mouse(x: Int, y: Int, action: Int) -> Bool { nm_core_mouse(Int32(x), Int32(y), Int32(action)) }

    static func wheel(x: Int, y: Int, delta: Int) -> Bool { nm_core_wheel(Int32(x), Int32(y), Int32(delta)) }

    /// `scan` is a PS/2 set 1 scan code (1...255).
    static func key(scan: Int, extended: Bool, down: Bool) -> Bool { nm_core_key(Int32(scan), extended, down) }

    /// UTF-8 text for the remote IME, at most 4096 bytes and 1024 UTF-16 units.
    static func text(_ text: String) -> Bool {
        text.withCString { nm_core_text($0) }
    }

    // MARK: - Screen capture of this device

    /// Registers the capture size before the first frame is published.
    static func beginCapture(width: Int, height: Int) -> Bool { nm_core_begin_capture(Int32(width), Int32(height)) }

    static func endCapture() { nm_core_end_capture() }

    static func hasViewer() -> Bool { nm_core_has_viewer() }

    /// True once per keyframe the viewer needs next.
    static func takeKeyframeRequest() -> Bool { nm_core_take_keyframe_request() }

    /// Bit rate the encoder should target right now, in bits per second.
    static func targetBitrate() -> Int { Int(nm_core_target_bitrate()) }

    /// Offers one Annex B frame to the connected viewer. False means it was
    /// rejected and a keyframe will be needed.
    static func publishVideo(_ frame: Data, pts: UInt64, keyframe: Bool) -> Bool {
        frame.withUnsafeBytes { raw in
            nm_core_publish_video(raw.bindMemory(to: UInt8.self).baseAddress, frame.count, pts, keyframe)
        }
    }

    /// Allows or revokes remote input for the current and future viewers.
    static func allowControl(_ allowed: Bool) -> Bool { nm_core_allow_control(allowed) }

    /// Next remote input message, or nil when the queue is empty.
    static func pollControl() -> Data? { takeBytes(nm_core_poll_control()) }

    /// Presence of recently connected partners (same order as `tickets`).
    static func probeTickets(_ tickets: [String]) -> [Bool] {
        guard !tickets.isEmpty else { return [] }
        let joined = tickets.joined(separator: "\n")
        return joined.withCString { raw in
            guard let answer = try? unwrap(nm_core_probe_tickets(raw)) else { return tickets.map { _ in false } }
            let flags = answer.split(separator: "|", omittingEmptySubsequences: false)
            return tickets.indices.map { idx in idx < flags.count && flags[idx] == "1" }
        }
    }
}
