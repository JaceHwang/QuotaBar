import Foundation

/// Original eligibility never expands when the user enables a channel later.
public struct NotificationDeliverySnapshot: Sendable, Codable {
    private struct CreateReq: Encodable {
        let op = "create"
        let category: NotificationCategory
        let preferences: NotificationPolicyPreferences
        let now: Date
        let thresholdValue: Int?
    }
    private struct RestrictReq: Encodable {
        let op = "restrict"
        let snapshot: NotificationDeliverySnapshot
        let preferences: NotificationPolicyPreferences
        let now: Date
    }
    private struct AllowsReq: Encodable {
        let op = "allows"
        let snapshot: NotificationDeliverySnapshot
        let channel: NotificationChannel
        let preferences: NotificationPolicyPreferences
        let now: Date
    }
    private struct RecordReq: Encodable {
        let op = "recordAccepted"
        let snapshot: NotificationDeliverySnapshot
        let channel: NotificationChannel
    }

    public let category: NotificationCategory
    public let threshold: Int?
    public private(set) var eligible: Set<NotificationChannel>
    public private(set) var accepted: Set<NotificationChannel> = []

    public init(
        category: NotificationCategory,
        preferences: NotificationPolicyPreferences,
        now: Date,
        threshold: Int? = nil
    ) {
        if let created = try? RustFFI.invoke(
            "policy.notification_snapshot_step",
            CreateReq(category: category, preferences: preferences, now: now, thresholdValue: threshold),
            as: NotificationDeliverySnapshot.self
        ) {
            self = created
        } else {
            self.category = category
            self.threshold = threshold
            self.eligible = []
        }
    }

    public mutating func restrict(to preferences: NotificationPolicyPreferences, now: Date) {
        if let updated = try? RustFFI.invoke(
            "policy.notification_snapshot_step",
            RestrictReq(snapshot: self, preferences: preferences, now: now),
            as: NotificationDeliverySnapshot.self
        ) {
            self = updated
        }
    }

    public func allows(_ channel: NotificationChannel, preferences: NotificationPolicyPreferences, now: Date) -> Bool {
        (try? RustFFI.invoke(
            "policy.notification_snapshot_step",
            AllowsReq(snapshot: self, channel: channel, preferences: preferences, now: now),
            as: Bool.self
        )) ?? false
    }

    public mutating func recordAccepted(_ channel: NotificationChannel) {
        if let updated = try? RustFFI.invoke(
            "policy.notification_snapshot_step",
            RecordReq(snapshot: self, channel: channel),
            as: NotificationDeliverySnapshot.self
        ) {
            self = updated
        }
    }
}
