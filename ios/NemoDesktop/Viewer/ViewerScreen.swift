import SwiftUI

/// The viewer window inside SwiftUI's full-screen cover.
struct ViewerScreen: UIViewControllerRepresentable {
    let session: ViewerPresenter.Session
    let onClose: () -> Void

    func makeUIViewController(context: Context) -> ViewerViewController {
        ViewerViewController(session: session, onClose: onClose)
    }

    func updateUIViewController(_ controller: ViewerViewController, context: Context) {}
}
