import AVFoundation

/// Keeps the app process running while this device is shared from the background.
/// iOS suspends an idle app seconds after it leaves the foreground, which would
/// freeze the endpoint that receives the encoder's frames and serves the viewer.
/// A looping, inaudible audio session with the `audio` background mode is what
/// keeps the process alive; it mixes with whatever the device is playing.
enum KeepAlive {
    private static let lock = NSLock()
    private static var player: AVAudioPlayer?

    static func start() {
        lock.locked {
            guard player == nil else { return }
            guard let url = Bundle.main.url(forResource: "silence", withExtension: "wav") else { return }
            let session = AVAudioSession.sharedInstance()
            do {
                try session.setCategory(.playback, mode: .default, options: [.mixWithOthers])
                try session.setActive(true)
                let looping = try AVAudioPlayer(contentsOf: url)
                looping.numberOfLoops = -1
                looping.volume = 0
                guard looping.play() else {
                    try? session.setActive(false, options: .notifyOthersOnDeactivation)
                    return
                }
                player = looping
            } catch {
                try? session.setActive(false, options: .notifyOthersOnDeactivation)
            }
        }
    }

    static func stop() {
        lock.locked {
            guard let looping = player else { return }
            player = nil
            looping.stop()
            try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        }
    }
}
