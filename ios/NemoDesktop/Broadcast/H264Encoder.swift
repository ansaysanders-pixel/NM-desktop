import CoreMedia
import Foundation
import VideoToolbox

/// Encodes the screen with VideoToolbox: H.264 Baseline, no frame reordering, real-time
/// rate control and a keyframe at least once a second — the stream every platform
/// decodes. All methods run on the encoder's `queue`.
final class H264Encoder {
    struct Output: Equatable {
        /// Annex B bytes, with the parameter sets in front of a keyframe.
        var data: Data
        var keyframe: Bool
        /// Microseconds of the capture clock.
        var ptsUs: Int64
    }

    enum EncoderError: Error {
        case create(OSStatus)
        case configure(OSStatus)
    }

    let width: Int
    let height: Int
    /// Frame rate the encoder is configured for.
    let fps: Int
    /// False when the software encoder had to take these settings.
    private(set) var hardware = true

    private var session: VTCompressionSession?
    private let queue: DispatchQueue

    /// Called on `queue` for each encoded frame, in capture order.
    var onOutput: ((Output) -> Void)?

    init(width: Int, height: Int, fps: Int, bitrate: Int, queue: DispatchQueue) throws {
        self.width = width
        self.height = height
        self.fps = fps
        self.queue = queue

        var created: VTCompressionSession?
        let status = VTCompressionSessionCreate(
            allocator: kCFAllocatorDefault, width: Int32(width), height: Int32(height), codecType: kCMVideoCodecType_H264,
            encoderSpecification: nil, imageBufferAttributes: nil, compressedDataAllocator: kCFAllocatorDefault,
            outputCallback: nil, refcon: nil, compressionSessionOut: &created)
        guard status == noErr, let created else { throw EncoderError.create(status) }
        do {
            try Self.configure(created, fps: fps, bitrate: bitrate)
        } catch {
            VTCompressionSessionInvalidate(created)
            throw error
        }
        session = created

        var accelerated: CFTypeRef?
        if VTCompressionSessionCopyProperty(created, key: kVTCompressionPropertyKey_UsingHardwareAcceleratedVideoEncoder,
                                            allocator: nil, valueOut: &accelerated) == noErr {
            hardware = (accelerated as? Bool) ?? true
        }
    }

    deinit {
        if let session { VTCompressionSessionInvalidate(session) }
    }

    private static func configure(_ session: VTCompressionSession, fps: Int, bitrate: Int) throws {
        func set(_ key: CFString, _ value: CFTypeRef) throws {
            let status = VTCompressionSessionSetProperty(session, key: key, value: value)
            guard status == noErr else { throw EncoderError.configure(status) }
        }
        try set(kVTCompressionPropertyKey_ProfileLevel, kVTProfileLevelH264_BaselineAutoLevel)
        try set(kVTCompressionPropertyKey_RealTime, kCFBooleanTrue)
        try set(kVTCompressionPropertyKey_AllowFrameReordering, kCFBooleanFalse)
        try set(kVTCompressionPropertyKey_AverageBitRate, bitrate as CFNumber)
        try set(kVTCompressionPropertyKey_DataRateLimits, [bitrate / 8, 1] as CFArray)
        try set(kVTCompressionPropertyKey_MaxKeyFrameInterval, Int64(fps) as CFNumber)
        try set(kVTCompressionPropertyKey_MaxKeyFrameIntervalDuration, 1 as CFNumber)
        try set(kVTCompressionPropertyKey_ExpectedFrameRate, Int32(fps) as CFNumber)
        VTCompressionSessionPrepareToEncodeFrames(session)
    }

    /// Encodes one frame; the result arrives through `onOutput`.
    func encode(_ buffer: CVPixelBuffer, pts: CMTime, forceKeyframe: Bool) {
        guard let session else { return }
        var properties: [CFString: Any] = [:]
        if forceKeyframe { properties[kVTEncodeFrameOptionKey_ForceKeyFrame] = true }
        VTCompressionSessionEncodeFrame(
            session, imageBuffer: buffer, presentationTimeStamp: pts, duration: .invalid,
            frameProperties: properties as CFDictionary, infoFlagsOut: nil
        ) { status, flags, sample in
            // VideoToolbox calls back on its own thread, in order; the queue keeps that order.
            guard status == noErr, let sample, !flags.contains(.frameDropped) else { return }
            let output = Self.output(from: sample, ptsUs: Int64((CMTimeGetSeconds(pts) * 1_000_000).rounded()))
            self.queue.async {
                if let output { self.onOutput?(output) }
            }
        }
    }

    /// Changes the target bit rate; it takes effect on the next frames.
    func setBitrate(_ bitrate: Int) {
        guard let session else { return }
        VTCompressionSessionSetProperty(session, key: kVTCompressionPropertyKey_BitRate, value: bitrate as CFNumber)
        VTCompressionSessionSetProperty(session, key: kVTCompressionPropertyKey_DataRateLimits, value: [bitrate / 8, 1] as CFArray)
    }

    /// Emits whatever is still buffered and releases the encoder.
    func finish() {
        guard let session else { return }
        self.session = nil
        VTCompressionSessionCompleteFrames(session, untilTimestamp: .invalid)
        VTCompressionSessionInvalidate(session)
    }

    // MARK: - Sample buffers

    private static func output(from sample: CMSampleBuffer, ptsUs: Int64) -> Output? {
        guard let format = CMSampleBufferGetFormatDescription(sample), let data = data(of: sample), !data.isEmpty else { return nil }
        // A sample is a keyframe unless it carries the "not synchronized" attachment.
        var keyframe = true
        if let attachments = CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: false) as? NSMutableArray,
           let attachment = attachments.firstObject as? NSDictionary,
           let notSync = attachment[kCMSampleAttachmentKey_NotSync as NSString] as? Bool {
            keyframe = !notSync
        }
        let sets = parameterSets(of: format)
        guard !sets.isEmpty,
              let annexB = H264.annexB(from: data, nalUnitHeaderLength: 4, parameterSets: sets, keyframe: keyframe) else { return nil }
        return Output(data: annexB, keyframe: keyframe, ptsUs: ptsUs)
    }

    /// SPS and PPS, which VideoToolbox keeps in the format description rather than the sample data.
    private static func parameterSets(of format: CMVideoFormatDescription) -> [Data] {
        var sets: [Data] = []
        var index = 0
        while true {
            var pointer: UnsafePointer<UInt8>?
            var size = 0
            var count = 0
            var headerLength: Int32 = 0
            let status = CMVideoFormatDescriptionGetH264ParameterSetAtIndex(
                format, parameterSetIndex: index, parameterSetPointerOut: &pointer, parameterSetSizeOut: &size,
                parameterSetCountOut: &count, nalUnitHeaderLengthOut: &headerLength, errorOut: nil)
            guard status == noErr, let pointer else { break }
            sets.append(Data(bytes: pointer, count: size))
            index += 1
        }
        return sets
    }

    private static func data(of sample: CMSampleBuffer) -> Data? {
        guard let block = CMSampleBufferGetDataBuffer(sample) else { return nil }
        var length = 0
        var pointer: UnsafeMutablePointer<CChar>?
        guard CMBlockBufferGetDataPointer(block, atOffset: 0, lengthAtOffsetOut: nil, totalLengthOut: &length,
                                          dataPointerOut: &pointer) == noErr, let pointer, length > 0 else { return nil }
        // The buffer is only valid during the callback, so copy it.
        return Data(bytes: pointer, count: length)
    }
}
