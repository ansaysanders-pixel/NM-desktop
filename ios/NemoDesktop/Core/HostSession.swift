import Combine
import Foundation
import Network
import Security

/// This device's side of a screen-sharing session. ReplayKit only runs inside an
/// extension, which captures and encodes but cannot network: the app opens a
/// loopback server here, the extension streams Annex B frames into it, and the
/// pump registers the capture with the network core, publishes the frames and
/// sends the viewer's needs (keyframes, bit rate) back to the encoder.
final class HostSession: ObservableObject {
    static let shared = HostSession()

    struct Report: Equatable {
        var width = 0
        var height = 0
        var fps = 0
        var hardware = true

        /// `880×1920`
        var size: String { "\(width)×\(height)" }
    }

    enum SessionError: Error {
        /// The system random source is unavailable.
        case random
        /// The loopback listener did not come up.
        case listener
        /// The app group is not configured in the signed build.
        case appGroup
    }

    /// Outcome of bringing the listener up, passed from the session queue to the
    /// thread that is waiting in `prepare()`.
    private final class Startup {
        private let lock = NSLock()
        private let signal = DispatchSemaphore(value: 0)
        private var port: UInt16?
        private var settled = false

        /// The port once the listener accepts; nil when it failed or was cancelled.
        /// Only the first answer counts.
        func ready(port: UInt16?) {
            lock.locked {
                guard !settled else { return }
                settled = true
                self.port = port
                signal.signal()
            }
        }

        /// Blocks for up to five seconds.
        func await() -> UInt16? {
            _ = signal.wait(timeout: .now() + 5)
            return lock.locked { port }
        }
    }

    /// The listener is up and the broadcast prompt is waiting for the user.
    @Published private(set) var armed = false
    /// The extension is connected and the capture is registered with the core.
    @Published private(set) var active = false
    /// Size and encoder the extension reported.
    @Published private(set) var report: Report?

    /// True while the extension's capture feeds the endpoint. Safe from any thread,
    /// including the session queue itself.
    var isCapturing: Bool { flagLock.locked { flagCapturing } }

    /// `880×1920` once the extension reported its size.
    var sizeLabel: String? { flagLock.locked { flagSize } }

    private let queue = DispatchQueue(label: "nm.host.session", qos: .userInteractive)
    private let net = NetworkController.shared

    // Confined to `queue` while a listener exists.
    private var listener: NWListener?
    private var connection: NWConnection?
    private var startup: Startup?
    private var token = [UInt8]()
    private var inbound = Data()
    private var accepted = false
    private var isArmed = false
    private var encoderFailed = false
    private var pump: DispatchSourceTimer?
    private var registeredTicket: String?
    private var lastRegisterAttempt: TimeInterval = 0
    private var appliedBitrate = 0
    private var lastViewer: Bool?
    private var currentReport: Report?

    // Mirrors of the two states other threads ask about.
    private let flagLock = NSLock()
    private var flagCapturing = false
    private var flagSize: String?

    private func mirror(capturing: Bool) {
        flagLock.locked {
            flagCapturing = capturing
            if !capturing { flagSize = nil }
        }
    }

    private func mirror(size: String?) {
        flagLock.locked { flagSize = size }
    }

    private init() {}

    /// Opens the loopback listener and hands its port and a fresh token to the
    /// extension through the app group. Blocks until the listener accepts, so
    /// call it off the main thread.
    func prepare() throws {
        stop(notifyNetwork: false, reason: .user)

        var fresh = [UInt8](repeating: 0, count: BroadcastLink.tokenLength)
        guard SecRandomCopyBytes(kSecRandomDefault, fresh.count, &fresh) == errSecSuccess else { throw SessionError.random }
        guard let defaults = BroadcastLink.defaults else { throw SessionError.appGroup }

        let parameters = NWParameters.tcp
        parameters.requiredLocalEndpoint = NWEndpoint.hostPort(host: NWEndpoint.Host(BroadcastLink.host), port: .any)
        parameters.allowLocalEndpointReuse = true
        let listener = try NWListener(using: parameters)
        let probe = Startup()
        self.listener = listener
        self.token = fresh
        self.startup = probe
        listener.newConnectionHandler = { [weak self] connection in self?.accept(connection) }
        listener.stateUpdateHandler = { [weak self] state in self?.listenerChanged(state) }
        listener.start(queue: queue)

        guard let port = probe.await() else {
            stop(notifyNetwork: false, reason: .user)
            throw SessionError.listener
        }
        defaults.set(Int(port), forKey: BroadcastLink.portKey)
        defaults.set(Data(fresh), forKey: BroadcastLink.tokenKey)
        CFPreferencesAppSynchronize(BroadcastLink.appGroup as CFString)

        queue.sync {
            self.startup = nil
            self.isArmed = true
        }
        onMain { self.armed = true }
    }

    private func listenerChanged(_ state: NWListener.State) {
        switch state {
        case .ready:
            startup?.ready(port: listener?.port?.rawValue)
        case .cancelled:
            startup?.ready(port: nil)
        case let .failed(error):
            NSLog("NemoDesktop: broadcast listener failed (\(error.localizedDescription))")
            startup?.ready(port: nil)
            // The extension can no longer reach this device.
            lost()
        case .setup, .waiting:
            break
        @unknown default:
            break
        }
    }

    private func accept(_ connection: NWConnection) {
        // A broadcast that was restarted replaces the connection that went stale.
        connection?.cancel()
        self.connection = connection
        inbound = Data()
        accepted = false
        encoderFailed = false
        connection.stateUpdateHandler = { [weak self, weak connection] state in
            guard let self, let connection, connection === self.connection else { return }
            self.connectionChanged(connection, state)
        }
        connection.start(queue: queue)
        receive(on: connection)
    }

    private func connectionChanged(_ connection: NWConnection, _ state: NWConnection.State) {
        switch state {
        case .ready, .setup, .preparing, .waiting:
            break
        case let .failed(error):
            NSLog("NemoDesktop: broadcast link failed (\(error.localizedDescription))")
            lost()
        case .cancelled:
            lost()
        @unknown default:
            break
        }
    }

    private func receive(on connection: NWConnection) {
        connection.receive(minimumIncompleteLength: 1, maximumLength: 256 * 1024) { [weak self, weak connection] data, _, isComplete, error in
            guard let self, let connection, connection === self.connection else { return }
            if let data, !data.isEmpty {
                inbound.append(data)
                do {
                    try consume()
                } catch {
                    // Bytes that cannot be a message: drop the link; the extension ends its broadcast.
                    connection.cancel()
                    return
                }
            }
            if isComplete || error != nil {
                connection.cancel()
                return
            }
            self.receive(on: connection)
        }
    }

    private func consume() throws {
        while !inbound.isEmpty {
            if !accepted {
                guard inbound.count >= BroadcastLink.handshakeLength else { return }
                let greeting = Data(inbound.prefix(BroadcastLink.handshakeLength))
                inbound.removeFirst(BroadcastLink.handshakeLength)
                // Wrong or stale token: refuse, and leave this session waiting for a proper one.
                guard let connection, BroadcastLink.token(inHandshake: greeting) == token else {
                    rejectHandshake()
                    return
                }
                accepted = true
                connection.send(content: Data([1]), completion: .contentProcessed { _ in })
                startPump()
                continue
            }
            guard let (message, consumed) = try BroadcastLink.decodeUplink(inbound) else {
                if inbound.count > BroadcastLink.maxFrameLength + 4096 { throw BroadcastLink.Failure.malformed }
                return
            }
            inbound.removeFirst(consumed)
            handle(message)
        }
        if inbound.isEmpty { inbound = Data() }
    }

    private func rejectHandshake() {
        guard let connection else { return }
        self.connection = nil
        connection.send(content: Data([0]), completion: .contentProcessed { _ in })
        // Let the refusal reach the extension before the link closes.
        queue.asyncAfter(deadline: .now() + 0.5) { connection.cancel() }
    }

    private func handle(_ message: BroadcastLink.Uplink) {
        switch message {
        case let .format(width, height, fps, hardware):
            if registeredTicket != nil, let report = currentReport, report.width != width || report.height != height {
                // An open session is bound to the size it started with.
                lost(reason: .orientation)
                return
            }
            let updated = Report(width: width, height: height, fps: fps, hardware: hardware)
            currentReport = updated
            mirror(size: updated.size)
            onMain { self.report = updated }
            net.captureFormat(updated)
        case let .frame(pts, keyframe, data):
            guard registeredTicket != nil else { return }
            let published = NativeCore.publishVideo(data, pts: pts > 0 ? UInt64(pts) : 0, keyframe: keyframe)
            if !published, let connection {
                connection.send(content: BroadcastLink.encode(.keyframe), completion: .contentProcessed { _ in })
            }
        case let .stats(fps, bitrate):
            guard registeredTicket != nil else { return }
            net.captureStats(size: sizeLabel ?? "", fps: fps, bitrate: bitrate)
        case .encoderError:
            encoderFailed = true
        }
    }

    // MARK: - Pump

    private func startPump() {
        pump?.cancel()
        appliedBitrate = 0
        lastViewer = nil
        lastRegisterAttempt = 0
        let timer = DispatchSource.makeTimerSource(queue: queue)
        timer.schedule(deadline: .now(), repeating: .milliseconds(5), leeway: .milliseconds(2))
        timer.setEventHandler { [weak self] in self?.tick() }
        timer.resume()
        pump = timer
    }

    /// Two hundred times a second: keep the capture registered with the current
    /// endpoint and forward what the viewer needs.
    private func tick() {
        let state = net.current.status
        if state.running, !state.ticket.isEmpty, state.ticket != registeredTicket {
            // The extension reports its size before its first frame; retry until it does.
            if let report = currentReport, ProcessInfo.processInfo.systemUptime - lastRegisterAttempt >= 0.25 {
                lastRegisterAttempt = ProcessInfo.processInfo.systemUptime
                if NativeCore.beginCapture(width: report.width, height: report.height) {
                    registeredTicket = state.ticket
                    mirror(capturing: true)
                    lastViewer = nil
                    onMain { self.active = true }
                    net.captureBegun(size: report.size)
                }
            }
        } else if !state.running {
            registeredTicket = nil
            mirror(capturing: false)
        }
        guard registeredTicket != nil, let connection else { return }

        if NativeCore.takeKeyframeRequest() {
            connection.send(content: BroadcastLink.encode(.keyframe), completion: .contentProcessed { _ in })
        }
        let bitrate = NativeCore.targetBitrate()
        if (100_000...100_000_000).contains(bitrate), bitrate != appliedBitrate {
            connection.send(content: BroadcastLink.encode(.bitrate(bitrate)), completion: .contentProcessed { _ in })
            appliedBitrate = bitrate
        }
        let viewer = NativeCore.hasViewer()
        if viewer != lastViewer {
            connection.send(content: BroadcastLink.encode(.viewer(viewer)), completion: .contentProcessed { _ in })
            lastViewer = viewer
        }
        // iOS never allows remote input; keep the core's input queue from filling with resets.
        var discarded = 0
        while discarded < 32, NativeCore.pollControl() != nil { discarded += 1 }
    }

    // MARK: - Teardown

    /// Ends sharing this device. With `notifyNetwork`, the endpoint is stopped the
    /// way it is when the broadcast ends on its own.
    func stop(notifyNetwork: Bool, reason: CaptureStopReason) {
        queue.sync {
            tearDown(sendStop: true)
            isArmed = false
        }
        publishStopped()
        if notifyNetwork { net.onCaptureStopped(reason) }
    }

    /// The extension or the listener went away without being asked to.
    private func lost(reason: CaptureStopReason? = nil) {
        guard isArmed || accepted else { return }
        let cause = reason ?? (encoderFailed ? .encoder : .system)
        tearDown(sendStop: false)
        isArmed = false
        publishStopped()
        net.onCaptureStopped(cause)
    }

    private func publishStopped() {
        onMain {
            self.armed = false
            self.active = false
            self.report = nil
        }
    }

    private func tearDown(sendStop: Bool) {
        pump?.cancel()
        pump = nil
        startup?.ready(port: nil)
        startup = nil
        if let connection {
            if sendStop {
                // Give the extension a moment to end its broadcast cleanly before the link closes.
                connection.send(content: BroadcastLink.encode(.stop), completion: .contentProcessed { _ in })
                queue.asyncAfter(deadline: .now() + 0.5) { connection.cancel() }
            } else {
                connection.cancel()
            }
        }
        connection = nil
        listener?.cancel()
        listener = nil
        if let ticket = registeredTicket, net.current.status.ticket == ticket { NativeCore.endCapture() }
        registeredTicket = nil
        mirror(capturing: false)
        BroadcastLink.defaults?.removeObject(forKey: BroadcastLink.portKey)
        BroadcastLink.defaults?.removeObject(forKey: BroadcastLink.tokenKey)
        CFPreferencesAppSynchronize(BroadcastLink.appGroup as CFString)
        inbound = Data()
        accepted = false
        encoderFailed = false
        currentReport = nil
        mirror(size: nil)
    }
}
