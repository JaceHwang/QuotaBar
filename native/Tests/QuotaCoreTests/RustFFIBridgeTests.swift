import Foundation
import XCTest
@testable import QuotaCore

final class RustFFIBridgeTests: XCTestCase {
    func testABIVersionAndCompatConstantsMatchFrozenContract() {
        XCTAssertEqual(RustFFI.abiVersion, 1)
        XCTAssertEqual(ProductLinks.officialWebsite.absoluteString, "https://jacehwang.github.io/QuotaBar/")
        XCTAssertEqual(ProductLinks.repository.absoluteString, "https://github.com/JaceHwang/QuotaBar")
        XCTAssertEqual(UpdateFeed.endpoint.absoluteString, "https://jacehwang.github.io/QuotaBar/updates.json")
    }

    func testRestrictedHTTPRejectsPlainHTTPByDefaultAndOversizedBarkPayload() {
        XCTAssertEqual(
            RustRestrictedHTTP.sendBarkPush(
                endpoint: "http://127.0.0.1:9/push",
                payload: Data("{\"device_key\":\"k\"}".utf8),
                allowInsecureLoopback: false
            ),
            .rejected
        )
        XCTAssertEqual(
            RustRestrictedHTTP.sendBarkPush(
                endpoint: "https://api.day.app/push",
                payload: Data(repeating: 65, count: 3001),
                allowInsecureLoopback: false
            ),
            .rejected
        )
        XCTAssertThrowsError(
            try RustRestrictedHTTP.fetchUpdateFeed(
                endpoint: "http://127.0.0.1:9/updates.json",
                etag: nil,
                cachedBody: nil,
                platform: "macos-arm64",
                currentVersion: "1.7.0",
                osVersion: "15.0.0",
                allowBeta: false,
                allowInsecureLoopback: false
            )
        )
    }

    func testRustRuntimeCrashTriggersBoundedBackoffAndCleanStop() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let countFile = dir.appendingPathComponent("runs.txt")
        let script = dir.appendingPathComponent("crash.sh")
        let body = """
        #!/bin/sh
        printf 'x' >> "\(countFile.path)"
        exit 1
        """
        try body.write(to: script, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: script.path)

        let client = AppServerClient(
            executableURL: script,
            arguments: [],
            restartDelaysNanoseconds: [30_000_000, 30_000_000]
        )
        try await client.start()

        let deadline = Date().addingTimeInterval(4)
        while Date() < deadline {
            let count = (try? String(contentsOf: countFile, encoding: .utf8).count) ?? 0
            if count >= 3 { break }
            try await Task.sleep(for: .milliseconds(30))
        }
        try await Task.sleep(for: .milliseconds(100))
        await client.stop()

        let runs = try String(contentsOf: countFile, encoding: .utf8).count
        XCTAssertEqual(runs, 3, "Initial run + 2 bounded restarts = 3 total invocations")
        let attempts = await client.restartAttemptCount
        XCTAssertEqual(attempts, 2)
    }
}
