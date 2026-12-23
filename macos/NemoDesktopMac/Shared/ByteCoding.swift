import Foundation

/// Big-endian message encoding shared by the app and the broadcast extension.
struct ByteWriter {
    private(set) var data = Data()

    mutating func u8(_ value: UInt8) { data.append(value) }
    mutating func u32(_ value: UInt32) {
        var big = value.bigEndian
        withUnsafeBytes(of: &big) { data.append(contentsOf: $0) }
    }
    mutating func i64(_ value: Int64) {
        var big = value.bigEndian
        withUnsafeBytes(of: &big) { data.append(contentsOf: $0) }
    }
    mutating func f32(_ value: Float) { u32(value.bitPattern) }
    mutating func raw(_ bytes: Data) { data.append(bytes) }
}

struct ByteReader {
    enum Failure: Error { case truncated }

    private let data: Data
    private var position = 0

    init(_ data: Data) { self.data = data }

    var remaining: Int { data.count - position }

    mutating func u8() throws -> UInt8 {
        guard position + 1 <= data.count else { throw Failure.truncated }
        defer { position += 1 }
        return data[data.startIndex + position]
    }

    mutating func u32() throws -> UInt32 {
        var value: UInt32 = 0
        for _ in 0..<4 { value = value << 8 | UInt32(try u8()) }
        return value
    }

    mutating func i64() throws -> Int64 {
        let high = UInt64(try u32())
        return Int64(bitPattern: high << 32 | UInt64(try u32()))
    }

    mutating func f32() throws -> Float { Float(bitPattern: try u32()) }

    mutating func bytes(_ count: Int) throws -> Data {
        guard position + count <= data.count else { throw Failure.truncated }
        defer { position += count }
        return data.subdata(in: (data.startIndex + position)..<(data.startIndex + position + count))
    }
}
