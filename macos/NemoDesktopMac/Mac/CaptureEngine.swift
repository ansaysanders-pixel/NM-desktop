import AppKit
import Carbon
import CoreGraphics
import CoreMedia
import Foundation
import ScreenCaptureKit
import VideoToolbox

/// Host-side screen capture (ScreenCaptureKit + VideoToolbox) and remote input
/// injection (CGEvent) for macOS 13+.
final class CaptureEngine: NSObject, SCStreamOutput {
    static func screenRecordingAuthorized() -> Bool {
        CGPreflightScreenCaptureAccess()
    }

    static func requestScreenRecordingAccess() {
        _ = CGRequestScreenCaptureAccess()
    }

    static func inputMonitoringAuthorized() -> Bool {
        AXIsProcessTrustedWithOptions([kAXTrustedCheckOptionPrompt: false] as CFDictionary)
    }

    static func requestInputMonitoringAccess() {
        _ = AXIsProcessTrustedWithOptions([kAXTrustedCheckOptionPrompt: true] as CFDictionary)
    }

    struct Display: Identifiable {
        let id: String
        let index: Int
        let name: String
        let width: Int
        let height: Int
    }

    private let prefs = Preferences.shared
    private let encoderQueue = DispatchQueue(label: "nm.mac.encoder", qos: .userInitiated)
    private let inputQueue = DispatchQueue(label: "nm.mac.input", qos: .userInteractive)
    private var stream: SCStream?
    private var encoder: H264Encoder?
    private var activeFilter: SCContentFilter?
    private var width = 0
    private var height = 0
    private var inputRunning = false
    private var displayIndex = 0
    private let lock = NSLock()

    var onStatus: ((String) -> Void)?

    /// Enumerates active displays so the user can choose which screen to share.
    static func displays() async -> [Display] {
        guard let content = try? await SCShareableContent.current else { return [] }
        let screens = NSScreen.screens
        return content.displays.enumerated().map { index, display in
            let name = screens.indices.contains(index) ? screens[index].localizedName : "Display \(index + 1)"
            return Display(id: "\(display.displayID)", index: index, name: name,
                           width: Int(display.width), height: Int(display.height))
        }
    }

    func start(displayIndex: Int) async throws {
        guard Self.screenRecordingAuthorized() else {
            throw CoreError.failed("请在「系统设置 → 隐私与安全性 → 屏幕录制」中允许 NM Desktop。")
        }
        let content = try await SCShareableContent.current
        guard content.displays.indices.contains(displayIndex) else {
            throw CoreError.failed("未找到所选显示器。")
        }
        let display = content.displays[displayIndex]
        let filter = SCContentFilter(display: display, excludingApplications: [], exceptingWindows: [])
        let scale = 2.0
        let rawWidth = Int((display.width * scale).rounded())
        let rawHeight = Int((display.height * scale).rounded())
        // VideoToolbox H.264 requires even dimensions and caps at 1920x1088 for real-time flow.
        let factor = min(1.0, 1920.0 / Double(rawWidth), 1088.0 / Double(rawHeight))
        let targetWidth = Int((Double(rawWidth) * factor).rounded()) & ~1
        let targetHeight = Int((Double(rawHeight) * factor).rounded()) & ~1
        let config = SCStreamConfiguration()
        config.width = targetWidth
        config.height = targetHeight
        config.minimumFrameInterval = CMTime(value: 1, timescale: 60)
        config.pixelFormat = kCVPixelFormatType_32BGRA
        config.showsCursor = true
        config.capturesCursor = true
        config.sampleBufferType = .video
        config.queueDepth = 4

        let newStream = SCStream(filter: filter, configuration: config, delegate: nil)
        try newStream.addStreamOutput(self, type: .video, sampleHandlerQueue: encoderQueue)
        try await newStream.startCapture()

        let newEncoder = try H264Encoder(width: targetWidth, height: targetHeight, fps: 60,
                                         bitrate: 8_000_000, queue: encoderQueue)
        newEncoder.onOutput = { [weak self] output in
            guard let self else { return }
            let pts = UInt64(max(0, output.ptsUs))
            _ = NativeCore.publishVideo(output.data, pts: pts, keyframe: output.keyframe)
        }

        lock.lock()
        let previous = stream
        stream = newStream
        encoder = newEncoder
        activeFilter = filter
        width = targetWidth
        height = targetHeight
        displayIndex = displayIndex
        inputRunning = true
        lock.unlock()

        previous?.stopCapture()
        guard NativeCore.beginCapture(targetWidth, targetHeight) else {
            stop()
            throw CoreError.failed("核心未能注册采集画面尺寸。")
        }
        encoderQueue.async { [weak self] in self?.startInputPolling() }
        onStatus?("画面采集已启动 · \(targetWidth)×\(targetHeight) · 60 fps")
    }

    func stop() {
        lock.lock()
        let oldStream = stream
        let oldEncoder = encoder
        stream = nil
        encoder = nil
        activeFilter = nil
        inputRunning = false
        lock.unlock()
        NativeCore.endCapture()
        oldEncoder?.finish()
        oldStream?.stopCapture(completionHandler: { _ in })
    }

    // MARK: - SCStreamOutput

    func stream(_ stream: SCStream, didOutputSampleBuffer sampleBuffer: CMSampleBuffer,
                of type: SCStreamOutputType) {
        guard type == .video, let pixel = CMSampleBufferGetImageBuffer(sampleBuffer) else { return }
        let pts = CMSampleBufferGetPresentationTimeStamp(sampleBuffer)
        let forceKey = NativeCore.takeKeyframeRequest()
        lock.lock()
        let current = encoder
        lock.unlock()
        current?.encode(pixel, pts: pts, forceKeyframe: forceKey)
        if let current, let bitrate = Int(exactly: NativeCore.targetBitrate()), bitrate > 0 {
            current.setBitrate(bitrate)
        }
    }

    // MARK: - Remote input

    private func startInputPolling() {
        while inputRunning {
            guard let message = NativeCore.pollControl() else {
                Thread.sleep(forTimeInterval: 0.008)
                continue
            }
            handle(message)
        }
    }

    private func handle(_ message: Data) {
        guard message.count >= 4 else { return }
        let tag = String(data: message.prefix(4), encoding: .ascii) ?? ""
        if tag == "RSET" { releaseAllKeys(); return }
        guard prefs.allowControl else { return }
        switch tag {
        case "MABS" where message.count == 9:
            let x = Int(UInt16(bigEndian: message[4...5].withUnsafeBytes { $0.load(as: UInt16.self) }))
            let y = Int(UInt16(bigEndian: message[6...7].withUnsafeBytes { $0.load(as: UInt16.self) }))
            let action = message[8]
            let point = normalized(x, y)
            postMouse(point, action: action)
        case "MWHL" where message.count == 10:
            let x = Int(UInt16(bigEndian: message[4...5].withUnsafeBytes { $0.load(as: UInt16.self) }))
            let y = Int(UInt16(bigEndian: message[6...7].withUnsafeBytes { $0.load(as: UInt16.self) }))
            let delta = Int(Int16(bigEndian: message[8...9].withUnsafeBytes { $0.load(as: Int16.self) }))
            postWheel(normalized(x, y), delta: delta)
        case "KEYS" where message.count == 7:
            let scan = Int(UInt16(bigEndian: message[4...5].withUnsafeBytes { $0.load(as: UInt16.self) }))
            let flags = message[6]
            postKey(scan: scan, down: flags & 1 != 0, extended: flags & 2 != 0)
        case "TEXT" where message.count >= 7:
            let length = Int(UInt16(bigEndian: message[4...5].withUnsafeBytes { $0.load(as: UInt16.self) }))
            if length == message.count - 6, let text = String(data: message.dropFirst(6), encoding: .utf8) {
                postText(text)
            }
        default:
            break
        }
    }

    private func normalized(_ x: Int, _ y: Int) -> CGPoint {
        let nx = min(65535, max(0, x))
        let ny = min(65535, max(0, y))
        let frame = NSScreen.screens.first?.frame ?? CGRect(x: 0, y: 0, width: 1920, height: 1080)
        return CGPoint(x: frame.minX + frame.width * Double(nx) / 65535.0,
                       y: frame.maxY - frame.height * Double(ny) / 65535.0)
    }

    private func postMouse(_ point: CGPoint, action: UInt8) {
        let source = CGEventSource(stateID: .hidSystemState)
        let moved = CGEvent(mouseEventSource: source, mouseType: .mouseMoved,
                            mouseCursorPosition: point, mouseButton: .left)
        moved?.post(tap: .cghidEventTap)
        switch action {
        case 1: CGEvent(mouseEventSource: source, mouseType: .leftMouseDown,
                        mouseCursorPosition: point, mouseButton: .left)?.post(tap: .cghidEventTap)
        case 2: CGEvent(mouseEventSource: source, mouseType: .leftMouseUp,
                        mouseCursorPosition: point, mouseButton: .left)?.post(tap: .cghidEventTap)
        case 3: CGEvent(mouseEventSource: source, mouseType: .rightMouseDown,
                        mouseCursorPosition: point, mouseButton: .right)?.post(tap: .cghidEventTap)
        case 4: CGEvent(mouseEventSource: source, mouseType: .rightMouseUp,
                        mouseCursorPosition: point, mouseButton: .right)?.post(tap: .cghidEventTap)
        case 5: CGEvent(mouseEventSource: source, mouseType: .otherMouseDown,
                        mouseCursorPosition: point, mouseButton: .center)?.post(tap: .cghidEventTap)
        case 6: CGEvent(mouseEventSource: source, mouseType: .otherMouseUp,
                        mouseCursorPosition: point, mouseButton: .center)?.post(tap: .cghidEventTap)
        default: break
        }
    }

    private func postWheel(_ point: CGPoint, delta: Int) {
        guard let event = CGEvent(mouseEventSource: CGEventSource(stateID: .hidSystemState),
                                  mouseType: .scrollWheel, mouseCursorPosition: point, mouseButton: .left) else { return }
        event.setIntegerValueField(.scrollWheelEventDeltaAxis1, value: Int64(-delta / 3))
        event.post(tap: .cghidEventTap)
    }

    private func postText(_ text: String) {
        let source = CGEventSource(stateID: .hidSystemState)
        for scalar in text.unicodeScalars where scalar.value <= 0x7F {
            let code = Self.virtualKey(for: UInt16(scalar.value))
            CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: true)?.post(tap: .cghidEventTap)
            CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: false)?.post(tap: .cghidEventTap)
        }
    }

    private var heldModifiers: CGEventFlags = []
    private func postKey(scan: Int, down: Bool, extended: Bool) {
        guard let (keycode, modifier) = Self.mapScan(scan, extended: extended) else { return }
        var flags = heldModifiers
        if let modifier {
            if down { flags.insert(modifier) } else { flags.remove(modifier) }
            heldModifiers = flags
        }
        let event = CGEvent(keyboardEventSource: CGEventSource(stateID: .hidSystemState),
                            virtualKey: keycode, keyDown: down)
        event?.flags = flags
        event?.post(tap: .cghidEventTap)
    }

    private func releaseAllKeys() {
        heldModifiers = []
    }

    /// PS/2 set 1 → macOS Carbon virtual keycode + modifier flag.
    private static func mapScan(_ scan: Int, extended: Bool) -> (UInt16, CGEventFlags?)? {
        if extended {
            switch scan {
        case 0x1c: return (0x4c, nil)
        case 0x1d: return (0x3e, .maskRightControl)
        case 0x38: return (0x3d, .maskRightAlternate)
        case 0x47: return (0x73, nil)
        case 0x48: return (0x7e, nil)
        case 0x49: return (0x74, nil)
        case 0x4b: return (0x7b, nil)
        case 0x4d: return (0x7c, nil)
        case 0x4f: return (0x77, nil)
        case 0x50: return (0x7d, nil)
        case 0x51: return (0x79, nil)
        case 0x53: return (0x75, nil)
        case 0x5b: return (0x37, nil)
        case 0x5c: return (0x36, nil)
            default: return nil
            }
        }
        switch scan {
        case 0x01: return (0x35, nil)
        case 0x02: return (0x12, nil)
        case 0x03: return (0x13, nil)
        case 0x04: return (0x14, nil)
        case 0x05: return (0x15, nil)
        case 0x06: return (0x17, nil)
        case 0x07: return (0x16, nil)
        case 0x08: return (0x1a, nil)
        case 0x09: return (0x1c, nil)
        case 0x0a: return (0x19, nil)
        case 0x0b: return (0x1d, nil)
        case 0x0c: return (0x1b, nil)
        case 0x0d: return (0x18, nil)
        case 0x0e: return (0x33, nil)
        case 0x0f: return (0x30, nil)
        case 0x10: return (0x0c, nil)
        case 0x11: return (0x0d, nil)
        case 0x12: return (0x0e, nil)
        case 0x13: return (0x0f, nil)
        case 0x14: return (0x10, nil)
        case 0x15: return (0x11, nil)
        case 0x16: return (0x20, nil)
        case 0x17: return (0x22, nil)
        case 0x18: return (0x1f, nil)
        case 0x19: return (0x23, nil)
        case 0x1a: return (0x21, nil)
        case 0x1b: return (0x1e, nil)
        case 0x1c: return (0x24, nil)
        case 0x1d: return (0x3b, .maskLeftControl)
        case 0x1e: return (0x00, nil)
        case 0x1f: return (0x01, nil)
        case 0x20: return (0x02, nil)
        case 0x21: return (0x03, nil)
        case 0x22: return (0x05, nil)
        case 0x23: return (0x04, nil)
        case 0x24: return (0x26, nil)
        case 0x25: return (0x28, nil)
        case 0x26: return (0x25, nil)
        case 0x27: return (0x29, nil)
        case 0x28: return (0x27, nil)
        case 0x29: return (0x32, nil)
        case 0x2a: return (0x38, .maskLeftShift)
        case 0x2b: return (0x2a, nil)
        case 0x2c: return (0x06, nil)
        case 0x2d: return (0x07, nil)
        case 0x2e: return (0x08, nil)
        case 0x2f: return (0x09, nil)
        case 0x30: return (0x0b, nil)
        case 0x31: return (0x2d, nil)
        case 0x32: return (0x2e, nil)
        case 0x33: return (0x2b, nil)
        case 0x34: return (0x2f, nil)
        case 0x35: return (0x2c, nil)
        case 0x36: return (0x3c, .maskRightShift)
        case 0x37: return (0x43, nil)
        case 0x38: return (0x3a, .maskLeftAlternate)
        case 0x39: return (0x31, nil)
        case 0x3a: return (0x39, .maskLeftAlternate)
        case 0x3b: return (0x7a, .maskLeftShift)
        case 0x3c: return (0x78, .maskLeftShift)
        case 0x3d: return (0x63, .maskLeftAlternate)
        case 0x3e: return (0x76, .maskRightControl)
        case 0x3f: return (0x60, nil)
        case 0x40: return (0x61, nil)
        case 0x41: return (0x62, nil)
        case 0x42: return (0x64, nil)
        case 0x43: return (0x65, nil)
        case 0x44: return (0x6d, nil)
        case 0x47: return (0x59, nil)
        case 0x48: return (0x5b, nil)
        case 0x49: return (0x5c, nil)
        case 0x4a: return (0x4e, nil)
        case 0x4b: return (0x56, nil)
        case 0x4c: return (0x57, nil)
        case 0x4d: return (0x58, nil)
        case 0x4e: return (0x45, nil)
        case 0x4f: return (0x53, nil)
        case 0x50: return (0x54, nil)
        case 0x51: return (0x55, nil)
        case 0x52: return (0x52, nil)
        case 0x53: return (0x41, nil)
        case 0x57: return (0x67, nil)
        case 0x58: return (0x6f, nil)
        default: return nil
        }
    }

    /// ASCII character → Carbon virtual keycode for text injection.
    private static func virtualKey(for ascii: UInt16) -> UInt16 {
        let lower: UInt16 = (ascii >= 0x41 && ascii <= 0x5a) ? ascii + 0x20 : ascii
        let map: [UInt16: UInt16] = [
            0x09: 0x30,
            0x0d: 0x24,
            0x1b: 0x35,
            0x20: 0x31,
            0x27: 0x27,
            0x2c: 0x2b,
            0x2d: 0x1b,
            0x2e: 0x2f,
            0x2f: 0x2c,
            0x30: 0x1d,
            0x31: 0x12,
            0x32: 0x13,
            0x33: 0x14,
            0x34: 0x15,
            0x35: 0x17,
            0x36: 0x16,
            0x37: 0x1a,
            0x38: 0x1c,
            0x39: 0x19,
            0x3b: 0x29,
            0x3d: 0x18,
            0x5b: 0x21,
            0x5c: 0x2a,
            0x5d: 0x1e,
            0x60: 0x32,
            0x61: 0x00,
            0x62: 0x01,
            0x63: 0x02,
            0x64: 0x03,
            0x65: 0x05,
            0x66: 0x04,
            0x67: 0x26,
            0x68: 0x28,
            0x69: 0x25,
            0x6a: 0x29,
            0x6b: 0x27,
            0x6c: 0x32,
            0x6d: 0x38,
            0x6e: 0x2a,
            0x6f: 0x06,
            0x70: 0x07,
            0x71: 0x08,
            0x72: 0x09,
            0x73: 0x0b,
            0x74: 0x2d,
            0x75: 0x2e,
            0x76: 0x2b,
            0x77: 0x2f,
            0x78: 0x2c,
            0x79: 0x3c,
            0x7a: 0x43,
            0x7f: 0x33,
        ]
        return map[lower] ?? 0xff
    }

}
