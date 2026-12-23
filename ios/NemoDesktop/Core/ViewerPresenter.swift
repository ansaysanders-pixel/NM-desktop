import Combine
import Foundation

/// The one viewer window. SwiftUI presents it as long as `session` is set.
final class ViewerPresenter: ObservableObject {
    struct Session: Identifiable {
        let id = UUID()
        let width: Int
        let height: Int
        let allowControl: Bool
        let remoteName: String
    }

    static let shared = ViewerPresenter()

    @Published private(set) var session: Session?

    private init() {}

    /// Opens the viewer, as soon as the view session is established.
    func open(width: Int, height: Int, allowControl: Bool, remoteName: String) {
        onMain {
            self.session = Session(width: width, height: height, allowControl: allowControl, remoteName: remoteName)
        }
    }

    /// Takes the viewer window down; the caller follows with `closed()`.
    func dismiss() {
        onMain { self.session = nil }
    }

    /// The viewer window is gone: release the session and report it to the network state.
    func closed() {
        NetworkController.shared.viewerClosed()
    }
}
