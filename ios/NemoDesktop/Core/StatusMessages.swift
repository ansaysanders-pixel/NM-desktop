import Foundation

/// Why this device stopped being shared.
enum CaptureStopReason: Equatable {
    /// The user tapped Stop in the app.
    case user
    /// The broadcast ended outside the app: the system, the recording indicator or a stalled extension.
    case system
    /// The extension could not keep encoding the screen.
    case encoder
    /// The screen changed size or scope, which an open session cannot follow.
    case orientation

    var isError: Bool { self != .user }
}

/// What the "This device" card reports. A value rather than finished text, so it
/// follows the language the user selects in Settings; `text` is resolved on display.
enum HostMessage: Equatable {
    case idle
    case codeInvalid
    case preparing
    /// The endpoint is up; the screen capture still has to be started.
    case waitingBroadcast
    case waitingViewer
    case viewerConnected
    case broadcastWaiting(size: String)
    case broadcastViewer(size: String, fps: Double, bitrate: Int)
    case fileReceived(name: String, saved: SavedLocation)
    case fileFailed
    case sharedStopped
    case updatingLong
    case longInvalid
    case longUpdateFailed
    case longOn
    case longOff
    case stopped(CaptureStopReason)
    case startFailed

    var isError: Bool {
        switch self {
        case .codeInvalid, .fileFailed, .longInvalid, .longUpdateFailed, .startFailed: return true
        case let .stopped(reason): return reason.isError
        default: return false
        }
    }

    /// True while this device accepts viewers.
    var isOnline: Bool {
        switch self {
        case .waitingViewer, .viewerConnected, .broadcastWaiting, .broadcastViewer: return true
        default: return false
        }
    }

    func text(_ s: Strings) -> String {
        switch self {
        case .idle: return s.statusHostIdle
        case .codeInvalid: return s.noticeCodeInvalid
        case .preparing: return s.hostPreparingEndpoint
        case .waitingBroadcast: return s.broadcastWaiting
        case .waitingViewer: return s.hostWaitingView
        case .viewerConnected: return s.hostViewerConnected
        case let .broadcastWaiting(size): return s.broadcastWaitingViewer(size)
        case let .broadcastViewer(size, fps, bitrate): return s.broadcastViewerConnected(size, fps, bitrate)
        case let .fileReceived(name, saved): return s.hostFileReceived(note: saved.note(name, s))
        case .fileFailed: return s.hostFileFailed
        case .sharedStopped: return s.hostSharedStopped
        case .updatingLong: return s.hostUpdatingLong
        case .longInvalid: return s.noticeLongCodeInvalid
        case .longUpdateFailed: return s.hostMsgLongCodeUpdateFailed
        case .longOn: return s.hostMsgLongCodeOn
        case .longOff: return s.hostMsgLongCodeOff
        case .startFailed: return s.hostStartFailed
        case let .stopped(reason):
            switch reason {
            case .user: return s.statusHostIdle
            case .system: return s.broadcastStoppedBySystem
            case .encoder: return s.broadcastEncodeInterrupted
            case .orientation: return s.broadcastOrientationChanged
            }
        }
    }
}

/// Why an outgoing connection did not happen.
enum OutgoingFailure: Equatable {
    case ambiguousNumber
    case firstConnection
    case staleTicket
    case invalidTarget
    case ticketInvalid
    case codeRejected
    case rememberedRejected
    /// The code entered in the prompt is malformed: `.long` needs 8…32, `.temporary` 6…32 characters.
    case malformedCode(long: Bool)
    case fileTooLarge
    case fileNameLong
    case fileUnreadable
    case sendFailed
    case connectFailed

    func text(_ s: Strings) -> String {
        switch self {
        case .ambiguousNumber: return s.noticeAmbiguousNumber
        case .firstConnection: return s.noticeFirstConnection
        case .staleTicket: return s.noticeStaleTicket
        case .invalidTarget: return s.noticeInvalidTarget
        case .ticketInvalid: return s.noticeTicketInvalid
        case .codeRejected: return s.noticeCodeRejected
        case .rememberedRejected: return s.noticeRememberedRejected
        case let .malformedCode(long): return long ? s.noticeLongCodeFormat : s.noticeTempCodeFormat
        case .fileTooLarge: return s.errorFileTooLarge
        case .fileNameLong: return s.errorFileNameLong
        case .fileUnreadable: return s.errorFileUnreadable
        case .sendFailed: return s.noticeSendFailed
        case .connectFailed: return s.noticeConnectFailed
        }
    }
}

/// What the partner card reports about the last outgoing request.
enum ClientMessage: Equatable {
    case idle
    case verifying
    case pinging
    case sending
    case openingWatch
    case connecting
    case pingOk(String)
    case fileSent(String)
    case watching
    case controlOpen
    case sessionEnded
    case failed(OutgoingFailure)

    var isError: Bool {
        if case .failed = self { return true }
        return false
    }

    func text(_ s: Strings) -> String {
        switch self {
        case .idle: return s.statusClientIdle
        case .verifying: return s.clientVerifying
        case .pinging: return s.clientPinging
        case .sending: return s.clientSending
        case .openingWatch: return s.clientOpeningWatch
        case .connecting: return s.clientConnecting
        case let .pingOk(latency): return s.clientPingOk(latency: latency)
        case let .fileSent(name): return s.clientFileSent(name: name)
        case .watching: return s.clientWatching
        case .controlOpen: return s.clientControlOpen
        case .sessionEnded: return s.clientSessionEnded
        case let .failed(reason): return reason.text(s)
        }
    }
}

/// A notice from the UI itself — the clipboard, the share sheet — shown on the
/// "This device" card until the next action replaces it.
enum LocalNotice: Equatable {
    case customFolderEnabled
    case receiveEnabled
    case ticketMissing
    case copiedDeviceId
    case copiedTempCode
    case copiedTicket
    case copiedTicketShort

    var isError: Bool { self == .ticketMissing }

    func text(_ s: Strings) -> String {
        switch self {
        case .customFolderEnabled: return s.noticeCustomFolderEnabled
        case .receiveEnabled: return s.noticeReceiveEnabled
        case .ticketMissing: return s.noticeTicketMissing
        case .copiedDeviceId: return s.copiedDeviceId
        case .copiedTempCode: return s.copiedTempCode
        case .copiedTicket: return s.copiedTicket
        case .copiedTicketShort: return s.copiedTicketShort
        }
    }
}
