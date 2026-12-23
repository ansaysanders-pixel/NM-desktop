import AppKit
import Foundation
import SwiftUI

/// Shared state between the SwiftUI interface and the Rust network core.
/// Authorization is a persistent user preference: once "允许对方操作本机" is
/// enabled, every subsequent viewer session inherits it automatically.
final class NetworkModel: ObservableObject {
    @MainActor static let shared = NetworkModel()

    var prefs = Preferences.shared
    let capture = CaptureEngine()
    private var viewer: ViewerEngine?

    @Published var ticket: String?
    @Published var hostStatus = "本机连接未开放"
    @Published var clientStatus = "未连接远端设备"
    @Published var hostError = false
    @Published var clientError = false
    @Published var hostBusy = false
    @Published var clientBusy = false
    @Published var hostActive = false
    @Published var viewerActive = false
    @Published var openedView: OpenedView?
    @Published var displays: [CaptureEngine.Display] = []
    @Published var recent: [RecentEntry] = []
    @Published var online: [String: Bool] = [:]
    @Published var longCodeEnabled = false
    @Published var screenPermission = CaptureEngine.screenRecordingAuthorized()
    @Published var inputPermission = CaptureEngine.inputMonitoringAuthorized()

    private var eventTimer: DispatchSourceTimer?
    private var presenceTimer: DispatchSourceTimer?
    private var connectQueue = DispatchQueue(label: "nm.mac.network", qos: .userInitiated)
    private var hostGeneration = 0
    private let generationLock = NSLock()

    @MainActor init() {
        longCodeEnabled = LongCodeStore.exists()
        RecentConnectionsStore.shared.ensureLoaded()
        recent = RecentConnectionsStore.shared.entries
        capture.onStatus = { [weak self] text in
            Task { @MainActor in self?.hostStatus = text }
        }
        refreshPermissions()
        startPresencePoller()
    }

    private func startPresencePoller() {
        let timer = DispatchSource.makeTimerSource(queue: connectQueue)
        timer.schedule(deadline: .now() + 1, repeating: 25)
        timer.setEventHandler { [weak self] in self?.probePresence() }
        timer.resume()
        presenceTimer = timer
    }

    private func probePresence() {
        let entries = RecentConnectionsStore.shared.entries
        let tickets = entries.compactMap { $0.ticket }
        guard !tickets.isEmpty else { return }
        let flags = NativeCore.probeTickets(tickets)
        guard flags.count == tickets.count else { return }
        var result: [String: Bool] = [:]
        for (index, entry) in entries.enumerated() { result[entry.peer] = flags[index] }
        Task { @MainActor in self.online = result }
    }

    func refreshPermissions() {
        screenPermission = CaptureEngine.screenRecordingAuthorized()
        inputPermission = CaptureEngine.inputMonitoringAuthorized()
    }

    var hostRunning: Bool { hostActive || hostBusy }
    var viewerEngine: ViewerEngine? { viewer }

    /// Persists the authorization decision and applies it to the live endpoint.
    /// It is never cleared when a viewer disconnects or capture restarts.
    @MainActor func setAllowControl(_ allowed: Bool) {
        prefs.allowControl = allowed
        if hostActive {
            _ = NativeCore.allowControl(allowed)
        }
        if hostRunning {
            hostStatus = allowed ? "等待连接 · 允许查看和操作" : "等待连接 · 仅允许查看"
        }
    }

    @MainActor func loadDisplays() async {
        displays = await CaptureEngine.displays()
        if prefs.displayIndex >= displays.count { prefs.displayIndex = 0 }
    }

    @MainActor func regenerateCode() {
        prefs.accessCode = NativeCoreSupport.randomCode()
    }

    @MainActor func setLongCode(_ code: String?) throws {
        if let code {
            guard (8...32).contains(code.count),
                  code.utf8.allSatisfy({ ($0 >= 65 && $0 <= 90) || ($0 >= 97 && $0 <= 122) || ($0 >= 48 && $0 <= 57) }) else {
                throw CoreError.failed("长期验证码需为 8–32 位英文字母或数字。")
            }
            guard let credential = NativeCore.deriveLong(code) else {
                throw CoreError.failed("长期验证码派生失败。")
            }
            try LongCodeStore.save(credential)
            longCodeEnabled = true
        } else {
            try LongCodeStore.clear()
            longCodeEnabled = false
        }
    }

    @MainActor func startHost() {
        guard !hostRunning else { return }
        guard NativeCoreSupport.validCode(prefs.accessCode) else {
            hostStatus = "验证码需为 6–32 位英文字母或数字。"
            hostError = true
            return
        }
        hostBusy = true
        hostError = false
        hostStatus = "正在准备本机加密端点…"
        generationLock.lock(); hostGeneration += 1; let generation = hostGeneration; generationLock.unlock()
        let code = prefs.accessCode
        let receiveDir = prefs.receiveDir
        let displayIndex = prefs.displayIndex
        let allow = prefs.allowControl

        connectQueue.async { [weak self] in
            guard let self else { return }
            do {
                let identity = try IdentityStore.loadOrCreate()
                let credential = try LongCodeStore.read()
                let number = DeviceNumber.read() ?? "0000000000"
                let name = Host.current().localizedName ?? "Mac"
                let started = try NativeCore.start(
                    identity: identity, code: code, longCode: credential,
                    deviceId: number, deviceName: name, receiveDir: receiveDir)
                self.generationLock.lock(); let current = self.hostGeneration; self.generationLock.unlock()
                guard generation == current else { return }
                // Keep the durable authorization active for every incoming viewer.
                _ = NativeCore.allowControl(allow)
                Task { @MainActor in
                    self.ticket = started
                    self.hostActive = true
                    self.hostBusy = false
                    self.hostStatus = allow ? "等待连接 · 允许查看和操作" : "等待连接 · 仅允许查看"
                    self.startEventPoller()
                }
                Task { @MainActor in
                    do {
                        try await self.capture.start(displayIndex: displayIndex)
                    } catch {
                        self.hostStatus = String(describing: error)
                        self.hostError = true
                    }
                }
            } catch {
                Task { @MainActor in
                    self.generationLock.lock(); let current = self.hostGeneration; self.generationLock.unlock()
                    if generation == current {
                        self.hostBusy = false
                        self.hostError = true
                        self.hostStatus = String(describing: error)
                    }
                }
            }
        }
    }

    @MainActor func stopHost() {
        generationLock.lock(); hostGeneration += 1; generationLock.unlock()
        stopEventPoller()
        capture.stop()
        _ = try? NativeCore.stop()
        ticket = nil
        hostActive = false
        hostBusy = false
        hostError = false
        // Deliberately keep prefs.allowControl untouched.
        hostStatus = prefs.allowControl ? "等待连接 · 允许查看和操作" : "等待连接 · 仅允许查看"
    }

    private func startEventPoller() {
        stopEventPoller()
        let timer = DispatchSource.makeTimerSource(queue: connectQueue)
        timer.schedule(deadline: .now(), repeating: .milliseconds(240))
        timer.setEventHandler { [weak self] in
            guard let self else { return }
            while let event = NativeCore.pollHostEvent() {
                Task { @MainActor in self.handleHostEvent(event) }
            }
        }
        timer.resume()
        eventTimer = timer
    }

    private func stopEventPoller() {
        eventTimer?.cancel()
        eventTimer = nil
    }

    private func handleHostEvent(_ event: String) {
        if event == "viewer_connected" {
            // Re-apply the persisted authorization for every new connection.
            _ = NativeCore.allowControl(prefs.allowControl)
            hostStatus = "远端伙伴设备已接入"
            hostError = false
        } else if event == "viewer_disconnected" {
            // No revoke: authorization stays enabled across sessions.
            hostStatus = prefs.allowControl ? "等待连接 · 允许查看和操作" : "等待连接 · 仅允许查看"
            hostError = false
        } else if event.hasPrefix("file_received:") {
            hostStatus = "已收到文件：" + event.dropFirst("file_received:".count)
        } else if event == "file_failed" {
            hostStatus = "文件接收中断或已存在同名文件。"
            hostError = true
        }
    }

    // MARK: - Viewer

    @MainActor func openView(ticket: String, code: String, useLongCode: Bool) {
        guard !clientBusy, !viewerActive else { return }
        clientBusy = true
        clientError = false
        clientStatus = "正在建立端到端加密会话…"
        connectQueue.async { [weak self] in
            guard let self else { return }
            do {
                let info = try self.ensureViewer().open(ticket: ticket, code: code, longCode: useLongCode)
                Task { @MainActor in
                    self.clientBusy = false
                    self.viewerActive = true
                    self.openedView = info
                    self.clientStatus = info.allowsInput ? "已建立远程控制会话" : "正在观看远端画面"
                    RecentConnectionsStore.shared.record(
                        peer: info.peer, ticket: ticket, number: info.number, name: info.name,
                        watchOnly: false, newLongCode: nil)
                    self.recent = RecentConnectionsStore.shared.entries
                }
            } catch {
                Task { @MainActor in
                    self.clientBusy = false
                    self.clientError = true
                    self.clientStatus = String(describing: error)
                }
            }
        }
    }

    @MainActor func closeView() {
        viewer?.close()
        viewer = nil
        viewerActive = false
        openedView = nil
        clientStatus = "未连接远端设备"
    }

    private func ensureViewer() -> ViewerEngine {
        if let viewer { return viewer }
        let created = ViewerEngine(display: VideoDisplayView(frame: .zero))
        created.onError = { [weak self] message in
            Task { @MainActor in self?.clientStatus = message; self?.clientError = true }
        }
        created.onDisconnect = { [weak self] in
            Task { @MainActor in
                guard let self else { return }
                self.viewerActive = false
                self.openedView = nil
                self.clientStatus = "远端会话已结束"
            }
        }
        viewer = created
        return created
    }

    @MainActor func ping(ticket: String, code: String, useLongCode: Bool) {
        clientBusy = true
        clientStatus = "正在测试加密链路延迟…"
        connectQueue.async { [weak self] in
            do {
                let result = try NativeCore.ping(ticket: ticket, code: code, longCode: useLongCode)
                Task { @MainActor in
                    guard let self else { return }
                    self.clientBusy = false
                    self.clientStatus = "连接验证通过 · 往返延迟 " + result
                    self.clientError = false
                }
            } catch {
                Task { @MainActor in
                    guard let self else { return }
                    self.clientBusy = false
                    self.clientStatus = String(describing: error)
                    self.clientError = true
                }
            }
        }
    }

    @MainActor func sendFile(url: URL, ticket: String, code: String, useLongCode: Bool) {
        clientBusy = true
        clientStatus = "正在加密发送文件…"
        connectQueue.async { [weak self] in
            do {
                let handle = try FileHandle(forReadingFrom: url)
                let size = try FileManager.default.attributesOfItem(atPath: url.path)[.size] as? NSNumber ?? 0
                let result = try NativeCore.sendFileFd(
                    ticket: ticket, code: code, longCode: useLongCode,
                    fd: handle.fileDescriptor, fileName: url.lastPathComponent, fileSize: size.int64Value)
                Task { @MainActor in
                    guard let self else { return }
                    self.clientBusy = false
                    self.clientStatus = "文件传输完成：" + result
                }
            } catch {
                Task { @MainActor in
                    guard let self else { return }
                    self.clientBusy = false
                    self.clientStatus = String(describing: error)
                    self.clientError = true
                }
            }
        }
    }
}
