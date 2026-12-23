import Foundation

/// Languages the UI ships in. The raw value is the localization folder of its String Catalog.
enum AppLanguage: String, CaseIterable, Identifiable {
    case system
    case english = "en"
    case simplifiedChinese = "zh-Hans"
    case traditionalChinese = "zh-Hant"
    case japanese = "ja"
    case korean = "ko"
    case german = "de"
    case french = "fr"
    case spanish = "es"
    case russian = "ru"
    case portugueseBrazil = "pt-BR"

    static let storedKey = "app_language"

    var id: String { rawValue }

    /// Name written in the language itself, so every menu lists it the same way.
    /// Empty for "system", whose label is the one localized entry of the menu.
    var autonym: String {
        switch self {
        case .system: return ""
        case .english: return "English"
        case .simplifiedChinese: return "简体中文"
        case .traditionalChinese: return "繁體中文"
        case .japanese: return "日本語"
        case .korean: return "한국어"
        case .german: return "Deutsch"
        case .french: return "Français"
        case .spanish: return "Español"
        case .russian: return "Русский"
        case .portugueseBrazil: return "Português (Brasil)"
        }
    }

    /// Language chosen in Settings. Mirrored into the app group so the broadcast
    /// extension reports errors in the same language.
    static var stored: AppLanguage {
        get {
            let raw = UserDefaults.standard.string(forKey: storedKey)
                ?? BroadcastLink.defaults?.string(forKey: BroadcastLink.languageKey)
            return AppLanguage(rawValue: raw ?? "") ?? .system
        }
        set {
            if newValue == .system {
                UserDefaults.standard.removeObject(forKey: storedKey)
            } else {
                UserDefaults.standard.set(newValue.rawValue, forKey: storedKey)
            }
            BroadcastLink.defaults?.set(newValue.rawValue, forKey: BroadcastLink.languageKey)
        }
    }
}

/// Loads UI text for any shipped language regardless of the system language, so the
/// user can switch languages in the app and see the change without restarting.
enum L10n {
    private static let lock = NSLock()
    private static var cache: [String: Strings] = [:]
    private static let tables = ["Localizable"]
    private static let development = "zh-Hans"

    /// Text of the language selected in Settings (or the device language). Safe from any thread.
    static var current: Strings { strings(for: AppLanguage.stored) }

    static func strings(for language: AppLanguage) -> Strings { strings(code: code(for: language)) }

    /// Catalog folder that serves `language`.
    static func code(for language: AppLanguage) -> String {
        if language != .system { return language.rawValue }
        for preferred in Locale.preferredLanguages {
            if let shipped = match(preferred) { return shipped }
        }
        return AppLanguage.english.rawValue
    }

    /// Maps a language tag such as `zh-Hant-TW`, `pt-BR` or `de-DE` to a shipped catalog.
    static func match(_ tag: String) -> String? {
        let subtags = tag.lowercased().replacingOccurrences(of: "_", with: "-").split(separator: "-").map(String.init)
        guard let base = subtags.first else { return nil }
        if base == "zh" {
            let traditional = subtags.contains { ["hant", "tw", "hk", "mo"].contains($0) }
            return (traditional ? AppLanguage.traditionalChinese : AppLanguage.simplifiedChinese).rawValue
        }
        if base == "pt" { return AppLanguage.portugueseBrazil.rawValue }
        return AppLanguage.allCases.first { $0 != .system && $0.rawValue.lowercased().hasPrefix(base) }?.rawValue
    }

    static func strings(code: String) -> Strings {
        if let cached = lock.locked({ cache[code] }) { return cached }
        var table = load(code)
        if table.isEmpty, code != development { table = load(development) }
        let strings = Strings(code: code, table: table)
        lock.locked { cache[code] = strings }
        return strings
    }

    private static func load(_ code: String) -> [String: String] {
        var table: [String: String] = [:]
        for name in tables {
            if let path = Bundle.main.path(forResource: name, ofType: "strings", inDirectory: nil, forLocalization: code),
               let entries = NSDictionary(contentsOfFile: path) as? [String: String] {
                table.merge(entries) { _, shipped in shipped }
            }
        }
        return table
    }
}
