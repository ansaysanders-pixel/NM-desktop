// swift-tools-version: 5.9
import PackageDescription

/// macOS desktop shell sharing the Rust `NMCore` C ABI with the iOS app.
/// Build with `./build.sh` (or `swift build -c release` followed by bundling).
let package = Package(
    name: "NemoDesktopMac",
    platforms: [.macOS(.v13)],
    products: [
        .executable(name: "NemoDesktopMac", targets: ["NemoDesktopMac"])
    ],
    targets: [
        .executableTarget(
            name: "NemoDesktopMac",
            path: "NemoDesktopMac",
            exclude: [
                "Info.plist",
                "NemoDesktopMac.entitlements",
                "Shared/DeviceModel.swift",
                "Vendor/NMCore/include/module.modulemap",
                "Vendor/NMCore/lib/libNMCore.a",
            ],
            sources: ["Mac", "Shared"],
            resources: [.copy("Resources")],
            cSettings: [.headerSearchPath("Vendor/NMCore/include")],
            swiftSettings: [
                .unsafeFlags(["-I", "NemoDesktopMac/Vendor/NMCore/include"])
            ],
            linkerSettings: [
                .unsafeFlags(["-L", "NemoDesktopMac/Vendor/NMCore/lib"]),
                .linkedLibrary("NMCore"),
                .linkedFramework("AppKit"),
                .linkedFramework("SwiftUI"),
                .linkedFramework("ScreenCaptureKit"),
                .linkedFramework("VideoToolbox"),
                .linkedFramework("AVFoundation"),
                .linkedFramework("CoreMedia"),
                .linkedFramework("CoreGraphics"),
                .linkedFramework("Carbon"),
                .linkedFramework("Security"),
                .linkedFramework("CryptoKit"),
            ]
        )
    ]
)
