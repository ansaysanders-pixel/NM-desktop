import AppKit
import Carbon
import CoreGraphics
import Foundation

/// Viewing/controlling side: pulls decoded H.264 frames from the Rust core,
/// feeds them to a layer-backed display view, and forwards local mouse/keyboard
/// events as normalized protocol messages.
final class ViewerEngine {
    private let display: VideoDisplayView
    private let queue = DispatchQueue(label: "nm.mac.viewer", qos: .userInteractive)
    private var running = false
    private(set) var opened: OpenedView?
    var onError: ((String) -> Void)?
    var onDisconnect: (() -> Void)?

    init(display: VideoDisplayView) {
        self.display = display
        display.onFlushed = { [weak self] in _ = try? NativeCore.requestKeyframe() }
    }

    var allowsInput: Bool { opened?.allowsInput ?? false }

    func open(ticket: String, code: String, longCode: Bool) throws -> OpenedView {
        let info = try NativeCore.openView(ticket: ticket, code: code, longCode: longCode)
        opened = info
        running = true
        queue.async { [weak self] in self?.pump() }
        return info
    }

    func close() {
        running = false
        _ = try? NativeCore.closeView()
    }

    private func pump() {
        while running {
            do {
                guard let frame = try NativeCore.nextFrame() else {
                    Thread.sleep(forTimeInterval: 0.004)
                    continue
                }
                display.enqueue(frame, ptsUs: 0, keyframe: true)
            } catch let error as CoreError {
                if case .sessionEnded(let message) = error {
                    DispatchQueue.main.async { [weak self] in self?.onDisconnect?(); self?.onError?(message) }
                    return
                }
                DispatchQueue.main.async { [weak self] in self?.onError?(String(describing: error)) }
                return
            } catch {
                DispatchQueue.main.async { [weak self] in self?.onError?(error.localizedDescription) }
                return
            }
        }
    }

    // MARK: - Input forwarding

    func mouse(at point: CGPoint, action: Int) {
        guard allowsInput else { return }
        let (x, y) = normalize(point)
        _ = NativeCore.mouse(x: x, y: y, action: action)
    }

    func wheel(at point: CGPoint, delta: Int) {
        guard allowsInput else { return }
        let (x, y) = normalize(point)
        _ = NativeCore.wheel(x: x, y: y, delta: delta)
    }

    /// Carbon virtual keycode → PS/2 set 1 scan code.
    func key(virtualKey: UInt16, down: Bool, modifiers: CGEventFlags, chars: String?) {
        guard allowsInput else { return }
        if down, let chars, !chars.isEmpty, modifiers.contains(.maskCommand) == false,
           modifiers.contains(.maskControl) == false, chars.count == 1 {
            if NativeCore.text(chars) { return }
        }
        let (scan, extended) = Self.scanCode(for: virtualKey)
        guard scan > 0 else { return }
        if modifiers.contains(.maskLeftShift) || modifiers.contains(.maskRightShift) {
            _ = NativeCore.key(scan: 0x2a, extended: false, down: down)
        }
        if modifiers.contains(.maskLeftControl) || modifiers.contains(.maskRightControl) {
            _ = NativeCore.key(scan: 0x1d, extended: false, down: down)
        }
        if modifiers.contains(.maskLeftAlternate) || modifiers.contains(.maskRightAlternate) {
            _ = NativeCore.key(scan: 0x38, extended: false, down: down)
        }
        if modifiers.contains(.maskCommand) {
            _ = NativeCore.key(scan: 0x5b, extended: true, down: down)
        }
        _ = NativeCore.key(scan: scan, extended: extended, down: down)
    }

    private func normalize(_ point: CGPoint) -> (Int, Int) {
        let frame = display.bounds
        guard frame.width > 0, frame.height > 0 else { return (0, 0) }
        let nx = min(1, max(0, (point.x - frame.minX) / frame.width))
        let ny = min(1, max(0, (point.y - frame.minY) / frame.height))
        return (Int((nx * 65535).rounded()), Int((ny * 65535).rounded()))
    }

    private static func scanCode(for key: UInt16) -> (Int, Bool) {
        let table: [UInt16: (Int, Bool)] = [
            0x00: (0x1e, false),
            0x01: (0x1f, false),
            0x02: (0x20, false),
            0x03: (0x21, false),
            0x04: (0x23, false),
            0x05: (0x22, false),
            0x06: (0x2c, false),
            0x07: (0x2d, false),
            0x08: (0x2e, false),
            0x09: (0x2f, false),
            0x0b: (0x30, false),
            0x0c: (0x10, false),
            0x0d: (0x11, false),
            0x0e: (0x12, false),
            0x0f: (0x13, false),
            0x10: (0x14, false),
            0x11: (0x15, false),
            0x12: (0x02, false),
            0x13: (0x03, false),
            0x14: (0x04, false),
            0x15: (0x05, false),
            0x16: (0x07, false),
            0x17: (0x06, false),
            0x18: (0x0d, false),
            0x19: (0x0a, false),
            0x1a: (0x08, false),
            0x1b: (0x0c, false),
            0x1c: (0x09, false),
            0x1d: (0x0b, false),
            0x1e: (0x1b, false),
            0x1f: (0x18, false),
            0x20: (0x16, false),
            0x21: (0x1a, false),
            0x22: (0x17, false),
            0x23: (0x19, false),
            0x24: (0x1c, false),
            0x25: (0x26, false),
            0x26: (0x24, false),
            0x27: (0x28, false),
            0x28: (0x25, false),
            0x29: (0x27, false),
            0x2a: (0x2b, false),
            0x2b: (0x33, false),
            0x2c: (0x35, false),
            0x2d: (0x31, false),
            0x2e: (0x32, false),
            0x2f: (0x34, false),
            0x30: (0x0f, false),
            0x31: (0x39, false),
            0x32: (0x29, false),
            0x33: (0x0e, false),
            0x35: (0x01, false),
            0x38: (0x2a, false),
            0x39: (0x3a, false),
            0x3a: (0x38, false),
            0x3b: (0x1d, false),
            0x3c: (0x36, false),
            0x41: (0x53, false),
            0x43: (0x37, false),
            0x45: (0x4e, false),
            0x4e: (0x4a, false),
            0x52: (0x52, false),
            0x53: (0x4f, false),
            0x54: (0x50, false),
            0x55: (0x51, false),
            0x56: (0x4b, false),
            0x57: (0x4c, false),
            0x58: (0x4d, false),
            0x59: (0x47, false),
            0x5b: (0x48, false),
            0x5c: (0x49, false),
            0x60: (0x3f, false),
            0x61: (0x40, false),
            0x62: (0x41, false),
            0x63: (0x3d, false),
            0x64: (0x42, false),
            0x65: (0x43, false),
            0x67: (0x57, false),
            0x6d: (0x44, false),
            0x6f: (0x58, false),
            0x76: (0x3e, false),
            0x78: (0x3c, false),
            0x7a: (0x3b, false),
            0x36: (0x5c, true),
            0x37: (0x5b, true),
            0x3d: (0x38, true),
            0x3e: (0x1d, true),
            0x4c: (0x1c, true),
            0x73: (0x47, true),
            0x74: (0x49, true),
            0x75: (0x53, true),
            0x77: (0x4f, true),
            0x79: (0x51, true),
            0x7b: (0x4b, true),
            0x7c: (0x4d, true),
            0x7d: (0x50, true),
            0x7e: (0x48, true),
        ]
        return table[key] ?? (0, false)
    }

}
