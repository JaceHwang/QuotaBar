import CQuotaBarFFI
import Foundation

/// Serialized durable attempts backed by Rust `quotabar-store::BarkDeliveryStore`.
public final class BarkDeliveryStore: @unchecked Sendable {
    private struct StatusCmd: Encodable { let cmd = "status" }
    private struct StatusResp: Decodable {
        let needsBaseline: Bool
        let hasPersistenceError: Bool
    }
    private struct ReserveCmd: Encodable {
        let cmd = "reserve"
        let identity: BarkEventIdentity
        let now: Date
        let protected: [BarkEventIdentity]
    }
    private struct MarkAcceptedCmd: Encodable {
        let cmd = "markAccepted"
        let identity: BarkEventIdentity
        let now: Date
    }
    private struct EstablishBaselineCmd: Encodable {
        let cmd = "establishBaseline"
        let identities: [BarkEventIdentity]
        let now: Date
    }

    private let handle: OpaquePointer

    public init(url: URL) {
        self.handle = url.path.withCString { cPath in
            quotabar_ffi_bark_delivery_open(cPath)
        }!
    }

    deinit {
        quotabar_ffi_bark_delivery_free(handle)
    }

    public var needsBaseline: Bool {
        (try? step(StatusCmd(), as: StatusResp.self))?.needsBaseline ?? false
    }

    public var hasPersistenceError: Bool {
        (try? step(StatusCmd(), as: StatusResp.self))?.hasPersistenceError ?? false
    }

    public func reserve(
        identity: BarkEventIdentity,
        now: Date,
        protected: Set<BarkEventIdentity> = []
    ) -> Bool {
        (try? step(ReserveCmd(identity: identity, now: now, protected: Array(protected)), as: Bool.self)) ?? false
    }

    public func markAccepted(identity: BarkEventIdentity, now: Date) {
        _ = try? step(MarkAcceptedCmd(identity: identity, now: now), as: Bool.self)
    }

    public func establishBaseline(identities: [BarkEventIdentity], now: Date) -> Bool {
        (try? step(EstablishBaselineCmd(identities: identities, now: now), as: Bool.self)) ?? false
    }

    private func step<Cmd: Encodable, Res: Decodable>(_ cmd: Cmd, as _: Res.Type = Res.self) throws -> Res {
        let data = try RustFFI.makeEncoder().encode(cmd)
        let cmdStr = String(decoding: data, as: UTF8.self)
        let raw = try cmdStr.withCString { cCmd in
            try RustFFI.takeJSONString(quotabar_ffi_bark_delivery_step(handle, cCmd))
        }
        return try RustFFI.decodeEnvelope(raw, as: Res.self)
    }
}
