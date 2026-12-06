import CQuotaBarFFI
import Foundation

public struct QuotaExperiencePreferences: Codable, Equatable, Sendable {
    public var moods: Bool
    public var recovery: Bool
    public var celebration: Bool
    public var recoveryNotificationEnabled: Bool { recovery || celebration }
    public var bank: Bool
    public init(moods: Bool = true, recovery: Bool = true, celebration: Bool = true, bank: Bool = true) {
        self.moods = moods
        self.recovery = recovery
        self.celebration = celebration
        self.bank = bank
    }
    public init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        moods = try values.decodeIfPresent(Bool.self, forKey: .moods) ?? true
        recovery = try values.decodeIfPresent(Bool.self, forKey: .recovery) ?? true
        celebration = try values.decodeIfPresent(Bool.self, forKey: .celebration) ?? true
        bank = try values.decodeIfPresent(Bool.self, forKey: .bank) ?? true
    }
}

public enum QuotaMood: String, Sendable, Codable {
    case good, low, exhausted, unavailable, recovered

    private struct ResolveRequest: Encodable {
        let quota: AllowanceSnapshot?
        let ready: Bool
        let now: Date
    }

    public static func resolve(_ quota: AllowanceSnapshot?, ready: Bool, now: Date) -> QuotaMood {
        (try? RustFFI.invoke(
            "policy.experience_mood",
            ResolveRequest(quota: quota, ready: ready, now: now),
            as: QuotaMood.self
        )) ?? .unavailable
    }
}

public enum BankFieldState: String, Sendable, Codable {
    case omitted, null, value
}

public enum ObservationSource: String, Sendable, Codable {
    case fullRead, notification
}

public struct QuotaObservation: Equatable, Sendable, Codable {
    private struct DecodeRequest: Encodable {
        let rawJson: String
        let epoch: String
        let sequence: Int
        let receivedAt: Date
    }

    public let epoch: String
    public let sequence: Int
    public let receivedAt: Date
    public let quota: AllowanceSnapshot
    public let bankFieldState: BankFieldState
    public let source: ObservationSource

    public init(
        epoch: String,
        sequence: Int,
        receivedAt: Date,
        quota: AllowanceSnapshot,
        bankFieldState: BankFieldState = .omitted,
        source: ObservationSource = .fullRead
    ) {
        self.epoch = epoch
        self.sequence = sequence
        self.receivedAt = receivedAt
        self.quota = quota
        self.bankFieldState = bankFieldState
        self.source = source
    }

    public static func decode(
        _ data: Data,
        epoch: String,
        sequence: Int,
        receivedAt: Date = Date()
    ) throws -> QuotaObservation {
        guard let raw = String(data: data, encoding: .utf8) else {
            throw RateLimitDecodingError.invalidJSON
        }
        return try RustFFI.invoke(
            "decode.quota_observation",
            DecodeRequest(rawJson: raw, epoch: epoch, sequence: sequence, receivedAt: receivedAt),
            as: QuotaObservation.self
        )
    }
}

public struct BankReceipt: Codable, Sendable {
    public var stage: Int
    public var expiresAt: Date
}

public struct ExperienceState: Codable, Sendable {
    public var schema = 1
    public var epoch: String
    public var receipts: [String: BankReceipt] = [:]
    public var pendingBankBaselines: Set<Int>? = nil
    public init(epoch: String = UUID().uuidString) { self.epoch = epoch }
}

public struct BankExpiryEvent: Equatable, Sendable, Codable {
    public let key: String
    public let stage: Int
    public let count: Int
    public let expiresAt: Date
}

public struct ExperienceUpdate: Sendable, Decodable {
    public var recoveries: [String] = []
    public var bank: [BankExpiryEvent] = []
}

/// Serial, platform-independent event detection backed by Rust `quotabar-policy::QuotaExperienceEngine`.
public struct QuotaExperienceEngine: Sendable {
    private struct InitConfig: Encodable {
        let state: ExperienceState
        let suppressFirstBank: Bool
    }
    private final class Box: @unchecked Sendable {
        let handle: OpaquePointer
        init(state: ExperienceState, suppressFirstBank: Bool) {
            let encoded = (try? RustFFI.makeEncoder().encode(InitConfig(state: state, suppressFirstBank: suppressFirstBank)))
                .map { String(decoding: $0, as: UTF8.self) }
            if let encoded {
                handle = encoded.withCString { quotabar_ffi_experience_new($0) }!
            } else {
                handle = quotabar_ffi_experience_new(nil)!
            }
        }
        deinit {
            quotabar_ffi_experience_free(handle)
        }
        func step<Cmd: Encodable, Res: Decodable>(_ cmd: Cmd, as _: Res.Type = Res.self) throws -> Res {
            let data = try RustFFI.makeEncoder().encode(cmd)
            let cmdStr = String(decoding: data, as: UTF8.self)
            let raw = try cmdStr.withCString { cCmd in
                try RustFFI.takeJSONString(quotabar_ffi_experience_step(handle, cCmd))
            }
            return try RustFFI.decodeEnvelope(raw, as: Res.self)
        }
    }

    private struct StateCmd: Encodable { let cmd = "state" }
    private struct ConfigureCmd: Encodable { let cmd = "configure"; let preferences: QuotaExperiencePreferences }
    private struct SuppressCmd: Encodable { let cmd = "suppressBankStages"; let stages: [Int] }
    private struct ResetCmd: Encodable { let cmd = "resetBaseline" }
    private struct RotateCmd: Encodable { let cmd = "rotateEpoch"; let newEpoch: String }
    private struct ObserveCmd: Encodable {
        let cmd = "observe"
        let observation: QuotaObservation
        let now: Date
        let bankThresholdsHours: [Int]
    }
    private struct ObserveResp: Decodable {
        let update: ExperienceUpdate
        let state: ExperienceState
    }
    private struct BankCurrentCmd: Encodable {
        let cmd = "bankEventsAreCurrent"
        let events: [BankExpiryEvent]
        let observation: QuotaObservation
        let now: Date
        let bankThresholdsHours: [Int]
    }

    private let box: Box
    public private(set) var state: ExperienceState
    public private(set) var preferences = QuotaExperiencePreferences()

    public init(state: ExperienceState, suppressFirstBank: Bool = false) {
        let b = Box(state: state, suppressFirstBank: suppressFirstBank)
        self.box = b
        self.state = (try? b.step(StateCmd(), as: ExperienceState.self)) ?? state
    }

    public mutating func configure(_ value: QuotaExperiencePreferences) {
        preferences = value
        if let next = try? box.step(ConfigureCmd(preferences: value), as: ExperienceState.self) {
            state = next
        }
    }

    public mutating func suppressBankStages(_ stages: Set<Int>) {
        if let next = try? box.step(SuppressCmd(stages: Array(stages)), as: ExperienceState.self) {
            state = next
        }
    }

    public mutating func resetBaseline() {
        if let next = try? box.step(ResetCmd(), as: ExperienceState.self) {
            state = next
        }
    }

    public mutating func rotateEpoch() {
        if let next = try? box.step(RotateCmd(newEpoch: UUID().uuidString), as: ExperienceState.self) {
            state = next
        }
    }

    public mutating func observe(
        _ o: QuotaObservation,
        now: Date,
        bankThresholds: [Int] = [72, 24]
    ) -> ExperienceUpdate {
        guard let res = try? box.step(
            ObserveCmd(observation: o, now: now, bankThresholdsHours: bankThresholds),
            as: ObserveResp.self
        ) else { return ExperienceUpdate() }
        state = res.state
        return res.update
    }

    public func bankEventsAreCurrent(
        _ events: [BankExpiryEvent],
        observation: QuotaObservation,
        now: Date,
        bankThresholds: [Int] = [72, 24]
    ) -> Bool {
        (try? box.step(
            BankCurrentCmd(
                events: events,
                observation: observation,
                now: now,
                bankThresholdsHours: bankThresholds
            ),
            as: Bool.self
        )) ?? false
    }
}
