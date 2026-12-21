// swift-tools-version: 6.0
import Foundation
import PackageDescription

let packageDirectory = URL(fileURLWithPath: #filePath).deletingLastPathComponent().path
let ffiLibraryDirectory = ProcessInfo.processInfo.environment["QUOTABAR_FFI_LIB_DIR"]
    ?? "\(packageDirectory)/../rust/target/ffi"

let rustFFILinkerSettings: [LinkerSetting] = [
    .unsafeFlags(["-L\(ffiLibraryDirectory)", "-lquotabar_ffi"]),
    .linkedFramework("Security"),
    .linkedFramework("CoreFoundation")
]

let package = Package(
    name: "CodexQuota",
    platforms: [.macOS(.v14)],
    products: [
        .library(name: "QuotaCore", targets: ["QuotaCore"]),
        .executable(name: "CodexQuota", targets: ["CodexQuota"]),
        .executable(name: "QuotaBarUpdater", targets: ["QuotaBarUpdater"])
    ],
    targets: [
        .target(
            name: "CQuotaBarFFI",
            publicHeadersPath: "include"
        ),
        .target(
            name: "QuotaUpdaterCore"
        ),
        .target(
            name: "QuotaCore",
            dependencies: ["CQuotaBarFFI", "QuotaUpdaterCore"],
            linkerSettings: rustFFILinkerSettings
        ),
        .executableTarget(
            name: "QuotaBarUpdater",
            dependencies: ["QuotaUpdaterCore"]
        ),
        .executableTarget(
            name: "CodexQuota",
            dependencies: ["QuotaCore"],
            resources: [.copy("Resources")],
            linkerSettings: rustFFILinkerSettings
        ),
        .testTarget(
            name: "QuotaCoreTests",
            dependencies: ["QuotaCore"],
            linkerSettings: rustFFILinkerSettings
        ),
        .testTarget(
            name: "CodexQuotaTests",
            dependencies: ["CodexQuota"],
            linkerSettings: rustFFILinkerSettings
        )
    ]
)
