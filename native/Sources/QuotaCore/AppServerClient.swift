import CQuotaBarFFI
import Foundation

public enum AppServerClientError: Error, Equatable, Sendable {
    case transportUnavailable
    case notInitialized
    case remoteError
}

public enum AppServerEvent: Equatable, Sendable {
    case failure(method: String, message: String)
    case loginURL(URL)
    case loginCompleted(Bool)
    case loggedOut
    case accountCleared
    case quota(AllowanceSnapshot)
    case quotaRead(AllowanceSnapshot, BankFieldState)
    case tokenUsage(TokenUsageSnapshot)
    case identity(AccountIdentity)
}

private struct WireRuntimeEvent: Decodable {
    let kind: String
    let method: String?
    let message: String?
    let url: String?
    let success: Bool?
    let snapshot: AllowanceSnapshot?
    let bankFieldState: BankFieldState?
    let tokenUsageSnapshot: TokenUsageSnapshot?
    let identity: AccountIdentityDecoder.WireIdentity?

    private enum CodingKeys: String, CodingKey {
        case kind, method, message, url, success, snapshot, bankFieldState, identity
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        kind = try c.decode(String.self, forKey: .kind)
        method = try c.decodeIfPresent(String.self, forKey: .method)
        message = try c.decodeIfPresent(String.self, forKey: .message)
        url = try c.decodeIfPresent(String.self, forKey: .url)
        success = try c.decodeIfPresent(Bool.self, forKey: .success)
        bankFieldState = try c.decodeIfPresent(BankFieldState.self, forKey: .bankFieldState)
        identity = try c.decodeIfPresent(AccountIdentityDecoder.WireIdentity.self, forKey: .identity)
        if kind == "tokenUsage" {
            snapshot = nil
            tokenUsageSnapshot = try c.decodeIfPresent(TokenUsageSnapshot.self, forKey: .snapshot)
        } else {
            snapshot = try c.decodeIfPresent(AllowanceSnapshot.self, forKey: .snapshot)
            tokenUsageSnapshot = nil
        }
    }

    func toAppServerEvent() -> AppServerEvent? {
        switch kind {
        case "failure":
            return .failure(method: method ?? "initialize", message: message ?? "Request failed")
        case "loginUrl":
            guard let url, let parsed = URL(string: url) else { return nil }
            return .loginURL(parsed)
        case "loginCompleted":
            return .loginCompleted(success ?? false)
        case "loggedOut":
            return .loggedOut
        case "accountCleared":
            return .accountCleared
        case "quota":
            return snapshot.map { .quota($0) }
        case "quotaRead":
            guard let snapshot, let bankFieldState else { return nil }
            return .quotaRead(snapshot, bankFieldState)
        case "tokenUsage":
            return tokenUsageSnapshot.map { .tokenUsage($0) }
        case "identity":
            return identity.map { .identity($0.swiftValue) }
        default:
            return nil
        }
    }
}

private struct WireProtocolOutput: Decodable {
    let outgoingLines: [String]
    let events: [WireRuntimeEvent]
    let shouldRestart: Bool
}

private final class RustRuntimeCallbackSink: @unchecked Sendable {
    let eventContinuation: AsyncStream<AppServerEvent>.Continuation
    let snapshotContinuation: AsyncStream<AllowanceSnapshot>.Continuation
    let tokenUsageContinuation: AsyncStream<TokenUsageSnapshot>.Continuation
    let accountContinuation: AsyncStream<AccountIdentity>.Continuation

    init(
        eventContinuation: AsyncStream<AppServerEvent>.Continuation,
        snapshotContinuation: AsyncStream<AllowanceSnapshot>.Continuation,
        tokenUsageContinuation: AsyncStream<TokenUsageSnapshot>.Continuation,
        accountContinuation: AsyncStream<AccountIdentity>.Continuation
    ) {
        self.eventContinuation = eventContinuation
        self.snapshotContinuation = snapshotContinuation
        self.tokenUsageContinuation = tokenUsageContinuation
        self.accountContinuation = accountContinuation
    }

    func emit(_ event: AppServerEvent) {
        switch event {
        case .quota(let snap):
            snapshotContinuation.yield(snap)
        case .tokenUsage(let usage):
            tokenUsageContinuation.yield(usage)
        case .identity(let id):
            accountContinuation.yield(id)
        default:
            break
        }
        eventContinuation.yield(event)
    }

    func finish() {
        snapshotContinuation.finish()
        eventContinuation.finish()
        tokenUsageContinuation.finish()
        accountContinuation.finish()
    }
}

private func rustRuntimeEventTrampoline(
    eventJson: UnsafePointer<CChar>?,
    userData: UnsafeMutableRawPointer?
) {
    guard let eventJson, let userData else { return }
    let data = Data(String(cString: eventJson).utf8)
    guard let wire = try? RustFFI.makeDecoder().decode(WireRuntimeEvent.self, from: data),
          let event = wire.toAppServerEvent() else { return }
    let sink = Unmanaged<RustRuntimeCallbackSink>.fromOpaque(userData).takeUnretainedValue()
    sink.emit(event)
}

private final class RustRuntimeBox: @unchecked Sendable {
    private let lock = NSLock()
    private var handle: OpaquePointer?
    private var retainedSink: UnsafeMutableRawPointer?

    init(
        executableURL: URL,
        arguments: [String]?,
        environmentOverrides: [String: String],
        restartDelaysNanoseconds: [UInt64],
        sink: RustRuntimeCallbackSink
    ) throws {
        struct ConfigDTO: Encodable {
            let executable: String
            let arguments: [String]?
            let environmentOverrides: [String: String]
            let restartDelaysMs: [UInt64]
            let tzOffsetSecs: Int32
        }
        let delaysMs = restartDelaysNanoseconds.map { $0 / 1_000_000 }
        let configData = try RustFFI.makeEncoder().encode(
            ConfigDTO(
                executable: executableURL.path,
                arguments: arguments,
                environmentOverrides: environmentOverrides,
                restartDelaysMs: delaysMs,
                tzOffsetSecs: TimeZone.current.ffiOffsetSeconds()
            )
        )
        let configString = String(decoding: configData, as: UTF8.self)
        let sinkPtr = Unmanaged.passRetained(sink).toOpaque()
        var errPtr: UnsafeMutablePointer<CChar>?
        let raw = configString.withCString { cCfg in
            quotabar_ffi_runtime_new(cCfg, rustRuntimeEventTrampoline, sinkPtr, &errPtr)
        }
        if let errPtr {
            quotabar_ffi_string_free(errPtr)
        }
        guard let raw else {
            Unmanaged<RustRuntimeCallbackSink>.fromOpaque(sinkPtr).release()
            throw AppServerClientError.transportUnavailable
        }
        self.handle = raw
        self.retainedSink = sinkPtr
    }

    deinit {
        close()
    }

    func command<Cmd: Encodable, Res: Decodable>(_ cmd: Cmd, as _: Res.Type = Res.self) throws -> Res {
        let active: OpaquePointer? = lock.withLock { handle }
        guard let active else { throw AppServerClientError.transportUnavailable }
        let data = try RustFFI.makeEncoder().encode(cmd)
        let str = String(decoding: data, as: UTF8.self)
        let raw = try str.withCString { cCmd in
            try RustFFI.takeJSONString(quotabar_ffi_runtime_command(active, cCmd))
        }
        do {
            return try RustFFI.decodeEnvelope(raw, as: Res.self)
        } catch let err as RustFFIError {
            throw Self.mapError(err)
        }
    }

    func close() {
        let pair: (OpaquePointer?, UnsafeMutableRawPointer?) = lock.withLock {
            let h = handle
            let s = retainedSink
            handle = nil
            retainedSink = nil
            return (h, s)
        }
        if let h = pair.0 {
            quotabar_ffi_runtime_free(h)
        }
        if let s = pair.1 {
            Unmanaged<RustRuntimeCallbackSink>.fromOpaque(s).release()
        }
    }

    private static func mapError(_ err: RustFFIError) -> AppServerClientError {
        switch err.code {
        case "not_initialized": return .notInitialized
        case "transport_unavailable": return .transportUnavailable
        default: return .remoteError
        }
    }
}

private final class RustProtocolBox: @unchecked Sendable {
    private let handle: OpaquePointer

    init(tzOffsetSecs: Int32 = TimeZone.current.ffiOffsetSeconds()) {
        self.handle = quotabar_ffi_protocol_new(tzOffsetSecs)!
    }

    deinit {
        quotabar_ffi_protocol_free(handle)
    }

    func step<Cmd: Encodable, Res: Decodable>(_ cmd: Cmd, as _: Res.Type = Res.self) throws -> Res {
        let data = try RustFFI.makeEncoder().encode(cmd)
        let str = String(decoding: data, as: UTF8.self)
        let raw = try str.withCString { cCmd in
            try RustFFI.takeJSONString(quotabar_ffi_protocol_step(handle, cCmd))
        }
        do {
            return try RustFFI.decodeEnvelope(raw, as: Res.self)
        } catch let err as RustFFIError {
            switch err.code {
            case "not_initialized": throw AppServerClientError.notInitialized
            case "transport_unavailable": throw AppServerClientError.transportUnavailable
            default: throw AppServerClientError.remoteError
            }
        }
    }
}

/// Supervised `codex app-server --stdio` client backed by Rust `quotabar-runtime`.
///
/// Production initializers (`executableURL:`) run the full Rust process-tree supervisor
/// (`std::thread` + `std::sync::mpsc` + `setpgid`/`killpg` + bounded backoff).
/// Custom `transportFactory:` initializers route all JSON-RPC protocol state and decoding
/// through Rust `AppServerProtocol` via `quotabar-ffi`.
public actor AppServerClient {
    public nonisolated let events: AsyncStream<AppServerEvent>
    public nonisolated let snapshots: AsyncStream<AllowanceSnapshot>
    public nonisolated let tokenUsages: AsyncStream<TokenUsageSnapshot>
    public nonisolated let accounts: AsyncStream<AccountIdentity>
    public private(set) var restartAttemptCount = 0

    private struct SimpleCmd: Encodable { let cmd: String }
    private struct TimezoneCmd: Encodable { let cmd: String; let tzOffsetSecs: Int32 }
    private struct ExpireCmd: Encodable { let cmd = "expireRequests"; let cutoffMs: Int64 }
    private struct StatusResp: Decodable { let running: Bool; let restartAttemptCount: Int }
    private struct NowCmd: Encodable { let cmd: String; let nowMs: Int64 }
    private struct ReadAccountProtoCmd: Encodable { let cmd = "readAccount"; let nowMs: Int64; let transportActive: Bool }
    private struct HandleLineCmd: Encodable { let cmd = "handleLine"; let line: String; let nowMs: Int64 }

    private let sink: RustRuntimeCallbackSink
    private let nativeExecutable: (url: URL, arguments: [String]?, env: [String: String])?
    private var nativeBox: RustRuntimeBox?

    private let transportFactory: (@Sendable () throws -> any LineTransport)?
    private let restartDelaysNanoseconds: [UInt64]
    private var protocolBox: RustProtocolBox?
    private var transport: (any LineTransport)?
    private var readerTask: Task<Void, Never>?
    private var stopping = false
    private var generation = 0
    private var restartIndex = 0

    public init(
        transportFactory: @escaping @Sendable () throws -> any LineTransport,
        restartDelaysNanoseconds: [UInt64] = [
            500_000_000,
            2_000_000_000,
            5_000_000_000
        ]
    ) {
        self.transportFactory = transportFactory
        self.nativeExecutable = nil
        self.restartDelaysNanoseconds = restartDelaysNanoseconds
        self.protocolBox = RustProtocolBox()
        let eventPair = AsyncStream<AppServerEvent>.makeStream(bufferingPolicy: .bufferingNewest(16))
        let snapPair = AsyncStream<AllowanceSnapshot>.makeStream(bufferingPolicy: .bufferingNewest(4))
        let tokenPair = AsyncStream<TokenUsageSnapshot>.makeStream(bufferingPolicy: .bufferingNewest(4))
        let accountPair = AsyncStream<AccountIdentity>.makeStream(bufferingPolicy: .bufferingNewest(2))
        events = eventPair.stream
        snapshots = snapPair.stream
        tokenUsages = tokenPair.stream
        accounts = accountPair.stream
        sink = RustRuntimeCallbackSink(
            eventContinuation: eventPair.continuation,
            snapshotContinuation: snapPair.continuation,
            tokenUsageContinuation: tokenPair.continuation,
            accountContinuation: accountPair.continuation
        )
    }

    public init(
        executableURL: URL,
        arguments: [String]? = nil,
        environmentOverrides: [String: String] = [:],
        restartDelaysNanoseconds: [UInt64] = [
            500_000_000,
            2_000_000_000,
            5_000_000_000
        ]
    ) {
        self.transportFactory = nil
        self.nativeExecutable = (executableURL, arguments, environmentOverrides)
        self.restartDelaysNanoseconds = restartDelaysNanoseconds
        self.protocolBox = nil
        let eventPair = AsyncStream<AppServerEvent>.makeStream(bufferingPolicy: .bufferingNewest(16))
        let snapPair = AsyncStream<AllowanceSnapshot>.makeStream(bufferingPolicy: .bufferingNewest(4))
        let tokenPair = AsyncStream<TokenUsageSnapshot>.makeStream(bufferingPolicy: .bufferingNewest(4))
        let accountPair = AsyncStream<AccountIdentity>.makeStream(bufferingPolicy: .bufferingNewest(2))
        events = eventPair.stream
        snapshots = snapPair.stream
        tokenUsages = tokenPair.stream
        accounts = accountPair.stream
        sink = RustRuntimeCallbackSink(
            eventContinuation: eventPair.continuation,
            snapshotContinuation: snapPair.continuation,
            tokenUsageContinuation: tokenPair.continuation,
            accountContinuation: accountPair.continuation
        )
    }

    public func start() async throws {
        if let nativeExecutable {
            if nativeBox == nil {
                nativeBox = try RustRuntimeBox(
                    executableURL: nativeExecutable.url,
                    arguments: nativeExecutable.arguments,
                    environmentOverrides: nativeExecutable.env,
                    restartDelaysNanoseconds: restartDelaysNanoseconds,
                    sink: sink
                )
            }
            stopping = false
            _ = try nativeBox?.command(SimpleCmd(cmd: "start"), as: Bool.self)
            syncNativeRestartCount()
            return
        }
        guard transport == nil else { return }
        stopping = false
        restartIndex = 0
        restartAttemptCount = 0
        try await startTransportSession()
    }

    public func refresh() async throws {
        updateTimezoneOffset()
        if let nativeBox {
            _ = try nativeBox.command(SimpleCmd(cmd: "refresh"), as: Bool.self)
            syncNativeRestartCount()
            return
        }
        guard let protocolBox else { throw AppServerClientError.transportUnavailable }
        let out = try protocolBox.step(NowCmd(cmd: "refresh", nowMs: nowMillis()), as: WireProtocolOutput.self)
        try await applyProtocolOutput(out)
    }

    public func readAccount() async throws {
        if let nativeBox {
            _ = try nativeBox.command(SimpleCmd(cmd: "readAccount"), as: Bool.self)
            return
        }
        guard let protocolBox else { throw AppServerClientError.transportUnavailable }
        let out = try protocolBox.step(
            ReadAccountProtoCmd(nowMs: nowMillis(), transportActive: transport != nil),
            as: WireProtocolOutput.self
        )
        try await applyProtocolOutput(out)
    }

    public func login() async throws {
        if let nativeBox {
            _ = try nativeBox.command(SimpleCmd(cmd: "login"), as: Bool.self)
            return
        }
        guard let protocolBox else { throw AppServerClientError.transportUnavailable }
        let out = try protocolBox.step(NowCmd(cmd: "login", nowMs: nowMillis()), as: WireProtocolOutput.self)
        try await applyProtocolOutput(out)
    }

    public func cancelLogin() async throws {
        if let nativeBox {
            _ = try nativeBox.command(SimpleCmd(cmd: "cancelLogin"), as: Bool.self)
            return
        }
        guard let protocolBox else { throw AppServerClientError.transportUnavailable }
        let out = try protocolBox.step(NowCmd(cmd: "cancelLogin", nowMs: nowMillis()), as: WireProtocolOutput.self)
        try await applyProtocolOutput(out)
    }

    public func logout() async throws {
        if let nativeBox {
            _ = try nativeBox.command(SimpleCmd(cmd: "logout"), as: Bool.self)
            return
        }
        guard let protocolBox else { throw AppServerClientError.transportUnavailable }
        let out = try protocolBox.step(NowCmd(cmd: "logout", nowMs: nowMillis()), as: WireProtocolOutput.self)
        try await applyProtocolOutput(out)
    }

    private func updateTimezoneOffset() {
        let offset = TimeZone.autoupdatingCurrent.ffiOffsetSeconds()
        if let nativeBox {
            _ = try? nativeBox.command(TimezoneCmd(cmd: "setTimezoneOffset", tzOffsetSecs: offset), as: Bool.self)
        } else if let protocolBox {
            _ = try? protocolBox.step(TimezoneCmd(cmd: "setTimezone", tzOffsetSecs: offset), as: Bool.self)
        }
    }

    public func expireRequests(before date: Date) async {
        updateTimezoneOffset()
        let cutoffMs = millis(for: date)
        if let nativeBox {
            _ = try? nativeBox.command(ExpireCmd(cutoffMs: cutoffMs), as: Bool.self)
            syncNativeRestartCount()
            return
        }
        guard let protocolBox,
              let out = try? protocolBox.step(ExpireCmd(cutoffMs: cutoffMs), as: WireProtocolOutput.self) else {
            return
        }
        try? await applyProtocolOutput(out)
    }

    public func stop() async {
        stopping = true
        if let box = nativeBox {
            syncNativeRestartCount()
            nativeBox = nil
            await Task.detached {
                _ = try? box.command(SimpleCmd(cmd: "stop"), as: Bool.self)
                box.close()
            }.value
        }
        readerTask?.cancel()
        readerTask = nil
        let activeTransport = transport
        transport = nil
        _ = try? protocolBox?.step(SimpleCmd(cmd: "resetOnStop"), as: Bool.self)
        await activeTransport?.stop()
        sink.finish()
    }

    private func syncNativeRestartCount() {
        if let status = try? nativeBox?.command(SimpleCmd(cmd: "status"), as: StatusResp.self) {
            restartAttemptCount = status.restartAttemptCount
        }
    }

    private func startTransportSession() async throws {
        guard let transportFactory, let protocolBox else {
            throw AppServerClientError.transportUnavailable
        }
        let newTransport = try transportFactory()
        generation += 1
        let sessionGeneration = generation
        transport = newTransport

        do {
            try await newTransport.start()
        } catch {
            transport = nil
            throw error
        }

        readerTask = Task { [weak self] in
            for await line in newTransport.lines {
                await self?.handle(line: line, generation: sessionGeneration)
            }
            await self?.transportFinished(generation: sessionGeneration)
        }

        let out = try protocolBox.step(NowCmd(cmd: "beginSession", nowMs: nowMillis()), as: WireProtocolOutput.self)
        try await applyProtocolOutput(out)
    }

    private func handle(line: String, generation: Int) async {
        guard generation == self.generation, let protocolBox else { return }
        guard let out = try? protocolBox.step(
            HandleLineCmd(line: line, nowMs: nowMillis()),
            as: WireProtocolOutput.self
        ) else { return }
        try? await applyProtocolOutput(out)
    }

    private func applyProtocolOutput(_ output: WireProtocolOutput) async throws {
        for wire in output.events {
            if let event = wire.toAppServerEvent() {
                sink.emit(event)
            }
        }
        if output.shouldRestart {
            await restartAfterFailure()
            return
        }
        for line in output.outgoingLines {
            guard let transport else { throw AppServerClientError.transportUnavailable }
            do {
                try await transport.send(line: line)
            } catch {
                await restartAfterFailure()
                throw error
            }
        }
    }

    private func transportFinished(generation: Int) async {
        guard generation == self.generation, !stopping else { return }
        transport = nil
        readerTask = nil
        if let out = try? protocolBox?.step(SimpleCmd(cmd: "onTransportExit"), as: WireProtocolOutput.self) {
            for wire in out.events {
                if let event = wire.toAppServerEvent() {
                    sink.emit(event)
                }
            }
        }
        scheduleRestart()
    }

    private func restartAfterFailure() async {
        generation += 1
        let activeTransport = transport
        transport = nil
        _ = try? protocolBox?.step(SimpleCmd(cmd: "resetOnStop"), as: Bool.self)
        await activeTransport?.stop()
        scheduleRestart()
    }

    private func scheduleRestart() {
        guard !stopping, restartIndex < restartDelaysNanoseconds.count else { return }
        let delay = restartDelaysNanoseconds[restartIndex]
        restartIndex += 1
        restartAttemptCount += 1
        let expectedGeneration = generation

        Task { [weak self] in
            if delay > 0 {
                try? await Task.sleep(nanoseconds: delay)
            }
            await self?.performRestart(expectedGeneration: expectedGeneration)
        }
    }

    private func performRestart(expectedGeneration: Int) async {
        guard !stopping, transport == nil, generation == expectedGeneration else { return }
        do {
            try await startTransportSession()
        } catch {
            scheduleRestart()
        }
    }

    private func nowMillis() -> Int64 {
        millis(for: Date())
    }

    private func millis(for date: Date) -> Int64 {
        let raw = date.timeIntervalSince1970 * 1000.0
        if raw >= Double(Int64.max) { return Int64.max }
        if raw <= Double(Int64.min) { return Int64.min }
        return Int64(raw)
    }
}
