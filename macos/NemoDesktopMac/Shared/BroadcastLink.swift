import Foundation

/// Contract between the app, which owns the network core, and the ReplayKit upload
/// extension, which only captures and encodes the screen. The extension connects to
/// the app over loopback TCP; both learn the port and a one-time token through the
/// shared app group, so nothing else on the device can feed frames into a session.
///
/// The extension opens with `NMLK | version (4) | token (32)` and the app answers
/// one byte: 1 to accept, 0 to reject. After that every message starts with a tag
/// from `Tag`; `BroadcastMessages.swift` encodes and decodes them.
enum BroadcastLink {
    static let appGroup = "group.com.nmdesktop.NemoDesktop"
    static let portKey = "nemo.broadcast.port"
    static let tokenKey = "nemo.broadcast.token"
    static let languageKey = "nemo.app_language"
    static let magic: [UInt8] = [0x4E, 0x4D, 0x4C, 0x4B]
    static let version: UInt32 = 1
    static let tokenLength = 32
    static let host = "127.0.0.1"
    static let handshakeLength = 4 + 4 + tokenLength
    /// Header of a frame message that precedes the encoded bytes: tag, pts, key flag, length.
    static let frameHeaderLength = 1 + 8 + 1 + 4
    /// The core refuses larger frames, so the extension never needs to send one.
    static let maxFrameLength = 1024 * 1024

    /// Extension to app: `0x0x`. App to extension: `0x8x`.
    enum Tag: UInt8 {
        case frame = 0x02
        case stats = 0x03
        case format = 0x04
        case encoderError = 0x05
        case keyframe = 0x81
        case bitrate = 0x82
        case stop = 0x83
        case viewer = 0x84
    }

    static var defaults: UserDefaults? { UserDefaults(suiteName: appGroup) }
}
