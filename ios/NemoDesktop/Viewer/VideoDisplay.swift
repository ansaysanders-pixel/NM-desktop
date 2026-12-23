import AVFoundation
import UIKit

/// Decodes and shows the host's H.264 stream. Frames are displayed the moment they
/// are decoded: `enqueue` takes Annex B access units and builds AVCC samples from
/// them. All layer access goes through one serial queue, since frames arrive on the
/// decode thread while the controller flushes from the main thread.
final class VideoDisplayView: UIView {
    override class var layerClass: AnyClass { AVSampleBufferDisplayLayer.self }

    /// Called after the decoder threw away what it had; the stream needs a keyframe.
    var onFlushed: (() -> Void)?

    private var videoLayer: AVSampleBufferDisplayLayer { layer as! AVSampleBufferDisplayLayer }
    private let videoQueue = DispatchQueue(label: "nm.video.display", qos: .userInteractive)
    private var observers: [NSObjectProtocol] = []
    private var sequence: (sps: [Data], pps: [Data]) = ([], [])
    private var format: CMVideoFormatDescription?
    private var lastPts = CMTime.negativeInfinity

    override init(frame: CGRect) {
        super.init(frame: frame)
        videoLayer.videoGravity = .resize
        isUserInteractionEnabled = false
        let center = NotificationCenter.default
        observers.append(center.addObserver(
            forName: .AVSampleBufferDisplayLayerRequiresFlushToResumeDecodingChanged, object: videoLayer, queue: nil
        ) { [weak self] _ in self?.flush(needsKeyframe: true) })
        observers.append(center.addObserver(
            forName: .AVSampleBufferDisplayLayerFailedToDecode, object: videoLayer, queue: nil
        ) { [weak self] _ in self?.flush(needsKeyframe: true) })
    }

    required init?(coder: NSCoder) { fatalError("VideoDisplayView is created in code") }

    deinit { observers.forEach { NotificationCenter.default.removeObserver($0) } }

    /// True when the layer can take another sample.
    var isReady: Bool { videoQueue.sync { videoLayer.isReadyForMoreMediaData } }

    func flush(needsKeyframe: Bool) {
        videoQueue.sync {
            videoLayer.flush()
            lastPts = .negativeInfinity
        }
        if needsKeyframe { onFlushed?() }
    }

    /// Feeds one access unit. False when it was dropped: a keyframe is needed first.
    @discardableResult
    func enqueue(_ annexB: Data, ptsUs: Int64, keyframe: Bool) -> Bool {
        videoQueue.sync {
            guard videoLayer.isReadyForMoreMediaData else { return false }
            if keyframe { adoptParameterSets(from: annexB) }
            guard let format else { return false }

            var avcc = Data()
            for unit in H264.nalUnits(annexB) {
                guard let header = unit.first else { continue }
                // The parameter sets travel in the format description; keep them out of the sample.
                let kind = header & 0x1F
                if kind == H264.spsType || kind == H264.ppsType { continue }
                var length = UInt32(unit.count).bigEndian
                withUnsafeBytes(of: &length) { avcc.append(contentsOf: $0) }
                avcc.append(unit)
            }
            guard !avcc.isEmpty, let sample = makeSample(avcc, ptsUs: ptsUs, format: format) else { return false }
            videoLayer.enqueue(sample)
            return true
        }
    }

    /// Parameter sets ride in front of every keyframe; a changed pair means a new stream.
    private func adoptParameterSets(from annexB: Data) {
        let sets = H264.parameterSets(in: H264.nalUnits(annexB))
        guard !sets.sps.isEmpty, !sets.pps.isEmpty else { return }
        if sets.sps == sequence.sps, sets.pps == sequence.pps, format != nil { return }
        guard let created = Self.makeFormatDescription(sps: sets.sps, pps: sets.pps) else { return }
        sequence = sets
        format = created
    }

    private static func makeFormatDescription(sps: [Data], pps: [Data]) -> CMVideoFormatDescription? {
        // Stable storage for the lifetime of the call; the call copies what it needs.
        let copies: [UnsafeMutableBufferPointer<UInt8>] = (sps + pps).map { set in
            let copy = UnsafeMutableBufferPointer<UInt8>.allocate(capacity: max(set.count, 1))
            _ = copy.initialize(from: [UInt8](set))
            return copy
        }
        defer { copies.forEach { $0.deallocate() } }
        var sizes = copies.map(\.count)
        var pointers = copies.map { UnsafePointer($0.baseAddress) }
        var description: CMVideoFormatDescription?
        let status = CMVideoFormatDescriptionCreateFromH264ParameterSets(
            allocator: kCFAllocatorDefault,
            parameterSetCount: copies.count,
            parameterSetSizes: &sizes,
            parameterSetPointers: &pointers,
            naluLengthBytes: 4,
            formatDescriptionOut: &description)
        return status == noErr ? description : nil
    }

    /// One AVCC access unit as a sample buffer that displays as soon as it is decoded.
    private func makeSample(_ avcc: Data, ptsUs: Int64, format: CMVideoFormatDescription) -> CMSampleBuffer? {
        var block: CMBlockBuffer?
        var status = CMBlockBufferCreateWithMemoryBlock(
            allocator: kCFAllocatorDefault, memoryBlock: nil, blockLength: avcc.count, blockAllocator: kCFAllocatorDefault,
            customBlockSource: nil, offsetToData: 0, dataLength: avcc.count, flags: kCMBlockBufferAssureMemoryNowFlag,
            blockBufferOut: &block)
        guard status == noErr, let block else { return nil }
        status = avcc.withUnsafeBytes { raw -> OSStatus in
            guard let base = raw.baseAddress else { return kCMBlockBufferBadLengthParameterErr }
            return CMBlockBufferReplaceDataBytes(with: base, blockBuffer: block, offsetIntoDestination: 0, dataLength: avcc.count)
        }
        guard status == noErr else { return nil }

        // Timestamps only have to increase: nothing waits for them.
        let arrival = CMTime(value: ptsUs, timescale: 1_000_000)
        let pts = arrival > lastPts ? arrival : CMTimeAdd(lastPts, CMTime(value: 1, timescale: 1_000_000))
        lastPts = pts
        var timing = CMSampleTimingInfo(duration: .invalid, presentationTimeStamp: pts, decodeTimeStamp: .invalid)
        var sampleSize = avcc.count
        var sample: CMSampleBuffer?
        status = CMSampleBufferCreateReady(
            allocator: kCFAllocatorDefault, dataBuffer: block, formatDescription: format, sampleCount: 1,
            sampleTimingEntryCount: 1, sampleTimingArray: &timing, sampleSizeEntryCount: 1, sampleSizeArray: &sampleSize,
            sampleBufferOut: &sample)
        guard status == noErr, let sample else { return nil }

        if let attachments = CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: true) as? NSMutableArray,
           let attachment = attachments.firstObject as? NSMutableDictionary {
            attachment.setValue(true, forKey: kCMSampleAttachmentKey_DisplayImmediately as String)
        }
        return sample
    }
}
