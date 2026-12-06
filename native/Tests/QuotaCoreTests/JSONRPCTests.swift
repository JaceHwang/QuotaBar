import Foundation
import XCTest
@testable import QuotaCore

final class JSONRPCTests: XCTestCase {
    func testRequestIDsIncrease() {
        var sequencer = JSONRPCSequencer()

        XCTAssertEqual(sequencer.nextRequestID(), 1)
        XCTAssertEqual(sequencer.nextRequestID(), 2)
        XCTAssertEqual(sequencer.nextRequestID(), 3)
    }

    func testPartialLinesBufferUntilNewline() {
        var buffer = LineBuffer()

        XCTAssertEqual(buffer.append(Data(#"{"id":1"#.utf8)), [])
        XCTAssertEqual(buffer.append(Data("}\n".utf8)), [#"{"id":1}"#])
    }

    func testMultipleLinesAreEmittedSeparately() {
        var buffer = LineBuffer()

        let lines = buffer.append(Data("{\"id\":1}\n{\"id\":2}\n".utf8))

        XCTAssertEqual(lines, [#"{"id":1}"#, #"{"id":2}"#])
    }

    func testRustRuntimeAppliesEnvironmentOverrides() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let envCapture = dir.appendingPathComponent("captured-env.txt")
        let script = dir.appendingPathComponent("fake-codex.sh")
        let body = """
        #!/bin/sh
        printf 'CODEX_HOME=%s\\n' "$CODEX_HOME" > "\(envCapture.path)"
        while IFS= read -r line; do
          case "$line" in
            *'"method":"initialize"'*)
              printf '{"id":1,"result":{"serverInfo":{"name":"fake"}}}\\n'
              ;;
            *'"method":"account/rateLimits/read"'*)
              printf '{"id":2,"result":{"rateLimits":{"limitId":"codex","primary":{"usedPercent":12,"resetsAt":1785628824}}}}\\n'
              ;;
          esac
        done
        """
        try body.write(to: script, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: script.path)

        let client = AppServerClient(
            executableURL: script,
            arguments: [],
            environmentOverrides: ["CODEX_HOME": "/tmp/plugin-codex-home"],
            restartDelaysNanoseconds: []
        )
        let firstSnapshot = Task<AllowanceSnapshot?, Never> {
            for await snap in client.snapshots {
                return snap
            }
            return nil
        }

        try await client.start()
        let snapshot = await firstSnapshot.value
        await client.stop()

        XCTAssertEqual(snapshot?.remainingPercent, 88)
        XCTAssertEqual(
            try String(contentsOf: envCapture, encoding: .utf8).trimmingCharacters(in: .whitespacesAndNewlines),
            "CODEX_HOME=/tmp/plugin-codex-home"
        )
    }
}
