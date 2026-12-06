import Foundation

public enum ExperienceNotificationKind: Int, Sendable, Codable {
    case recovery = 0, bank = 1, update = 2, test = 3

    public init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        if let str = try? container.decode(String.self) {
            switch str {
            case "recovery": self = .recovery
            case "bank": self = .bank
            case "update": self = .update
            case "test": self = .test
            default:
                throw DecodingError.dataCorruptedError(in: container, debugDescription: "Unknown kind \(str)")
            }
            return
        }
        let raw = try container.decode(Int.self)
        guard let value = Self(rawValue: raw) else {
            throw DecodingError.dataCorruptedError(in: container, debugDescription: "Unknown kind \(raw)")
        }
        self = value
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.singleValueContainer()
        switch self {
        case .recovery: try container.encode("recovery")
        case .bank: try container.encode("bank")
        case .update: try container.encode("update")
        case .test: try container.encode("test")
        }
    }
}

public struct ExperienceNotification: Sendable, Codable {
    public let reminderGeneration: String
    public let id: String
    public var deliveryToken: String? = nil
    public let category: NotificationCategory?
    public let reminderThreshold: Int?
    public var priority: Int {
        category?.priority ?? (kind == .test ? 5 : kind == .recovery ? 2 : kind == .bank ? 3 : 4)
    }
    public let kind: ExperienceNotificationKind
    public let epoch: String?
    public let title: String
    public let body: String
    public let createdAt: Date
    public var validUntil: Date? = nil

    public init(
        id: String,
        kind: ExperienceNotificationKind,
        epoch: String?,
        title: String,
        body: String,
        createdAt: Date,
        validUntil: Date? = nil,
        reminderGeneration: String = "initial",
        category: NotificationCategory? = nil,
        reminderThreshold: Int? = nil
    ) {
        self.category = category
        self.reminderThreshold = reminderThreshold
        self.reminderGeneration = reminderGeneration
        self.id = id
        self.kind = kind
        self.epoch = epoch
        self.title = title
        self.body = body
        self.createdAt = createdAt
        self.validUntil = validUntil
    }

    public func valid(now: Date) -> Bool {
        now >= createdAt.addingTimeInterval(-5)
            && (validUntil.map { now < $0 } ?? true)
            && (kind != .recovery || now.timeIntervalSince(createdAt) <= 300)
    }
}

public struct ExperienceNotificationQueue {
    private var messages: [ExperienceNotification] = []
    public init() {}
    public mutating func enqueue(_ message: ExperienceNotification) {
        guard !messages.contains(where: { $0.id == message.id }) else { return }
        messages.append(message)
        messages.sort { $0.priority < $1.priority }
        if messages.count > 32 { messages.removeLast() }
    }
    public mutating func cancel(epoch: String) { messages.removeAll { $0.epoch == epoch } }
    public mutating func next(now: Date) -> ExperienceNotification? {
        messages.removeAll { !$0.valid(now: now) }
        return messages.isEmpty ? nil : messages.removeFirst()
    }
}

public struct ExperienceCopy {
    private struct MoodLabelReq: Encodable { let op = "moodLabel"; let language: String; let mood: QuotaMood }
    private struct PeriodReq: Encodable { let op = "period"; let language: String; let minutes: Int? }
    private struct RecoveryBodyReq: Encodable { let op = "recoveryBody"; let language: String; let quota: AllowanceSnapshot }
    private struct BankBodyReq: Encodable {
        let op = "bankBody"
        let language: String
        let events: [BankExpiryEvent]
        let tzOffsetSecs: Int32
    }

    private let language: CodexDisplayLanguage
    public init(_ language: CodexDisplayLanguage) { self.language = language }

    public func text(_ en: String, _ zh: String, _ tw: String) -> String {
        switch language {
        case .english: return en
        case .simplifiedChinese: return zh
        case .traditionalChinese: return tw
        }
    }

    public func period(_ minutes: Int?) -> String {
        (try? RustFFI.invoke(
            "policy.experience_copy",
            PeriodReq(language: language.ffiWireValue, minutes: minutes),
            as: String.self
        )) ?? ""
    }

    public func moodLabel(_ mood: QuotaMood) -> String {
        (try? RustFFI.invoke(
            "policy.experience_copy",
            MoodLabelReq(language: language.ffiWireValue, mood: mood),
            as: String.self
        )) ?? ""
    }

    public func recoveryBody(_ quota: AllowanceSnapshot) -> String {
        (try? RustFFI.invoke(
            "policy.experience_copy",
            RecoveryBodyReq(language: language.ffiWireValue, quota: quota),
            as: String.self
        )) ?? ""
    }

    public func bankBody(_ events: [BankExpiryEvent]) -> String {
        let reference = events.map(\.expiresAt).min() ?? Date()
        return (try? RustFFI.invoke(
            "policy.experience_copy",
            BankBodyReq(
                language: language.ffiWireValue,
                events: events,
                tzOffsetSecs: TimeZone.current.ffiOffsetSeconds(for: reference)
            ),
            as: String.self
        )) ?? ""
    }
}
