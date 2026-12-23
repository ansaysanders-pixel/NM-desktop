import Foundation

/// Byte stream helpers for the H.264 format every platform exchanges: Annex B
/// (start-code delimited) with SPS/PPS in front of each keyframe.
enum H264 {
    static let startCode = Data([0x00, 0x00, 0x00, 0x01])
    static let spsType: UInt8 = 7
    static let ppsType: UInt8 = 8

    /// NAL units of an Annex B stream, without their start codes.
    static func nalUnits(_ stream: Data) -> [Data] {
        let bytes = [UInt8](stream)
        var starts: [Int] = []
        var index = 0
        while index + 2 < bytes.count {
            if bytes[index] == 0, bytes[index + 1] == 0, bytes[index + 2] == 1 {
                starts.append(index + 3)
                index += 3
            } else {
                index += 1
            }
        }
        var units: [Data] = []
        for (order, start) in starts.enumerated() {
            var end = order + 1 < starts.count ? starts[order + 1] - 3 : bytes.count
            if end > start, bytes[end - 1] == 0 { end -= 1 }
            if end > start { units.append(Data(bytes[start..<end])) }
        }
        return units
    }

    /// Sequence and picture parameter sets carried by a keyframe.
    static func parameterSets(in units: [Data]) -> (sps: [Data], pps: [Data]) {
        var sps: [Data] = []
        var pps: [Data] = []
        for unit in units {
            guard let header = unit.first else { continue }
            switch header & 0x1F {
            case spsType: sps.append(unit)
            case ppsType: pps.append(unit)
            default: break
            }
        }
        return (sps, pps)
    }

    /// Converts VideoToolbox encoder output (length-prefixed NAL units) to Annex B.
    /// Keyframes get the parameter sets prepended — Windows, Android and iOS decoders
    /// all expect them in front of every keyframe — and any copies inside the data
    /// are left out, so each set appears once.
    static func annexB(from data: Data, nalUnitHeaderLength: Int, parameterSets: [Data], keyframe: Bool) -> Data? {
        let header = nalUnitHeaderLength
        guard header == 1 || header == 2 || header == 4 else { return nil }
        var out = Data()
        if keyframe {
            for set in parameterSets {
                out.append(startCode)
                out.append(set)
            }
        }
        let bytes = [UInt8](data)
        var offset = 0
        while offset + header <= bytes.count {
            var length = 0
            for i in 0..<header { length = length << 8 | Int(bytes[offset + i]) }
            offset += header
            guard length > 0, offset + length <= bytes.count else { return nil }
            let kind = bytes[offset] & 0x1F
            if !keyframe || (kind != spsType && kind != ppsType) {
                out.append(startCode)
                out.append(contentsOf: bytes[offset..<(offset + length)])
            }
            offset += length
        }
        return offset == bytes.count ? out : nil
    }
}
