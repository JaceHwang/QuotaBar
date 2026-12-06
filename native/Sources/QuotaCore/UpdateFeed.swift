import Foundation

public struct UpdateRelease: Codable, Sendable, Equatable {
    public let version: String
    public let minOS: String
    public let releaseNotesURL: URL
    public var summary: String? = nil
    public var releaseNotes: String? = nil
    public var notificationSummary: String? {
        let value = summary?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        return value.isEmpty ? nil : String(value.prefix(240))
    }
}

public enum UpdateFeed {
    public struct Selection: Sendable, Equatable, Decodable {
        public let release: UpdateRelease?
        public let betaError: Bool
    }

    public static let endpoint = ProductLinks.updateFeedEndpoint

    private struct SelectRequest: Encodable {
        let rawJson: String
        let platform: String
        let current: String
        let os: String
        let allowBeta: Bool
    }
    private struct VersionPartsRequest: Encodable {
        let value: String
        let allowTwoParts: Bool
    }

    public static func select(
        in data: Data,
        platform: String,
        current: String,
        os: String,
        allowBeta: Bool
    ) throws -> Selection {
        guard data.count <= 262_144 else { throw CocoaError(.fileReadTooLarge) }
        guard let raw = String(data: data, encoding: .utf8) else { throw CocoaError(.fileReadCorruptFile) }
        do {
            return try RustFFI.invoke(
                "policy.update_feed_select",
                SelectRequest(rawJson: raw, platform: platform, current: current, os: os, allowBeta: allowBeta),
                as: Selection.self
            )
        } catch let err as RustFFIError {
            if err.code == "too_large" { throw CocoaError(.fileReadTooLarge) }
            throw CocoaError(.fileReadCorruptFile)
        } catch {
            throw CocoaError(.fileReadCorruptFile)
        }
    }

    public static func versionParts(_ value: String, os: Bool = false) throws -> [Int] {
        do {
            return try RustFFI.invoke(
                "policy.update_feed_version_parts",
                VersionPartsRequest(value: value, allowTwoParts: os),
                as: [Int].self
            )
        } catch {
            throw CocoaError(.fileReadCorruptFile)
        }
    }

    public static func available(
        in data: Data,
        platform: String,
        current: String,
        os: String
    ) throws -> UpdateRelease? {
        try select(in: data, platform: platform, current: current, os: os, allowBeta: false).release
    }
}

public struct UpdateReminderPolicy: Codable, Sendable, Equatable {
    private struct ShouldNotifyReq: Encodable {
        let op = "shouldNotify"
        let policy: UpdateReminderPolicy
        let version: String
        let now: Date
    }
    private struct RecordReq: Encodable {
        let op = "recordNotification"
        let policy: UpdateReminderPolicy
        let version: String
        let attempted: UpdateReminderPolicy
    }

    public var notifiedVersion: String?
    public var skippedVersion: String?
    public var snoozeUntil: Date?

    public init() {}

    public mutating func recordNotification(_ version: String, attempted: UpdateReminderPolicy) {
        if let updated = try? RustFFI.invoke(
            "policy.update_reminder_step",
            RecordReq(policy: self, version: version, attempted: attempted),
            as: UpdateReminderPolicy.self
        ) {
            self = updated
        }
    }

    public func shouldNotify(_ version: String, now: Date) -> Bool {
        (try? RustFFI.invoke(
            "policy.update_reminder_step",
            ShouldNotifyReq(policy: self, version: version, now: now),
            as: Bool.self
        )) ?? false
    }
}
