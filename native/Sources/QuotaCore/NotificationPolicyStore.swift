import Foundation

/// File ownership backed by Rust `quotabar-store::NotificationPolicyStore`.
public final class NotificationPolicyStore {
    private struct LoadRequest: Encodable {
        let path: String
        let legacy: LegacyNotificationPreferences?
    }
    private struct LoadResponse: Decodable {
        let preferences: NotificationPolicyPreferences
        let corrupted: Bool
    }
    private struct SaveRequest: Encodable {
        let path: String
        let preferences: NotificationPolicyPreferences
    }

    private let url: URL
    public private(set) var corrupted = false

    public init(url: URL) { self.url = url }

    public func loadOrMigrate(legacy: LegacyNotificationPreferences?) throws -> NotificationPolicyPreferences {
        let res = try RustFFI.invoke(
            "store.notification_policy.load",
            LoadRequest(path: url.path, legacy: legacy),
            as: LoadResponse.self
        )
        corrupted = res.corrupted
        return res.preferences
    }

    public func save(_ value: NotificationPolicyPreferences) throws {
        _ = try RustFFI.invoke(
            "store.notification_policy.save",
            SaveRequest(path: url.path, preferences: value),
            as: Bool.self
        )
        corrupted = false
    }
}
