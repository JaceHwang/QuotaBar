import CQuotaBarFFI
import Foundation

public struct MessageCenterKey: Codable, Hashable, Sendable {
    public let id: String
    public let generation: String
    public let epoch: String?
    public init(id: String, generation: String = "initial", epoch: String? = nil) {
        self.id = id
        self.generation = generation
        self.epoch = epoch
    }
}

public struct MessageCenterRecord: Codable, Equatable, Sendable {
    public let key: MessageCenterKey
    public let category: NotificationCategory
    public var title: String
    public var body: String
    public let createdAtMilliseconds: Int64
    public var readAtMilliseconds: Int64?
    public var channels: Set<NotificationChannel>
    public var createdAt: Date { Date(timeIntervalSince1970: Double(createdAtMilliseconds) / 1000) }
    public init(
        key: MessageCenterKey,
        category: NotificationCategory,
        title: String,
        body: String,
        createdAtMilliseconds: Int64,
        readAtMilliseconds: Int64? = nil,
        channels: Set<NotificationChannel>
    ) {
        self.key = key
        self.category = category
        self.title = title
        self.body = body
        self.createdAtMilliseconds = createdAtMilliseconds
        self.readAtMilliseconds = readAtMilliseconds
        self.channels = channels
    }
}

/// Durable business-message snapshots backed by Rust `quotabar-store::MessageCenterStore`.
public final class MessageCenterStore {
    private struct SnapshotCmd: Encodable { let cmd = "snapshot" }
    private struct ReloadCmd: Encodable { let cmd = "reload" }
    private struct AppendManyCmd: Encodable { let cmd = "appendMany"; let records: [MessageCenterRecord] }
    private struct MarkReadCmd: Encodable { let cmd = "markRead"; let key: MessageCenterKey; let atMilliseconds: Int64 }
    private struct MarkAllReadCmd: Encodable { let cmd = "markAllRead"; let atMilliseconds: Int64 }
    private struct DeleteCmd: Encodable { let cmd = "delete"; let key: MessageCenterKey }
    private struct ClearReadCmd: Encodable { let cmd = "clearRead" }
    private struct IsPersistedCmd: Encodable { let cmd = "isPersisted"; let key: MessageCenterKey }

    private struct StoreSnapshot: Decodable {
        let persisted: Bool
        let records: [MessageCenterRecord]
        let unreadCount: Int
        let hasUnpersistedMessages: Bool
        let error: String?
    }

    private let handle: OpaquePointer
    public private(set) var records: [MessageCenterRecord] = []
    public private(set) var error: String?
    public private(set) var unreadCount: Int = 0
    public private(set) var hasUnpersistedMessages: Bool = false

    public init(url: URL) {
        self.handle = url.path.withCString { cPath in
            quotabar_ffi_message_center_open(cPath)
        }!
        applySnapshot(try? step(SnapshotCmd(), as: StoreSnapshot.self))
    }

    deinit {
        quotabar_ffi_message_center_free(handle)
    }

    public func isPersisted(_ key: MessageCenterKey) -> Bool {
        (try? step(IsPersistedCmd(key: key), as: Bool.self)) ?? false
    }

    @discardableResult
    public func reload() -> Bool {
        let snap = try? step(ReloadCmd(), as: StoreSnapshot.self)
        applySnapshot(snap)
        return snap?.persisted ?? false
    }

    @discardableResult
    public func append(_ row: MessageCenterRecord) -> Bool {
        append([row])
    }

    @discardableResult
    public func append(_ rows: [MessageCenterRecord]) -> Bool {
        let snap = try? step(AppendManyCmd(records: rows), as: StoreSnapshot.self)
        applySnapshot(snap)
        return snap?.persisted ?? false
    }

    @discardableResult
    public func markRead(_ key: MessageCenterKey, atMilliseconds time: Int64) -> Bool {
        let snap = try? step(MarkReadCmd(key: key, atMilliseconds: time), as: StoreSnapshot.self)
        applySnapshot(snap)
        return snap?.persisted ?? false
    }

    @discardableResult
    public func markAllRead(atMilliseconds time: Int64) -> Bool {
        let snap = try? step(MarkAllReadCmd(atMilliseconds: time), as: StoreSnapshot.self)
        applySnapshot(snap)
        return snap?.persisted ?? false
    }

    @discardableResult
    public func delete(_ key: MessageCenterKey) -> Bool {
        let snap = try? step(DeleteCmd(key: key), as: StoreSnapshot.self)
        applySnapshot(snap)
        return snap?.persisted ?? false
    }

    @discardableResult
    public func clearRead() -> Bool {
        let snap = try? step(ClearReadCmd(), as: StoreSnapshot.self)
        applySnapshot(snap)
        return snap?.persisted ?? false
    }

    private func applySnapshot(_ snap: StoreSnapshot?) {
        guard let snap else { return }
        records = snap.records
        error = snap.error
        unreadCount = snap.unreadCount
        hasUnpersistedMessages = snap.hasUnpersistedMessages
    }

    private func step<Cmd: Encodable, Res: Decodable>(_ cmd: Cmd, as _: Res.Type = Res.self) throws -> Res {
        let data = try RustFFI.makeEncoder().encode(cmd)
        let cmdStr = String(decoding: data, as: UTF8.self)
        let raw = try cmdStr.withCString { cCmd in
            try RustFFI.takeJSONString(quotabar_ffi_message_center_step(handle, cCmd))
        }
        return try RustFFI.decodeEnvelope(raw, as: Res.self)
    }
}
