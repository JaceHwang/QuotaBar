import Foundation

public enum StandalonePhase: String, Sendable, Codable {
    case loading, ready, offline, needsLogin, signingIn, unsupported
}

public struct StandaloneState: Sendable {
    private struct WireState: Codable, Sendable {
        var phase: StandalonePhase
        var lastSuccess: Date?
        var nextRefresh: Date
        var failureCount: UInt32
    }
    private struct StepRequest: Encodable {
        let state: WireState
        let action: String
        let at: Date?
        let success: Bool
        let method: String?
        let message: String?
    }
    private struct StepResponse: Decodable {
        let state: WireState
        let phase: StandalonePhase
        let lastSuccess: Date?
        let shouldRefresh: Bool?
    }

    private var wire = WireState(
        phase: .loading,
        lastSuccess: nil,
        nextRefresh: Date(timeIntervalSince1970: -62_135_596_800),
        failureCount: 0
    )

    public var phase: StandalonePhase { wire.phase }
    public var lastSuccess: Date? { wire.lastSuccess }

    public init() {}

    public mutating func beginLogin() {
        step(action: "beginLogin")
    }

    public mutating func receivedQuota(at date: Date) {
        step(action: "receivedQuota", at: date)
    }

    public mutating func loginCompleted(success: Bool) {
        step(action: "loginCompleted", success: success)
    }

    public mutating func receiveError(method: String, message: String, at date: Date = Date()) {
        step(action: "receiveError", at: date, method: method, message: message)
    }

    public func shouldRefresh(at date: Date) -> Bool {
        (try? RustFFI.invoke(
            "policy.refresh_step",
            StepRequest(state: wire, action: "shouldRefresh", at: date, success: false, method: nil, message: nil),
            as: StepResponse.self
        ))?.shouldRefresh ?? false
    }

    private mutating func step(
        action: String,
        at date: Date? = nil,
        success: Bool = false,
        method: String? = nil,
        message: String? = nil
    ) {
        if let res = try? RustFFI.invoke(
            "policy.refresh_step",
            StepRequest(state: wire, action: action, at: date, success: success, method: method, message: message),
            as: StepResponse.self
        ) {
            wire = res.state
        }
    }
}
