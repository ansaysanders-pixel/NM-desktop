import UIKit

/// Marketing names for the hardware identifiers `uname` reports, such as `iPhone16,1`.
/// Apps cannot ask the system for this name; the table covers the devices that run
/// the iOS versions this app supports and falls back to the family.
enum DeviceModel {
    private static let names: [String: String] = [
        // iPhone 8 through iPhone SE
        "iPhone10,1": "iPhone 8", "iPhone10,4": "iPhone 8",
        "iPhone10,2": "iPhone 8 Plus", "iPhone10,5": "iPhone 8 Plus",
        "iPhone10,3": "iPhone X", "iPhone10,6": "iPhone X",
        "iPhone11,2": "iPhone XS", "iPhone11,4": "iPhone XS Max", "iPhone11,6": "iPhone XS Max",
        "iPhone11,8": "iPhone XR",
        "iPhone12,1": "iPhone 11", "iPhone12,3": "iPhone 11 Pro", "iPhone12,5": "iPhone 11 Pro Max",
        "iPhone12,8": "iPhone SE",
        // iPhone 12 through iPhone 15
        "iPhone13,1": "iPhone 12 mini", "iPhone13,2": "iPhone 12",
        "iPhone13,3": "iPhone 12 Pro", "iPhone13,4": "iPhone 12 Pro Max",
        "iPhone14,4": "iPhone 13", "iPhone14,5": "iPhone 13 mini",
        "iPhone14,2": "iPhone 13 Pro", "iPhone14,3": "iPhone 13 Pro Max",
        "iPhone14,6": "iPhone SE", "iPhone14,7": "iPhone 14", "iPhone14,8": "iPhone 14 Plus",
        "iPhone15,4": "iPhone 15", "iPhone15,5": "iPhone 15 Plus",
        "iPhone16,1": "iPhone 15 Pro", "iPhone16,2": "iPhone 15 Pro Max",
        // iPhone 16 and later
        "iPhone17,3": "iPhone 16", "iPhone17,4": "iPhone 16 Plus", "iPhone17,5": "iPhone 16e",
        "iPhone17,1": "iPhone 16 Pro", "iPhone17,2": "iPhone 16 Pro Max",
        "iPhone18,3": "iPhone 17", "iPhone18,4": "iPhone Air",
        "iPhone18,1": "iPhone 17 Pro", "iPhone18,2": "iPhone 17 Pro Max",
        // iPad
        "iPad13,1": "iPad Air", "iPad13,2": "iPad Air", "iPad13,16": "iPad Air", "iPad13,17": "iPad Air",
        "iPad13,4": "iPad Pro 11-inch", "iPad13,5": "iPad Pro 11-inch", "iPad13,6": "iPad Pro 11-inch", "iPad13,7": "iPad Pro 11-inch",
        "iPad13,8": "iPad Pro 12.9-inch", "iPad13,9": "iPad Pro 12.9-inch", "iPad13,10": "iPad Pro 12.9-inch", "iPad13,11": "iPad Pro 12.9-inch",
        "iPad14,1": "iPad", "iPad14,2": "iPad", "iPad14,7": "iPad", "iPad14,8": "iPad",
        "iPad14,3": "iPad Pro 11-inch", "iPad14,4": "iPad Pro 11-inch",
        "iPad14,5": "iPad Pro 12.9-inch", "iPad14,6": "iPad Pro 12.9-inch",
        "iPad16,3": "iPad Air", "iPad16,4": "iPad Air", "iPad16,5": "iPad Air", "iPad16,6": "iPad Air",
        "iPad17,1": "iPad Pro 13-inch", "iPad17,2": "iPad Pro 13-inch",
        "iPad17,3": "iPad Pro 11-inch", "iPad17,4": "iPad Pro 11-inch",
        "iPad18,2": "iPad Air", "iPad18,3": "iPad Air", "iPad18,4": "iPad Air", "iPad18,5": "iPad Air",
    ]

    /// Hardware model such as `iPhone16,1`.
    static var identifier: String = {
        var info = utsname()
        uname(&info)
        return withUnsafePointer(to: &info.machine) { pointer in
            pointer.withMemoryRebound(to: CChar.self, capacity: Int(_SYS_NAMELEN) + 1) { String(cString: $0) }
        }
    }()

    /// `iPhone`, `iPad`, `iPod touch` or the identifier when it is not one of these.
    static var family: String {
        if identifier.hasPrefix("iPhone") { return "iPhone" }
        if identifier.hasPrefix("iPad") { return "iPad" }
        if identifier.hasPrefix("iPod") { return "iPod touch" }
        return identifier
    }

    /// The name Apple sells the device under, when known.
    static var marketingName: String? { names[identifier] }

    /// The name partners see for this device: the user-assigned name when the system
    /// reveals it, else the marketing name.
    static var localName: String {
        let assigned = UIDevice.current.name.trimmingCharacters(in: .whitespacesAndNewlines)
        let own = family
        if !assigned.isEmpty, assigned != own, assigned != UIDevice.current.model { return assigned }
        return marketingName ?? own
    }
}
