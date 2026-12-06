import Foundation

public struct UpdateAsset: Sendable, Equatable, Codable {
    public let name: String
    public let url: URL
    public let size: Int64
    public let sha256: String
}

public struct TrustedUpdateRelease: Sendable, Equatable, Codable {
    public let version: String
    public let platform: String
    public let sourceCommit: String
    public let package: UpdateAsset
    public let provenance: UpdateAsset
    public static let repository = "JaceHwang/QuotaBar"
    public static let maxDownloadBytes: Int64 = 512 * 1024 * 1024

    private struct RedirectRequest: Encodable { let url: String }
    private struct ParseRequest: Encodable {
        let releaseJson: String
        let tagJson: String
        let version: String
        let platform: String
        let currentVersion: String
        let allowBeta: Bool
    }

    public static func apiURL(version: String) throws -> URL {
        _ = try ProductVersion(version)
        return URL(string: "https://api.github.com/repos/\(repository)/releases/tags/v\(version)")!
    }

    public static func tagURL(version: String) throws -> URL {
        _ = try ProductVersion(version)
        return URL(string: "https://api.github.com/repos/\(repository)/git/ref/tags/v\(version)")!
    }

    public static func allowedDownloadRedirect(_ url: URL) -> Bool {
        (try? RustFFI.invoke(
            "policy.trusted_release_redirect_allowed",
            RedirectRequest(url: url.absoluteString),
            as: Bool.self
        )) ?? false
    }

    public static func parse(
        releaseJSON: Data,
        tagJSON: Data,
        version: String,
        platform: String,
        currentVersion: String,
        allowBeta: Bool = false
    ) throws -> TrustedUpdateRelease {
        guard let relStr = String(data: releaseJSON, encoding: .utf8),
              let tagStr = String(data: tagJSON, encoding: .utf8) else {
            throw CocoaError(.fileReadCorruptFile)
        }
        do {
            return try RustFFI.invoke(
                "policy.trusted_release_parse",
                ParseRequest(
                    releaseJson: relStr,
                    tagJson: tagStr,
                    version: version,
                    platform: platform,
                    currentVersion: currentVersion,
                    allowBeta: allowBeta
                ),
                as: TrustedUpdateRelease.self
            )
        } catch {
            throw CocoaError(.fileReadCorruptFile)
        }
    }

    public static func hex(_ value: String, count: Int) -> Bool {
        value.utf8.count == count && value.utf8.allSatisfy { (48...57).contains($0) || (97...102).contains($0) }
    }
}

public enum ApplicationUpdatePhase: String, Codable, Sendable {
    case idle, resolving, downloading, verifying, preparing, handingOff, installing, succeeded, rolledBack, failed, cancelled
    public var canCancel: Bool { [.resolving, .downloading, .verifying, .preparing].contains(self) }
    public var busy: Bool { canCancel || self == .handingOff || self == .installing }
}

public struct ApplicationUpdateProgress: Sendable, Equatable {
    public let phase: ApplicationUpdatePhase
    public let received: Int64
    public let total: Int64
    public let failure: String?
    public init(_ phase: ApplicationUpdatePhase, received: Int64 = 0, total: Int64 = 0, failure: String? = nil) {
        self.phase = phase
        self.received = received
        self.total = total
        self.failure = failure
    }
}
