import Foundation

extension BroadcastLink {
    enum Failure: Error {
        /// A length or value the protocol never produces.
        case malformed
        /// A tag sent in the wrong direction.
        case unexpected
    }

    /// Message from the extension to the app.
    enum Uplink: Equatable {
        /// One Annex B access unit; `pts` is in microseconds of the capture clock.
        case frame(pts: Int64, keyframe: Bool, data: Data)
        /// Measured over the last second while a viewer was connected; `bitrate` in kbit/s.
        case stats(fps: Double, bitrate: Int)
        /// Size and frame rate the encoder was set up with, before its first frame.
        case format(width: Int, height: Int, fps: Int, hardware: Bool)
        case encoderError
    }

    /// Message from the app to the extension.
    enum Downlink: Equatable {
        case keyframe
        /// Target bit rate in bit/s.
        case bitrate(Int)
        case stop
        /// Whether a viewer is receiving; with none, the extension skips encoding.
        case viewer(Bool)
    }

    static func encode(_ message: Uplink) -> Data {
        var writer = ByteWriter()
        switch message {
        case let .frame(pts, keyframe, data):
            writer.u8(Tag.frame.rawValue)
            writer.i64(pts)
            writer.u8(keyframe ? 1 : 0)
            writer.u32(UInt32(data.count))
            writer.raw(data)
        case let .stats(fps, bitrate):
            writer.u8(Tag.stats.rawValue)
            writer.f32(Float(fps))
            writer.u32(UInt32(bitrate))
        case let .format(width, height, fps, hardware):
            writer.u8(Tag.format.rawValue)
            writer.u32(UInt32(width))
            writer.u32(UInt32(height))
            writer.u8(UInt8(fps))
            writer.u8(hardware ? 1 : 0)
        case .encoderError:
            writer.u8(Tag.encoderError.rawValue)
        }
        return writer.data
    }

    static func encode(_ message: Downlink) -> Data {
        var writer = ByteWriter()
        switch message {
        case .keyframe: writer.u8(Tag.keyframe.rawValue)
        case let .bitrate(value):
            writer.u8(Tag.bitrate.rawValue)
            writer.u32(UInt32(value))
        case .stop: writer.u8(Tag.stop.rawValue)
        case let .viewer(connected):
            writer.u8(Tag.viewer.rawValue)
            writer.u8(connected ? 1 : 0)
        }
        return writer.data
    }

    /// The message at the start of `data` and how many bytes it takes. Nil while
    /// `data` holds only part of it; throws when the bytes cannot be a message.
    static func decodeUplink(_ data: Data) throws -> (message: Uplink, consumed: Int)? {
        guard let first = data.first else { return nil }
        guard let tag = Tag(rawValue: first), first < 0x80 else { throw Failure.unexpected }
        switch tag {
        case .frame:
            guard data.count >= frameHeaderLength else { return nil }
            var reader = ByteReader(data)
            _ = try reader.u8()
            let pts = try reader.i64()
            let keyframe = try reader.u8() != 0
            let length = Int(try reader.u32())
            guard length > 0, length <= maxFrameLength else { throw Failure.malformed }
            guard data.count >= frameHeaderLength + length else { return nil }
            let payload = try reader.bytes(length)
            return (.frame(pts: pts, keyframe: keyframe, data: payload), frameHeaderLength + length)
        case .stats:
            guard data.count >= 9 else { return nil }
            var reader = ByteReader(data)
            _ = try reader.u8()
            let fps = Double(try reader.f32())
            let bitrate = Int(try reader.u32())
            return (.stats(fps: fps.isFinite ? fps : 0, bitrate: bitrate), 9)
        case .format:
            guard data.count >= 11 else { return nil }
            var reader = ByteReader(data)
            _ = try reader.u8()
            let width = Int(try reader.u32())
            let height = Int(try reader.u32())
            let fps = Int(try reader.u8())
            let hardware = try reader.u8() != 0
            guard (1...8192).contains(width), (1...8192).contains(height), (1...240).contains(fps) else { throw Failure.malformed }
            return (.format(width: width, height: height, fps: fps, hardware: hardware), 11)
        case .encoderError:
            return (.encoderError, 1)
        case .keyframe, .bitrate, .stop, .viewer:
            throw Failure.unexpected
        }
    }

    static func decodeDownlink(_ data: Data) throws -> (message: Downlink, consumed: Int)? {
        guard let first = data.first else { return nil }
        guard let tag = Tag(rawValue: first), first >= 0x80 else { throw Failure.unexpected }
        switch tag {
        case .keyframe: return (.keyframe, 1)
        case .stop: return (.stop, 1)
        case .viewer:
            guard data.count >= 2 else { return nil }
            return (.viewer(data[data.startIndex + 1] != 0), 2)
        case .bitrate:
            guard data.count >= 5 else { return nil }
            var reader = ByteReader(data)
            _ = try reader.u8()
            return (.bitrate(Int(try reader.u32())), 5)
        case .frame, .stats, .format, .encoderError:
            throw Failure.unexpected
        }
    }

    /// The greeting the extension sends, bound to the app's token.
    static func handshake(token: [UInt8]) -> Data {
        var writer = ByteWriter()
        writer.raw(Data(magic))
        writer.u32(version)
        writer.raw(Data(token))
        return writer.data
    }

    /// Token of a greeting, or nil when the bytes are not a greeting of this version.
    static func token(inHandshake data: Data) -> [UInt8]? {
        guard data.count >= handshakeLength else { return nil }
        var reader = ByteReader(data)
        guard let magicBytes = try? reader.bytes(magic.count), magicBytes == Data(magic),
              let versionValue = try? reader.u32(), versionValue == version,
              let token = try? reader.bytes(tokenLength) else { return nil }
        return [UInt8](token)
    }
}
