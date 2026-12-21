import Foundation
import XCTest
@testable import QuotaCore

final class MacUpdatePackageTests: XCTestCase {
    func testSignedBetaUsesNumericBundleVersionAndVerifiedFullVersion() throws {
        let fm = FileManager.default, root = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try fm.createDirectory(at: root, withIntermediateDirectories: true); defer { try? fm.removeItem(at: root) }
        let app = root.appendingPathComponent("QuotaBar.app"), contents = app.appendingPathComponent("Contents")
        for name in ["MacOS", "Helpers", "Resources"] { try fm.createDirectory(at: contents.appendingPathComponent(name), withIntermediateDirectories: true) }
        let c = root.appendingPathComponent("fixture.c"), binary = root.appendingPathComponent("fixture")
        try Data("int main(){return 0;}".utf8).write(to: c)
        try UpdateCommand.run("/usr/bin/xcrun", ["clang", c.path, "-o", binary.path], working: root)
        for name in ["MacOS/CodexQuota", "Helpers/codex", "Helpers/QuotaBarUpdater"] { try fm.copyItem(at: binary, to: contents.appendingPathComponent(name)) }
        try Data("{}".utf8).write(to: contents.appendingPathComponent("Resources/SOURCE-SNAPSHOT.json"))
        var plist: [String: Any] = ["CFBundleIdentifier": "com.jace.codex-quota", "CFBundleExecutable": "CodexQuota", "CFBundleShortVersionString": "2.0.0", "CUSFullVersion": "2.0.0-beta.1", "CFBundlePackageType": "APPL", "CFBundleVersion": "1", "LSMinimumSystemVersion": "14.0", "CUSStandalone": true, "CUSInstallLocation": "/Applications/QuotaBar.app"]
        try PropertyListSerialization.data(fromPropertyList: plist, format: .xml, options: 0).write(to: contents.appendingPathComponent("Info.plist"))
        for path in [contents.appendingPathComponent("Helpers/codex"), contents.appendingPathComponent("Helpers/QuotaBarUpdater"), app] { try UpdateCommand.run("/usr/bin/codesign", ["--force", "--sign", "-", path.path], working: root) }
        let proof = root.appendingPathComponent("proof.json")
        let value: [String: Any] = ["kind": "release", "workingTreeDirty": false, "version": "2.0.0-beta.1", "releaseTag": "v2.0.0-beta.1", "sourceCommit": String(repeating: "b", count: 40), "runtimeVersion": "codex-cli 0.144.1", "updateProtocol": 1, "applicationSignedSha256": try UpdateFileIntegrity.sha256(contents.appendingPathComponent("MacOS/CodexQuota")), "runtimeSignedSha256": try UpdateFileIntegrity.sha256(contents.appendingPathComponent("Helpers/codex")), "updaterSignedSha256": try UpdateFileIntegrity.sha256(contents.appendingPathComponent("Helpers/QuotaBarUpdater")), "sourceSnapshotSha256": try UpdateFileIntegrity.sha256(contents.appendingPathComponent("Resources/SOURCE-SNAPSHOT.json"))]
        try JSONSerialization.data(withJSONObject: value).write(to: proof)
        let asset = UpdateAsset(name: "fixture", url: URL(string: "https://github.com/JaceHwang/QuotaBar/releases/download/v2.0.0-beta.1/fixture")!, size: 1, sha256: String(repeating: "a", count: 64))
        let release = TrustedUpdateRelease(version: "2.0.0-beta.1", platform: "macos-arm64", sourceCommit: String(repeating: "b", count: 40), package: asset, provenance: asset)
        XCTAssertThrowsError(try MacUpdatePackage.verifyApp(app, release: release, provenance: proof), "A package without embedded provenance must not install")
        func signWithEmbedded(_ embedded: [String: Any]) throws {
            try JSONSerialization.data(withJSONObject: embedded).write(to: contents.appendingPathComponent("Resources/PROVENANCE.json"))
            try UpdateCommand.run("/usr/bin/codesign", ["--force", "--sign", "-", app.path], working: root)
            var external = value; external["applicationSignedSha256"] = try UpdateFileIntegrity.sha256(contents.appendingPathComponent("MacOS/CodexQuota"))
            try JSONSerialization.data(withJSONObject: external).write(to: proof)
        }
        try signWithEmbedded(value)
        try MacUpdatePackage.verifyApp(app, release: release, provenance: proof)
        plist.removeValue(forKey: "CUSInstallLocation")
        try PropertyListSerialization.data(fromPropertyList: plist, format: .xml, options: 0).write(to: contents.appendingPathComponent("Info.plist"))
        try signWithEmbedded(value)
        XCTAssertThrowsError(try MacUpdatePackage.verifyApp(app, release: release, provenance: proof), "Old user-directory binaries cannot acknowledge global-install update health")
        plist["CUSInstallLocation"] = "/Applications/QuotaBar.app"
        try PropertyListSerialization.data(fromPropertyList: plist, format: .xml, options: 0).write(to: contents.appendingPathComponent("Info.plist"))
        try signWithEmbedded(value)
        var mismatched = value; mismatched["sourceCommit"] = String(repeating: "c", count: 40)
        try signWithEmbedded(mismatched)
        XCTAssertThrowsError(try MacUpdatePackage.verifyApp(app, release: release, provenance: proof), "Embedded provenance must match the trusted release")
        try signWithEmbedded(value)
        plist["CUSFullVersion"] = "2.0.0-beta.2"
        try PropertyListSerialization.data(fromPropertyList: plist, format: .xml, options: 0).write(to: contents.appendingPathComponent("Info.plist"))
        XCTAssertThrowsError(try MacUpdatePackage.verifyApp(app, release: release, provenance: proof))
    }
    func testSignedReadOnlyDMGIsMountedVerifiedCopiedAndDetached() throws {
        let fm = FileManager.default, root = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try fm.createDirectory(at: root, withIntermediateDirectories: true); defer { try? fm.removeItem(at: root) }
        let source = root.appendingPathComponent("source"), app = source.appendingPathComponent("QuotaBar.app"), contents = app.appendingPathComponent("Contents")
        for name in ["MacOS", "Helpers", "Resources"] { try fm.createDirectory(at: contents.appendingPathComponent(name), withIntermediateDirectories: true) }
        let c = root.appendingPathComponent("fixture.c"), binary = root.appendingPathComponent("fixture")
        try Data("int main(){return 0;}".utf8).write(to: c)
        try UpdateCommand.run("/usr/bin/xcrun", ["clang", c.path, "-o", binary.path], working: root)
        for name in ["MacOS/CodexQuota", "Helpers/codex", "Helpers/QuotaBarUpdater"] { try fm.copyItem(at: binary, to: contents.appendingPathComponent(name)) }
        try Data("{}".utf8).write(to: contents.appendingPathComponent("Resources/SOURCE-SNAPSHOT.json"))
        let plist: [String: Any] = ["CFBundleIdentifier": "com.jace.codex-quota", "CFBundleExecutable": "CodexQuota", "CFBundleShortVersionString": "2.0.0", "CFBundlePackageType": "APPL", "CFBundleVersion": "1", "LSMinimumSystemVersion": "14.0", "CUSStandalone": true, "CUSInstallLocation": "/Applications/QuotaBar.app"]
        try PropertyListSerialization.data(fromPropertyList: plist, format: .xml, options: 0).write(to: contents.appendingPathComponent("Info.plist"))
        for path in [contents.appendingPathComponent("Helpers/codex"), contents.appendingPathComponent("Helpers/QuotaBarUpdater"), app] { try UpdateCommand.run("/usr/bin/codesign", ["--force", "--sign", "-", path.path], working: root) }
        let proof = root.appendingPathComponent("proof.json")
        let value: [String: Any] = ["kind": "release", "workingTreeDirty": false, "version": "2.0.0", "releaseTag": "v2.0.0", "sourceCommit": String(repeating: "b", count: 40), "runtimeVersion": "codex-cli 0.144.1", "updateProtocol": 1,
            "applicationSignedSha256": try UpdateFileIntegrity.sha256(contents.appendingPathComponent("MacOS/CodexQuota")), "runtimeSignedSha256": try UpdateFileIntegrity.sha256(contents.appendingPathComponent("Helpers/codex")), "updaterSignedSha256": try UpdateFileIntegrity.sha256(contents.appendingPathComponent("Helpers/QuotaBarUpdater")), "sourceSnapshotSha256": try UpdateFileIntegrity.sha256(contents.appendingPathComponent("Resources/SOURCE-SNAPSHOT.json"))]
        try JSONSerialization.data(withJSONObject: value).write(to: contents.appendingPathComponent("Resources/PROVENANCE.json"))
        try UpdateCommand.run("/usr/bin/codesign", ["--force", "--sign", "-", app.path], working: root)
        var external = value; external["applicationSignedSha256"] = try UpdateFileIntegrity.sha256(contents.appendingPathComponent("MacOS/CodexQuota"))
        try JSONSerialization.data(withJSONObject: external).write(to: proof)
        let archive = root.appendingPathComponent("fixture.dmg")
        try UpdateCommand.run("/usr/bin/hdiutil", ["create", "-quiet", "-volname", "QuotaBar test", "-srcfolder", source.path, "-format", "UDZO", archive.path], working: root)
        func asset(_ path: URL) throws -> UpdateAsset { UpdateAsset(name: path.lastPathComponent, url: URL(string: "https://github.com/JaceHwang/QuotaBar/releases/download/v2.0.0/" + path.lastPathComponent)!, size: Int64(try path.resourceValues(forKeys: [.fileSizeKey]).fileSize!), sha256: try UpdateFileIntegrity.sha256(path)) }
        let release = try TrustedUpdateRelease(version: "2.0.0", platform: "macos-arm64", sourceCommit: String(repeating: "b", count: 40), package: asset(archive), provenance: asset(proof))
        let prepared = try MacUpdatePackage.prepare(DownloadedUpdate(release: release, directory: root, archive: archive, provenance: proof))
        XCTAssertEqual(prepared.lastPathComponent, "QuotaBar.app")
        XCTAssertFalse(try fm.contentsOfDirectory(atPath: root.path).contains { $0.hasPrefix("mount-") })
        try MacUpdatePackage.verifyApp(prepared, release: release, provenance: proof)
    }
    func testLinkedAndWrongIdentityAppsAreRejectedBeforeInstall() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: root) }
        let app = root.appendingPathComponent("QuotaBar.app")
        try FileManager.default.createDirectory(at: app.appendingPathComponent("Contents"), withIntermediateDirectories: true)
        let proof = root.appendingPathComponent("proof.json"); try Data("{}".utf8).write(to: proof)
        let asset = UpdateAsset(name: "example", url: URL(string: "https://github.com/JaceHwang/QuotaBar/releases/download/v2.0.0/example")!, size: 2, sha256: String(repeating: "a", count: 64))
        let release = TrustedUpdateRelease(version: "2.0.0", platform: "macos-arm64", sourceCommit: String(repeating: "b", count: 40), package: asset, provenance: asset)
        try PropertyListSerialization.data(fromPropertyList: ["CFBundleIdentifier": "evil.app", "CFBundleShortVersionString": "2.0.0"], format: .xml, options: 0).write(to: app.appendingPathComponent("Contents/Info.plist"))
        XCTAssertThrowsError(try MacUpdatePackage.verifyApp(app, release: release, provenance: proof)) { XCTAssertEqual($0 as? UpdatePackageError, .invalidIdentity) }
        try FileManager.default.createSymbolicLink(at: app.appendingPathComponent("Contents/linked"), withDestinationURL: root)
        XCTAssertThrowsError(try MacUpdatePackage.verifyApp(app, release: release, provenance: proof)) { XCTAssertEqual($0 as? UpdatePackageError, .linkedContent) }
    }
    func testRuntimeVersionAcceptsHigherSemVerAndRejectsMalformedValues() throws {
        XCTAssertTrue(MacUpdatePackage.isValidRuntimeVersion("codex-cli 0.144.1"))
        XCTAssertTrue(MacUpdatePackage.isValidRuntimeVersion("codex-cli 0.179.0"))
        XCTAssertTrue(MacUpdatePackage.isValidRuntimeVersion("codex-cli 1.2.3"))
        for bad in ["", "0.144.1", "codex-cli ", "codex-cli 0.144", "codex-cli latest", "codex-cli 0.144.1-dirty", "codex-cli 0.144.1.0", "codex-cli 0.144.1 "] {
            XCTAssertFalse(MacUpdatePackage.isValidRuntimeVersion(bad), "Expected malformed runtime version to be rejected: \(bad)")
        }

        let fm = FileManager.default, root = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try fm.createDirectory(at: root, withIntermediateDirectories: true); defer { try? fm.removeItem(at: root) }
        let app = root.appendingPathComponent("QuotaBar.app"), contents = app.appendingPathComponent("Contents")
        for name in ["MacOS", "Helpers", "Resources"] { try fm.createDirectory(at: contents.appendingPathComponent(name), withIntermediateDirectories: true) }
        let c = root.appendingPathComponent("fixture.c"), binary = root.appendingPathComponent("fixture")
        try Data("int main(){return 0;}".utf8).write(to: c)
        try UpdateCommand.run("/usr/bin/xcrun", ["clang", c.path, "-o", binary.path], working: root)
        for name in ["MacOS/CodexQuota", "Helpers/codex", "Helpers/QuotaBarUpdater"] { try fm.copyItem(at: binary, to: contents.appendingPathComponent(name)) }
        try Data("{}".utf8).write(to: contents.appendingPathComponent("Resources/SOURCE-SNAPSHOT.json"))
        let plist: [String: Any] = ["CFBundleIdentifier": "com.jace.codex-quota", "CFBundleExecutable": "CodexQuota", "CFBundleShortVersionString": "2.1.0", "CFBundlePackageType": "APPL", "CFBundleVersion": "1", "LSMinimumSystemVersion": "14.0", "CUSStandalone": true, "CUSInstallLocation": "/Applications/QuotaBar.app"]
        try PropertyListSerialization.data(fromPropertyList: plist, format: .xml, options: 0).write(to: contents.appendingPathComponent("Info.plist"))
        for path in [contents.appendingPathComponent("Helpers/codex"), contents.appendingPathComponent("Helpers/QuotaBarUpdater"), app] { try UpdateCommand.run("/usr/bin/codesign", ["--force", "--sign", "-", path.path], working: root) }

        let proof = root.appendingPathComponent("proof.json")
        let asset = UpdateAsset(name: "fixture", url: URL(string: "https://github.com/JaceHwang/QuotaBar/releases/download/v2.1.0/fixture")!, size: 1, sha256: String(repeating: "a", count: 64))
        let release = TrustedUpdateRelease(version: "2.1.0", platform: "macos-arm64", sourceCommit: String(repeating: "b", count: 40), package: asset, provenance: asset)

        func writeAndVerify(externalRuntime: String, embeddedRuntime: String) throws {
            var embedded: [String: Any] = [
                "kind": "release", "workingTreeDirty": false, "version": "2.1.0", "releaseTag": "v2.1.0",
                "sourceCommit": String(repeating: "b", count: 40), "runtimeVersion": embeddedRuntime, "updateProtocol": 1,
                "runtimeSignedSha256": try UpdateFileIntegrity.sha256(contents.appendingPathComponent("Helpers/codex")),
                "updaterSignedSha256": try UpdateFileIntegrity.sha256(contents.appendingPathComponent("Helpers/QuotaBarUpdater")),
                "sourceSnapshotSha256": try UpdateFileIntegrity.sha256(contents.appendingPathComponent("Resources/SOURCE-SNAPSHOT.json"))
            ]
            try JSONSerialization.data(withJSONObject: embedded).write(to: contents.appendingPathComponent("Resources/PROVENANCE.json"))
            try UpdateCommand.run("/usr/bin/codesign", ["--force", "--sign", "-", app.path], working: root)
            embedded["runtimeVersion"] = externalRuntime
            embedded["applicationSignedSha256"] = try UpdateFileIntegrity.sha256(contents.appendingPathComponent("MacOS/CodexQuota"))
            try JSONSerialization.data(withJSONObject: embedded).write(to: proof)
            try MacUpdatePackage.verifyApp(app, release: release, provenance: proof)
        }

        // Higher SemVer runtime version (e.g. 0.179.0) passes when embedded and external provenance agree.
        try writeAndVerify(externalRuntime: "codex-cli 0.179.0", embeddedRuntime: "codex-cli 0.179.0")

        // Mismatched embedded vs external runtimeVersion must still be rejected.
        XCTAssertThrowsError(try writeAndVerify(externalRuntime: "codex-cli 0.179.0", embeddedRuntime: "codex-cli 0.144.1")) {
            XCTAssertEqual($0 as? UpdatePackageError, .invalidPackage)
        }

        // Malformed runtime versions must be rejected even when embedded and external match.
        for bad in ["", "codex-cli 0.144", "codex-cli latest", "codex-cli 0.144.1-dirty"] {
            XCTAssertThrowsError(try writeAndVerify(externalRuntime: bad, embeddedRuntime: bad), "Expected rejection for \(bad)") {
                XCTAssertEqual($0 as? UpdatePackageError, .invalidPackage)
            }
        }
    }
}
