import CQuotaBarFFI
import Foundation

public struct QuotaWarningPeriodState: Codable, Sendable {
    public var resetAnchor: Date
    public var windowMinutes: Int
    public var consumedThresholds: [Int]?
    public var lowNotified = false
    public var exhaustionNotified = false
    public var incident = 0
}

public struct QuotaWarningState: Codable, Sendable {
    public var schema = 1
    public var epoch = ""
    public var plan = ""
    public var thresholds: [Int]?
    public var threshold = 20
    public var periods: [String: QuotaWarningPeriodState] = [:]
    public init() {}
}

public struct QuotaWarningEvent: Sendable, Decodable {
    public let category: NotificationCategory
    public let periodIDs: [String]
    public let threshold: Int
    public let incidentID: String

    private enum CodingKeys: String, CodingKey {
        case category
        case periodIDs = "periodIds"
        case threshold
        case incidentID = "incidentId"
    }
}

/// Pure cross-line detector backed by Rust `quotabar-policy::QuotaWarningEngine`.
public struct QuotaWarningEngine: Sendable {
    private final class Box: @unchecked Sendable {
        let handle: OpaquePointer
        init(state: QuotaWarningState) {
            let encoded = (try? RustFFI.makeEncoder().encode(state))
                .map { String(decoding: $0, as: UTF8.self) }
            if let encoded {
                handle = encoded.withCString { quotabar_ffi_warning_new($0) }!
            } else {
                handle = quotabar_ffi_warning_new(nil)!
            }
        }
        deinit {
            quotabar_ffi_warning_free(handle)
        }
        func step<Cmd: Encodable, Res: Decodable>(_ cmd: Cmd, as _: Res.Type = Res.self) throws -> Res {
            let data = try RustFFI.makeEncoder().encode(cmd)
            let cmdStr = String(decoding: data, as: UTF8.self)
            let raw = try cmdStr.withCString { cCmd in
                try RustFFI.takeJSONString(quotabar_ffi_warning_step(handle, cCmd))
            }
            return try RustFFI.decodeEnvelope(raw, as: Res.self)
        }
    }

    private struct StateCmd: Encodable { let cmd = "state" }
    private struct ConfigureCmd: Encodable { let cmd = "configureLowThresholds"; let thresholds: [Int] }
    private struct ResetCmd: Encodable { let cmd = "resetBaseline" }
    private struct ConfirmRecoveryCmd: Encodable { let cmd = "confirmRecovery"; let periodIds: [String] }
    private struct ObserveCmd: Encodable {
        let cmd = "observe"
        let observation: QuotaObservation
        let thresholds: [Int]
        let now: Date
    }
    private struct ObserveScalarCmd: Encodable {
        let cmd = "observeScalar"
        let observation: QuotaObservation
        let lowThreshold: Int
        let now: Date
    }
    private struct ObserveResp: Decodable {
        let events: [QuotaWarningEvent]
        let state: QuotaWarningState
    }

    private let box: Box
    public private(set) var state: QuotaWarningState

    public init(state: QuotaWarningState = QuotaWarningState()) {
        let b = Box(state: state)
        self.box = b
        self.state = (try? b.step(StateCmd(), as: QuotaWarningState.self)) ?? QuotaWarningState()
    }

    public mutating func configureLowThresholds(_ thresholds: [Int]) {
        if let next = try? box.step(ConfigureCmd(thresholds: thresholds), as: QuotaWarningState.self) {
            state = next
        }
    }

    public mutating func resetBaseline() {
        if let next = try? box.step(ResetCmd(), as: QuotaWarningState.self) {
            state = next
        }
    }

    public mutating func confirmRecovery(periodIDs: [String]) {
        if let next = try? box.step(ConfirmRecoveryCmd(periodIds: periodIDs), as: QuotaWarningState.self) {
            state = next
        }
    }

    public mutating func observe(_ observation: QuotaObservation, threshold: Int, now: Date) -> [QuotaWarningEvent] {
        guard let res = try? box.step(
            ObserveScalarCmd(observation: observation, lowThreshold: threshold, now: now),
            as: ObserveResp.self
        ) else { return [] }
        state = res.state
        return res.events
    }

    public mutating func observe(_ observation: QuotaObservation, thresholds: [Int], now: Date) -> [QuotaWarningEvent] {
        guard let res = try? box.step(
            ObserveCmd(observation: observation, thresholds: thresholds, now: now),
            as: ObserveResp.self
        ) else { return [] }
        state = res.state
        return res.events
    }
}
