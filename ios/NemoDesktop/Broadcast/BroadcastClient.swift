import Foundation
import Network

/// The extension's end of the link to the app: a handshake bound to the token from the
/// app group, then messages in both directions. Everything runs on `queue`.
final class BroadcastClient {
    enum LinkError: Error {
        /// The app did not accept the token: it is not sharing, or is sharing afresh.
        case refused
        case timedOut
        case broken(Error?)
    }

    /// Received from the app.
    var onMessage: ((BroadcastLink.Downlink) -> Void)?
    /// The link became unusable after it had been established.
    var onClose: ((LinkError) -> Void)?

    private let queue: DispatchQueue
    private var connection: NWConnection?
    private var inbound = Data()
    private var accepted = false
    private var closed = false
    private var verdictPending: ((LinkError?) -> Void)?
    private var timeout: DispatchWorkItem?
    private var pendingSends = 0

    init(queue: DispatchQueue) {
        self.queue = queue
    }

    /// More frames in flight than this means the app is not keeping up.
    var isCongested: Bool { pendingSends > 6 }

    /// Connects and performs the handshake. `completion` runs on `queue`.
    func connect(port: UInt16, token: [UInt8], completion: @escaping (LinkError?) -> Void) {
        verdictPending = completion
        guard let endpoint = NWEndpoint.Port(rawValue: port) else {
            fail(.refused)
            return
        }
        let connection = NWConnection(host: NWEndpoint.Host(BroadcastLink.host), port: endpoint, using: .tcp)
        self.connection = connection
        let timeout = DispatchWorkItem { [weak self] in self?.fail(.timedOut) }
        self.timeout = timeout
        queue.asyncAfter(deadline: .now() + 5, execute: timeout)

        connection.stateUpdateHandler = { [weak self, weak connection] state in
            guard let self, let connection, connection === self.connection else { return }
            switch state {
            case .ready:
                connection.send(content: BroadcastLink.handshake(token: token), completion: .contentProcessed { [weak self, weak connection] error in
                    guard let self, let connection, connection === self.connection else { return }
                    if let error {
                        self.fail(.broken(error))
                    } else {
                        self.awaitVerdict(connection)
                    }
                })
            case .setup, .preparing, .waiting:
                break
            case let .failed(error):
                self.fail(.broken(error))
            case .cancelled:
                self.fail(.broken(nil))
            @unknown default:
                break
            }
        }
        connection.start(queue: queue)
    }

    private func awaitVerdict(_ connection: NWConnection) {
        connection.receive(minimumIncompleteLength: 1, maximumLength: 1) { [weak self, weak connection] data, _, _, error in
            guard let self, let connection, connection === self.connection else { return }
            guard error == nil, data == Data([1]) else {
                self.fail(.refused)
                return
            }
            self.timeout?.cancel()
            self.accepted = true
            self.verdictPending?(nil)
            self.verdictPending = nil
            self.receiveLoop(connection)
        }
    }

    private func receiveLoop(_ connection: NWConnection) {
        connection.receive(minimumIncompleteLength: 1, maximumLength: 64 * 1024) { [weak self, weak connection] data, _, isComplete, error in
            guard let self, let connection, connection === self.connection else { return }
            if let data, !data.isEmpty {
                inbound.append(data)
                do {
                    while let (message, consumed) = try BroadcastLink.decodeDownlink(inbound) {
                        inbound.removeFirst(consumed)
                        onMessage?(message)
                    }
                    if inbound.isEmpty { inbound = Data() }
                } catch {
                    fail(.broken(nil))
                    return
                }
            }
            if isComplete || error != nil {
                fail(.broken(error))
                return
            }
            self.receiveLoop(connection)
        }
    }

    /// Sends a message; a send failure ends the link.
    func send(_ message: BroadcastLink.Uplink) {
        guard !closed, accepted, let connection else { return }
        pendingSends += 1
        connection.send(content: BroadcastLink.encode(message), completion: .contentProcessed { [weak self, weak connection] error in
            guard let self, let connection, connection === self.connection else { return }
            self.pendingSends = max(0, self.pendingSends - 1)
            if let error { self.fail(.broken(error)) }
        })
    }

    /// Ends the link without reporting it as a failure.
    func close() {
        closed = true
        timeout?.cancel()
        connection?.cancel()
        connection = nil
        verdictPending = nil
    }

    private func fail(_ error: LinkError) {
        guard !closed else { return }
        closed = true
        timeout?.cancel()
        connection?.cancel()
        connection = nil
        if let verdict = verdictPending {
            verdictPending = nil
            verdict(error)
        } else {
            onClose?(error)
        }
    }
}
