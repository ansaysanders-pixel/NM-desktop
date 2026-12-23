import CoreMedia
import CoreVideo
import Foundation
import ReplayKit

/// ReplayKit hands this the screen; it encodes the frames and streams them to the app,
/// which owns the network. The app says whether a viewer is connected and what bit
/// rate and keyframes it needs. Nothing here touches the network.
final class SampleHandler: RPBroadcastSampleHandler {
    private enum End {
        case appNotReady, appGone, encoder
    }

    private let queue = DispatchQueue(label: "nm.broadcast", qos: .userInteractive)
    private let client = BroadcastClient(queue: queue)
    private let s = L10n.current

    private var encoder: H264Encoder?
    private var sourceWidth = 0
    private var sourceHeight = 0
    private var bitrate = 8_000_000
    /// The app has a viewer; until then encoding would only cost battery.
    private var viewerConnected = false
    private var paused = false
    private var forceKeyframe = true
    private var lastEncoded: Double = 0
    private var haveLast = false
    private var lastBuffer: CVPixelBuffer?
    private var lastPts = CMTime.invalid
    private var windowStart: Double = 0
    private var windowFrames = 0
    private var windowBytes = 0
    private var ended = false

    override func broadcastStarted(withSetupInfo setupInfo: [String: NSObject]?) {
        queue.async {
            let defaults = BroadcastLink.defaults
            let port = defaults?.integer(forKey: BroadcastLink.portKey) ?? 0
            let token = defaults?.data(forKey: BroadcastLink.tokenKey).map { [UInt8]($0) } ?? []
            guard let defaults, (1...65535).contains(port), token.count == BroadcastLink.tokenLength else {
                self.finish(.appNotReady)
                return
            }
            self.client.onMessage = { self.handle($0) }
            self.client.onClose = { _ in self.finish(.appGone) }
            self.client.connect(port: UInt16(port), token: token) { error in
                if error != nil { self.finish(.appNotReady) }
            }
        }
    }

    override func processSampleBuffer(_ sampleBuffer: CMSampleBuffer, with type: RPSampleBufferType) {
        guard type == .video, CMSampleBufferDataIsReady(sampleBuffer),
              let buffer = CMSampleBufferGetImageBuffer(sampleBuffer) else { return }
        let pts = CMSampleBufferGetPresentationTimeStamp(sampleBuffer)
        queue.async { self.capture(buffer, pts: pts) }
    }

    override func broadcastPaused() {
        queue.async { self.paused = true }
    }

    override func broadcastResumed() {
        queue.async {
            self.paused = false
            self.forceKeyframe = true
        }
    }

    override func broadcastFinished() {
        queue.async { self.finish(nil) }
    }

    // MARK: - Frames

    private func capture(_ buffer: CVPixelBuffer, pts: CMTime) {
        guard !ended, pts.isValid, pts.isNumeric else { return }
        let width = CVPixelBufferGetWidth(buffer)
        let height = CVPixelBufferGetHeight(buffer)
        if encoder == nil || width != sourceWidth || height != sourceHeight {
            // The first frame, or the screen turned or changed scope. The app ends the
            // session on a new size, since an open one cannot follow the change.
            sourceWidth = width
            sourceHeight = height
            startEncoder()
            guard let encoder else { return }
            client.send(.format(width: encoder.width, height: encoder.height, fps: encoder.fps, hardware: encoder.hardware))
            forceKeyframe = true
            haveLast = false
        }
        lastBuffer = buffer
        lastPts = pts

        guard !paused else { return }
        guard viewerConnected else {
            forceKeyframe = true
            return
        }
        guard !client.isCongested else {
            // A frame dropped here would break the picture until the next keyframe; send that first.
            forceKeyframe = true
            return
        }
        encode(buffer, pts: pts)
    }

    private func startEncoder() {
        encoder?.finish()
        encoder = nil
        var candidates: [(width: Int, height: Int, fps: Int)] = []
        for bound in [(1920.0, 1088.0), (1280.0, 720.0)] {
            let size = Self.dimensions(sourceWidth: sourceWidth, sourceHeight: sourceHeight, maxLong: bound.0, maxShort: bound.1)
            candidates.append((size.width, size.height, 60))
            candidates.append((size.width, size.height, 30))
        }
        for candidate in candidates {
            guard let created = try? H264Encoder(width: candidate.width, height: candidate.height, fps: candidate.fps,
                                                 bitrate: bitrate, queue: queue) else { continue }
            created.onOutput = { [weak self] output in self?.emit(output) }
            encoder = created
            return
        }
        finish(.encoder)
    }

    /// Largest size with both sides multiples of 16 that fits `maxLong` × `maxShort`, as on Android.
    static func dimensions(sourceWidth: Int, sourceHeight: Int, maxLong: Double, maxShort: Double) -> (width: Int, height: Int) {
        let scale = min(1, min(maxLong / Double(max(sourceWidth, sourceHeight)), maxShort / Double(min(sourceWidth, sourceHeight))))
        func side(_ value: Int) -> Int { max(Int(Double(value) * scale) / 16 * 16, 16) }
        return (side(sourceWidth), side(sourceHeight))
    }

    private func encode(_ buffer: CVPixelBuffer, pts: CMTime) {
        guard let encoder else { return }
        let seconds = CMTimeGetSeconds(pts)
        guard seconds.isFinite else { return }
        // Never hand the encoder more frames than it is set up for.
        if haveLast, seconds - lastEncoded < 1.0 / Double(encoder.fps) - 0.002 { return }
        lastEncoded = haveLast ? max(lastEncoded, seconds) : seconds
        haveLast = true
        encoder.encode(buffer, pts: pts, forceKeyframe: forceKeyframe)
        forceKeyframe = false
    }

    /// The screen may not change for a while; show what is on it now instead of waiting.
    private func refreshPicture() {
        guard viewerConnected, !paused, let lastBuffer else { return }
        encode(lastBuffer, pts: CMTimeAdd(lastPts, CMTime(value: 1, timescale: 1_000_000)))
    }

    private func emit(_ output: H264Encoder.Output) {
        guard !ended else { return }
        if output.data.count > BroadcastLink.maxFrameLength {
            forceKeyframe = true
            return
        }
        client.send(.frame(pts: output.ptsUs, keyframe: output.keyframe, data: output.data))
        let now = ProcessInfo.processInfo.systemUptime
        if windowFrames == 0 { windowStart = now }
        windowFrames += 1
        windowBytes += output.data.count
        let elapsed = now - windowStart
        if elapsed >= 1 {
            client.send(.stats(fps: Double(windowFrames) / elapsed, bitrate: windowBytes * 8 / Int(elapsed * 1000)))
            windowFrames = 0
            windowBytes = 0
        }
    }

    // MARK: - Messages from the app

    private func handle(_ message: BroadcastLink.Downlink) {
        switch message {
        case .keyframe:
            forceKeyframe = true
            refreshPicture()
        case let .bitrate(value):
            bitrate = value
            encoder?.setBitrate(value)
        case .stop:
            finish(nil)
        case let .viewer(connected):
            viewerConnected = connected
            forceKeyframe = true
            windowFrames = 0
            windowBytes = 0
            if connected { refreshPicture() }
        }
    }

    // MARK: - End

    /// Ends the broadcast; `reason` is shown to the user when there is one.
    private func finish(_ reason: End?) {
        guard !ended else { return }
        ended = true
        client.close()
        encoder?.finish()
        encoder = nil
        let message: String?
        switch reason {
        case .appNotReady: message = s.broadcastErrAppNotReady
        case .appGone: message = s.broadcastErrAppGone
        case .encoder: message = s.broadcastErrEncoder
        case nil: message = nil
        }
        DispatchQueue.main.async {
            let error: Error? = message.map {
                NSError(domain: "com.nmdesktop.NemoBroadcast", code: 1, userInfo: [NSLocalizedDescriptionKey: $0])
            }
            self.finishBroadcastWithError(error)
        }
    }
}
