import SwiftUI

private struct StringsKey: EnvironmentKey {
    static let defaultValue = L10n.current
}

extension EnvironmentValues {
    /// UI text of the language selected in Settings. Views that read it update at once when it changes.
    var strings: Strings {
        get { self[StringsKey.self] }
        set { self[StringsKey.self] = newValue }
    }
}

extension Font {
    /// The bundled art typeface (雅痞-简, PostScript name `YuppySC-Regular`), shipped with
    /// every platform. Scripts it lacks, such as Korean or Cyrillic, fall back to the
    /// system font. The face has a single regular weight; heavier weights are synthesized.
    static func art(_ size: CGFloat, weight: Font.Weight = .regular) -> Font {
        let base = CTFontCreateWithName("YuppySC-Regular" as CFString, size, nil)
        guard weight >= .medium else { return Font(base) }
        if let emboldened = CTFontCreateCopyWithSymbolicTraits(base, size, nil, .traitBold, .traitBold) {
            return Font(emboldened)
        }
        return Font(base)
    }
}

/// Which way the interface may be turned. The viewer locks the device to the remote
/// screen's orientation through it; the app delegate answers iOS from `mask`.
enum OrientationGate {
    private static let lock = NSLock()
    private static var current: UIInterfaceOrientationMask = .all

    static var mask: UIInterfaceOrientationMask { lock.locked { current } }

    /// Turns the interface to `mask` and keeps it there until the next call.
    static func lock(to mask: UIInterfaceOrientationMask) {
        lock.locked { current = mask }
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        for scene in scenes {
            scene.windows.first?.rootViewController?.setNeedsUpdateOfSupportedInterfaceOrientations()
            scene.requestGeometryUpdate(.iOS(interfaceOrientations: mask)) { _ in }
        }
    }
}

/// Keeps the selected language and the text that goes with it.
final class LanguageStore: ObservableObject {
    @Published private(set) var language: AppLanguage = AppLanguage.stored

    var strings: Strings { L10n.strings(for: language) }

    func select(_ language: AppLanguage) {
        AppLanguage.stored = language
        self.language = language
    }
}

final class AppDelegate: NSObject, UIApplicationDelegate {
    func application(_ application: UIApplication,
                     didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]? = nil) -> Bool {
        NetworkController.shared.initialize()
        return true
    }

    func application(_ application: UIApplication, supportedInterfaceOrientationsFor window: UIWindow?) -> UIInterfaceOrientationMask {
        OrientationGate.mask
    }
}

@main
struct NemoDesktopApp: App {
    @UIApplicationDelegateAdaptor(AppDelegate.self) private var appDelegate
    @StateObject private var language = LanguageStore()

    var body: some Scene {
        WindowGroup {
            RootView()
                .environmentObject(language)
                .environment(\.strings, language.strings)
                .tint(Theme.accent)
        }
    }
}
