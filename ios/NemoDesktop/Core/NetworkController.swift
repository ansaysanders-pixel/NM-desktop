import Combine
import Foundation
import Security

/// A file picked for sending, held open until the transfer starts or the request is dropped.
final class PendingSendFile {
    private let lock = NSLock()
    private var stored: PreparedSendFile?

    init(_ file: PreparedSendFile) { stored = file }

    /// Hands the descriptor to the core, which closes it.
    func take() -> PreparedSendFile? {
        lock.locked {
            let file = stored
            stored = nil
            return file
        }
    }

    func close() {
        if let file = take() { close(file.fd) }
    }

    deinit { close() }
}

extension PendingSendFile: Equatable {
    static func == (lhs: PendingSendFile, rhs: PendingSendFile) -> Bool { lhs === rhs }
}

/// A connection that waits for the partner's code.
struct PendingAuthPrompt: Equatable {
    let id = UUID()
    var mode: NetworkController.OutgoingMode
    var ticket: String
    var peer: String
    /// Set when the request is a file transfer; released when the prompt is dropped.
    var sendFile: PendingSendFile?
    /// Whether a long code entered here is saved for this partner after connecting.
    var remembersLongCode: Bool
    var errorHint: OutgoingFailure?
}

/// The endpoint, the outgoing connection flow and the host state — the iOS form of
/// Android's `Network`. One lock guards the state; callers change it with `update`
/// and the `@Published` mirrors follow on the main thread in the same order.
final class NetworkController: ObservableObject {
    static let shared = NetworkController()

    struct Status: Equatable {
        /// The endpoint accepts connections.
        var running = false
        var busy = false
        var viewerOpen = false
        var ticket = ""
        var hostMessage = HostMessage.idle
        var clientMessage = ClientMessage.idle
    }

    enum OutgoingMode: String {
        case ping, send, watch, remote
    }

    /// Everything the UI shows, always read as one consistent value.
    struct Snapshot {
        var revision = 0
        var status = Status()
        var code = NetworkController.generateCode()
        var longConfigured = false
        var prompt: PendingAuthPrompt?
    }

    @Published private(set) var status = Status()
    @Published private(set) var verificationCode = NetworkController.generateCode()
    @Published private(set) var longConfigured = false
    @Published private(set) var authPrompt: PendingAuthPrompt?

    /// The state right now. Safe from any thread.
    var current: Snapshot { lock.locked { inner } }

    private let lock = NSRecursiveLock()
    private var inner = Snapshot()
    private var shownRevision = 0
    private let work = DispatchQueue(label: "nm.network.work", qos: .userInitiated)
    private let eventQueue = DispatchQueue(label: "nm.network.events", qos: .utility)
    private var eventTimer: DispatchSourceTimer?
    private let recent = RecentConnectionsStore.shared
    private let files = FileTransferStore.shared

    private init() {
        verificationCode = inner.code
    }

    // MARK: - State

    /// Changes the state when `condition` holds, and says whether it did.
    @discardableResult
    private func update(where condition: (inout Snapshot) -> Bool = { _ in true }, _ change: (inout Snapshot) -> Void) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        guard condition(&inner) else { return false }
        change(&inner)
        inner.revision += 1
        let snapshot = inner
        // Enqueued under the lock, so the main thread applies snapshots in order.
        onMain { self.show(snapshot) }
        return true
    }

    private func show(_ snapshot: Snapshot) {
        guard snapshot.revision > shownRevision else { return }
        shownRevision = snapshot.revision
        if status != snapshot.status { status = snapshot.status }
        if verificationCode != snapshot.code { verificationCode = snapshot.code }
        if longConfigured != snapshot.longConfigured { longConfigured = snapshot.longConfigured }
        if authPrompt != snapshot.prompt { authPrompt = snapshot.prompt }
    }

    // MARK: - Setup

    func initialize() {
        files.ensureLoaded()
        recent.ensureLoaded()
        readLongState()
    }

    private func readLongState() {
        let configured = LongCodeStore.exists()
        update { $0.longConfigured = configured }
    }

    /// The name partners see for this device.
    static var localDeviceName: String { DeviceModel.localName }

    static func validCode(_ code: String) -> Bool { Format.alnum(code, min: 6, max: 32) }
    static func validLongCode(_ code: String) -> Bool { Format.alnum(code, min: 8, max: 32) }

    /// `123 456 7890`, or the reading note before the number is known.
    static func formatDeviceId(_ raw: String?) -> String {
        guard let raw, !raw.isEmpty else { return L10n.current.deviceReading }
        return RecentEntry.formattedDeviceId(raw)
    }

    private static func generateCode() -> String {
        let alphabet = Array("ABCDEFGHJKLMNPQRSTUVWXYZ23456789")
        var random = [UInt8](repeating: 0, count: 8)
        guard SecRandomCopyBytes(kSecRandomDefault, random.count, &random) == errSecSuccess else {
            return String(UUID().uuidText.filter(\.isHexDigit).prefix(8)).uppercased()
        }
        return random.map { alphabet[Int($0 & 31)] }.joined()
    }

    /// Replaces the temporary code with `value`, or with a fresh random one. Fails
    /// silently while this device is shared or a request is running.
    func changeCode(_ value: String?) {
        update(where: { !$0.status.busy && !HostSession.shared.isCapturing }) { inner in
            inner.code = value.map { String($0.prefix(32)) } ?? Self.generateCode()
        }
    }

    // MARK: - Endpoint

    /// Makes sure the endpoint is running. With `forceFreshHost` a running endpoint
    /// that no viewer depends on is replaced, so this device starts from a new ticket.
    private func ensureEndpoint(code: String, forceFreshHost: Bool) throws {
        files.ensureLoaded()
        if current.status.running {
            if !forceFreshHost || current.status.viewerOpen {
                _ = NativeCore.setReceiveDir(files.activeNativeReceiveDir())
                return
            }
            HostSession.shared.stop(notifyNetwork: false, reason: .user)
            shutdownEndpoint()
            update { inner in
                inner.status.running = false
                inner.status.ticket = ""
            }
        }
        var effective = code
        if !Self.validCode(effective) {
            effective = Self.generateCode()
            update { $0.code = effective }
        }
        let deviceId = DeviceNumber.read() ?? "0"
        let receiveDir = files.activeNativeReceiveDir()
        let key = try IdentityStore.loadOrCreate()
        let credential = try LongCodeStore.read()
        let ticket = try NativeCore.start(identity: key, code: effective, longCode: credential, deviceId: deviceId,
                                          deviceName: Self.localDeviceName, receiveDir: receiveDir)
        guard RecentConnectionsStore.validTicket(ticket) else {
            try? NativeCore.stop()
            throw CoreError.failed("endpoint returned an invalid ticket")
        }
        update { inner in
            inner.status.running = true
            inner.status.ticket = ticket
        }
        startEventPoller()
    }

    /// Applies a change of the receive folder to the running endpoint right away.
    func applyReceiveSetting() {
        guard current.status.running else { return }
        work.async { _ = NativeCore.setReceiveDir(self.files.activeNativeReceiveDir()) }
    }

    /// Stops the endpoint without touching the screen capture, which must be ended separately.
    private func shutdownEndpoint() {
        stopEventPoller()
        try? NativeCore.stop()
        KeepAlive.stop()
    }

    // MARK: - This device as the controlled end

    /// Opens this device for connections: a fresh endpoint, then the system broadcast
    /// prompt. The screen is only captured after the user confirms that prompt.
    func startHost() {
        var accepted = false
        update(where: { !$0.status.busy }) { inner in
            guard Self.validCode(inner.code) else {
                inner.status.hostMessage = .codeInvalid
                return
            }
            accepted = true
            inner.status.busy = true
            inner.status.hostMessage = .preparing
        }
        guard accepted else { return }
        let code = current.code
        work.async { self.startHost(code: code) }
    }

    private func startHost(code: String) {
        do {
            try ensureEndpoint(code: code, forceFreshHost: true)
            try HostSession.shared.prepare()
            KeepAlive.start()
            update { inner in
                inner.status.busy = false
                inner.status.hostMessage = .waitingBroadcast
            }
        } catch {
            HostSession.shared.stop(notifyNetwork: false, reason: .user)
            shutdownEndpoint()
            update { inner in
                inner.status.running = false
                inner.status.ticket = ""
                inner.status.busy = false
                inner.status.hostMessage = .startFailed
            }
        }
    }

    /// Stops sharing this device and closes the endpoint.
    func stopHost() {
        HostSession.shared.stop(notifyNetwork: true, reason: .user)
    }

    /// The screen capture ended, for `reason`.
    func onCaptureStopped(_ reason: CaptureStopReason) {
        let stopEndpoint: Bool = update(where: { inner in
            if !inner.status.running {
                inner.status.hostMessage = reason == .user ? .idle : .stopped(reason)
                return false
            }
            if inner.status.viewerOpen || inner.status.busy {
                // A session of this own device's is still using the endpoint.
                inner.status.hostMessage = .sharedStopped
                return false
            }
            inner.status.busy = true
            return true
        }) { _ in }
        if stopEndpoint {
            work.async {
                self.shutdownEndpoint()
                self.update { inner in
                    inner.status.running = false
                    inner.status.ticket = ""
                    inner.status.busy = false
                    inner.status.hostMessage = reason == .user ? .idle : .stopped(reason)
                }
            }
        } else {
            KeepAlive.stop()
        }
    }

    // MARK: - Host events and capture status

    private func startEventPoller() {
        lock.locked {
            guard eventTimer == nil else { return }
            let timer = DispatchSource.makeTimerSource(queue: eventQueue)
            timer.schedule(deadline: .now() + 0.05, repeating: 0.24, leeway: .milliseconds(50))
            timer.setEventHandler { [weak self] in self?.drainHostEvents() }
            timer.resume()
            eventTimer = timer
        }
    }

    private func stopEventPoller() {
        lock.locked {
            eventTimer?.cancel()
            eventTimer = nil
        }
    }

    private func drainHostEvents() {
        guard current.status.running else { return }
        while let event = NativeCore.pollHostEvent() { handleHostEvent(event) }
    }

    private func handleHostEvent(_ event: String) {
        let session = HostSession.shared
        switch event {
        case "viewer_connected":
            update { inner in
                inner.status.hostMessage = .viewerConnected
            }
        case "viewer_disconnected":
            if session.isCapturing {
                update { inner in
                    inner.status.hostMessage = session.sizeLabel.map(HostMessage.broadcastWaiting) ?? .waitingViewer
                }
            }
        case "file_failed":
            update { inner in
                inner.status.hostMessage = .fileFailed
            }
        default:
            guard event.hasPrefix("file_received:") else { return }
            let rest = String(event.dropFirst("file_received:".count))
            var fileName = rest
            if let separator = rest.firstIndex(of: ":"), separator > rest.startIndex {
                fileName = String(rest[rest.index(after: separator)...])
            }
            let received = files.exportReceivedFile(fileName)
            update { inner in
                inner.status.hostMessage = .fileReceived(name: received.name, saved: received.location)
            }
        }
    }

    /// The capture is registered with the endpoint and waiting for a viewer.
    func captureBegun(size: String) {
        update { inner in
            inner.status.hostMessage = .broadcastWaiting(size: size)
        }
    }

    func captureFormat(_ report: HostSession.Report) {
        update { inner in
            inner.status.hostMessage = .broadcastWaiting(size: report.size)
        }
    }

    /// Sent by the encoder once a second while a viewer is receiving.
    func captureStats(size: String, fps: Double, bitrate: Int) {
        update { inner in
            inner.status.hostMessage = .broadcastViewer(size: size, fps: fps, bitrate: bitrate)
        }
    }

    // MARK: - Long code

    /// Sets the long code (`code`), or turns it off (nil).
    func manageLong(_ code: String?) {
        var accepted = false
        update(where: { !$0.status.busy && !HostSession.shared.isCapturing }) { inner in
            if let code, !Self.validLongCode(code) {
                inner.status.hostMessage = .longInvalid
                return
            }
            accepted = true
            inner.status.busy = true
            inner.status.hostMessage = .updatingLong
        }
        guard accepted else { return }
        work.async {
            if self.current.status.running && !self.current.status.viewerOpen {
                // A changed credential needs a restarted endpoint.
                HostSession.shared.stop(notifyNetwork: false, reason: .user)
                self.shutdownEndpoint()
                self.update { inner in
                    inner.status.running = false
                    inner.status.ticket = ""
                }
            }
            if let code {
                let saved = NativeCore.deriveLong(code).map { (try? LongCodeStore.save($0)) != nil } ?? false
                self.readLongState()
                self.update { inner in
                    inner.status.hostMessage = saved ? .longOn : .longUpdateFailed
                }
            } else {
                let cleared = (try? LongCodeStore.clear()) != nil
                self.readLongState()
                self.update { inner in
                    inner.status.hostMessage = cleared ? .longOff : .longUpdateFailed
                }
            }
            self.update { inner in inner.status.busy = false }
        }
    }

    // MARK: - Outgoing connections

    func dismissAuthPrompt() {
        update { inner in
            inner.prompt?.sendFile?.close()
            inner.prompt = nil
        }
    }

    /// Shows why a request was refused before it reached the network.
    func reportClientFailure(_ failure: OutgoingFailure) {
        update { inner in inner.status.clientMessage = .failed(failure) }
    }

    /// Starts an outgoing request for `rawTarget`, a saved entry (`selection`) or both.
    /// A file picked for a transfer rides along in `sendFile`.
    func initiateOutgoing(rawTarget: String, mode: OutgoingMode, selection: RecentEntry? = nil, sendFile: PendingSendFile? = nil) {
        var chosen = selection
        var target = rawTarget.trimmingCharacters(in: .whitespacesAndNewlines)
        let state = current.status
        if state.busy || state.viewerOpen {
            sendFile?.close()
            return
        }

        func drop(_ failure: OutgoingFailure) {
            sendFile?.close()
            update { inner in inner.status.clientMessage = .failed(failure) }
        }

        let digits = target.replacingOccurrences(of: " ", with: "").replacingOccurrences(of: "-", with: "")
        if chosen == nil && RecentConnectionsStore.validNumber(digits) {
            let (found, ambiguous) = recent.findByNumber(digits)
            if ambiguous {
                drop(.ambiguousNumber)
                return
            }
            guard let found else {
                drop(.firstConnection)
                return
            }
            chosen = found
        }
        if let entry = chosen {
            guard let ticket = entry.ticket else {
                drop(.staleTicket)
                return
            }
            target = ticket
        }
        guard RecentConnectionsStore.validTicket(target) else {
            drop(.invalidTarget)
            return
        }

        update { inner in
            inner.status.busy = true
            inner.status.clientMessage = .verifying
        }
        work.async {
            let peer = (try? NativeCore.ticketPeer(target)) ?? ""
            if !RecentConnectionsStore.validPeer(peer) || chosen.map({ $0.peer != peer }) == true {
                sendFile?.close()
                self.update { inner in
                    inner.status.busy = false
                    inner.status.clientMessage = .failed(.ticketInvalid)
                }
                return
            }
            let remembered = self.recent.readCode(self.recent.find(peer))
            self.update { inner in inner.status.busy = false }
            if let remembered {
                self.executeOutgoing(mode: mode, ticket: target, peer: peer, code: remembered,
                                     useLong: true, usedRemembered: true, sendFile: sendFile)
            } else {
                self.update { inner in
                    inner.prompt = PendingAuthPrompt(mode: mode, ticket: target, peer: peer, sendFile: sendFile,
                                                     remembersLongCode: mode == .remote || mode == .watch)
                }
            }
        }
    }

    func submitAuthPrompt(code: String, useLong: Bool) {
        guard let prompt = current.prompt else { return }
        let valid = useLong ? Self.validLongCode(code) : Self.validCode(code)
        guard valid else {
            update { inner in
                guard inner.prompt != nil else { return }
                inner.prompt?.errorHint = .malformedCode(long: useLong)
            }
            return
        }
        update { inner in inner.prompt = nil }
        executeOutgoing(mode: prompt.mode, ticket: prompt.ticket, peer: prompt.peer, code: code,
                        useLong: useLong, usedRemembered: false, sendFile: prompt.sendFile)
    }

    private func executeOutgoing(mode: OutgoingMode, ticket: String, peer: String, code: String,
                                 useLong: Bool, usedRemembered: Bool, sendFile: PendingSendFile?) {
        if current.status.busy {
            sendFile?.close()
            return
        }
        let progress: ClientMessage
        switch mode {
        case .ping: progress = .pinging
        case .send: progress = .sending
        case .watch: progress = .openingWatch
        case .remote: progress = .connecting
        }
        update { inner in
            inner.status.busy = true
            inner.status.clientMessage = progress
        }
        work.async {
            var opened = false
            var rejected = false
            var failure: OutgoingFailure?
            do {
                try self.ensureEndpoint(code: self.current.code, forceFreshHost: false)
                switch mode {
                case .ping:
                    let latency = try NativeCore.ping(ticket: ticket, code: code, longCode: useLong)
                    guard Format.latency(latency) else { throw CoreError.failed("invalid latency") }
                    self.update { inner in inner.status.clientMessage = .pingOk(latency) }

                case .send:
                    guard let file = sendFile?.take() else { throw CoreError.failed("no file selected") }
                    _ = try NativeCore.sendFileFd(ticket: ticket, code: code, longCode: useLong, fd: file.fd,
                                                  fileName: file.name, fileSize: file.size)
                    self.update { inner in inner.status.clientMessage = .fileSent(file.name) }

                case .remote, .watch:
                    let watchOnly = mode == .watch
                    let view = try NativeCore.openView(ticket: ticket, code: code, longCode: useLong)
                    opened = true
                    let remotePeer = view.peer.isEmpty ? peer : view.peer
                    _ = self.recent.record(peer: remotePeer, ticket: ticket, number: view.number, name: view.name,
                                           watchOnly: watchOnly, newLongCode: useLong && !usedRemembered ? code : nil)
                    self.update { inner in
                        inner.status.viewerOpen = true
                        inner.status.clientMessage = watchOnly ? .watching : .controlOpen
                    }
                    ViewerPresenter.shared.open(width: view.width, height: view.height,
                                                allowControl: view.allowsInput && !watchOnly, remoteName: view.name ?? "")
                }
            } catch CoreError.authRejected {
                rejected = true
            } catch let CoreError.failed(message) {
                // The core's own reasons for refusing a file are the two the user can act on.
                if message.contains("1 GiB") {
                    failure = .fileTooLarge
                } else if message.contains("name") {
                    failure = .fileNameLong
                } else {
                    failure = mode == .send ? .sendFailed : .connectFailed
                }
            } catch {
                failure = mode == .send ? .sendFailed : .connectFailed
            }

            if rejected {
                if usedRemembered {
                    self.recent.forgetCode(peer: peer)
                    self.update { inner in
                        inner.status.clientMessage = .failed(.rememberedRejected)
                        inner.prompt = PendingAuthPrompt(mode: mode, ticket: ticket, peer: peer, sendFile: sendFile,
                                                         remembersLongCode: mode == .remote || mode == .watch,
                                                         errorHint: .rememberedRejected)
                    }
                } else {
                    sendFile?.close()
                    self.update { inner in inner.status.clientMessage = .failed(.codeRejected) }
                }
            } else if let failure {
                if opened { try? NativeCore.closeView() }
                sendFile?.close()
                self.update { inner in
                    inner.status.viewerOpen = false
                    inner.status.clientMessage = .failed(failure)
                }
            }
            self.update { inner in inner.status.busy = false }
        }
    }

    /// The viewer window closed. An endpoint that nobody else uses is stopped.
    func viewerClosed() {
        let sharing = HostSession.shared.isCapturing
        update { inner in
            inner.status.viewerOpen = false
            inner.status.clientMessage = .sessionEnded
        }
        let state = current.status
        guard !sharing, state.running, !state.busy else { return }
        work.async {
            HostSession.shared.stop(notifyNetwork: false, reason: .user)
            self.shutdownEndpoint()
            self.update { inner in
                inner.status.running = false
                inner.status.ticket = ""
            }
        }
    }
}
