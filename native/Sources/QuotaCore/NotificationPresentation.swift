import CQuotaBarFFI
import Foundation

public enum NotificationDeliveryMode: String, Codable, Sendable, CaseIterable {
    case bubble, system, both, off
    public var usesBubble: Bool { self == .bubble || self == .both }
    public var usesSystem: Bool { self == .system || self == .both }
}

public struct NotificationPresentationPreferences: Codable, Equatable, Sendable {
    public var schema = 1
    public var mode: NotificationDeliveryMode
    public var pausedUntil: Date?
    public init(mode: NotificationDeliveryMode = .bubble, pausedUntil: Date? = nil) {
        self.mode = mode
        self.pausedUntil = pausedUntil
    }
    private enum CodingKeys: String, CodingKey { case schema, mode, pausedUntil }
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        mode = (try? c.decode(NotificationDeliveryMode.self, forKey: .mode)) ?? .bubble
        pausedUntil = try? c.decode(Date.self, forKey: .pausedUntil)
        if (try? c.decode(Int.self, forKey: .schema)) ?? 1 != 1 {
            mode = .bubble
            pausedUntil = nil
        }
    }
    public func paused(now: Date) -> Bool { pausedUntil.map { $0 > now } ?? false }
}

public struct NotificationUnreadItem: Sendable, Decodable {
    public let message: ExperienceNotification
    public var stale: Bool
    public init(message: ExperienceNotification, stale: Bool) {
        self.message = message
        self.stale = stale
    }
}

/// Pure presentation state backed by Rust `quotabar-policy::NotificationPresentationState`.
public struct NotificationPresentationState: Sendable {
    private final class Box: @unchecked Sendable {
        let handle: OpaquePointer
        init() {
            handle = quotabar_ffi_presentation_new()!
        }
        deinit {
            quotabar_ffi_presentation_free(handle)
        }
        func step<Cmd: Encodable, Res: Decodable>(_ cmd: Cmd, as _: Res.Type = Res.self) throws -> Res {
            let data = try RustFFI.makeEncoder().encode(cmd)
            let cmdStr = String(decoding: data, as: UTF8.self)
            let raw = try cmdStr.withCString { cCmd in
                try RustFFI.takeJSONString(quotabar_ffi_presentation_step(handle, cCmd))
            }
            return try RustFFI.decodeEnvelope(raw, as: Res.self)
        }
        func stepNullable<Cmd: Encodable, Res: Decodable>(_ cmd: Cmd, as _: Res.Type = Res.self) throws -> Res? {
            let data = try RustFFI.makeEncoder().encode(cmd)
            let cmdStr = String(decoding: data, as: UTF8.self)
            let raw = try cmdStr.withCString { cCmd in
                try RustFFI.takeJSONString(quotabar_ffi_presentation_step(handle, cCmd))
            }
            return try RustFFI.decodeNullableEnvelope(raw, as: Res.self)
        }
    }

    private struct ActiveIDCmd: Encodable { let cmd = "activeId" }
    private struct EnqueueCmd: Encodable { let cmd = "enqueue"; let message: ExperienceNotification; let canPresent: Bool; let now: Date }
    private struct NextCmd: Encodable { let cmd = "next"; let canPresent: Bool; let now: Date }
    private struct ShownCmd: Encodable { let cmd = "shown"; let id: String; let now: Date }
    private struct DismissCmd: Encodable { let cmd = "dismiss"; let id: String; let read: Bool }
    private struct SetInteractingCmd: Encodable { let cmd = "setInteracting"; let value: Bool; let now: Date }
    private struct TickCmd: Encodable { let cmd = "tick"; let now: Date }
    private struct ObserveQuotaCmd: Encodable { let cmd = "observeQuota"; let observation: QuotaObservation; let now: Date }
    private struct SuspendCmd: Encodable { let cmd = "suspend" }
    private struct ForgetCmd: Encodable { let cmd = "forget"; let id: String }
    private struct CancelCmd: Encodable { let cmd = "cancel"; let epoch: String; let preservingId: String? }
    private struct UnreadCmd: Encodable { let cmd = "unread"; let now: Date }
    private struct StopCmd: Encodable { let cmd = "stop" }

    private let box = Box()

    public var activeID: String? {
        try? box.stepNullable(ActiveIDCmd(), as: String.self)
    }

    public init() {}

    public mutating func enqueue(_ m: ExperienceNotification, canPresent: Bool, now: Date) {
        _ = try? box.step(EnqueueCmd(message: m, canPresent: canPresent, now: now), as: Bool.self)
    }

    public mutating func next(canPresent: Bool, now: Date) -> ExperienceNotification? {
        try? box.stepNullable(NextCmd(canPresent: canPresent, now: now), as: ExperienceNotification.self)
    }

    public mutating func shown(id: String, now: Date) {
        _ = try? box.step(ShownCmd(id: id, now: now), as: Bool.self)
    }

    public mutating func dismiss(id: String, read: Bool) {
        _ = try? box.step(DismissCmd(id: id, read: read), as: Bool.self)
    }

    public mutating func setInteracting(_ value: Bool, now: Date) {
        _ = try? box.step(SetInteractingCmd(value: value, now: now), as: Bool.self)
    }

    @discardableResult
    public mutating func tick(now: Date) -> Bool {
        (try? box.step(TickCmd(now: now), as: Bool.self)) ?? false
    }

    @discardableResult
    public mutating func observeQuota(_ observation: QuotaObservation, now: Date) -> Bool {
        (try? box.step(ObserveQuotaCmd(observation: observation, now: now), as: Bool.self)) ?? false
    }

    public mutating func suspend() {
        _ = try? box.step(SuspendCmd(), as: Bool.self)
    }

    public mutating func forget(id: String) {
        _ = try? box.step(ForgetCmd(id: id), as: Bool.self)
    }

    public mutating func cancel(epoch: String, preserving id: String? = nil) {
        _ = try? box.step(CancelCmd(epoch: epoch, preservingId: id), as: Bool.self)
    }

    public mutating func unread(now: Date) -> [NotificationUnreadItem] {
        (try? box.step(UnreadCmd(now: now), as: [NotificationUnreadItem].self)) ?? []
    }

    public mutating func stop() {
        _ = try? box.step(StopCmd(), as: Bool.self)
    }
}
