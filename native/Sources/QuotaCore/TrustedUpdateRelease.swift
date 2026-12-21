@_exported import QuotaUpdaterCore
import Foundation

public extension TrustedUpdateRelease {
    private struct RedirectRequest: Encodable { let url: String }
    private struct ParseRequest: Encodable {
        let releaseJson: String
        let tagJson: String
        let version: String
        let platform: String
        let currentVersion: String
        let allowBeta: Bool
    }

    static func allowedDownloadRedirect(_ url: URL) -> Bool {
        (try? RustFFI.invoke(
            "policy.trusted_release_redirect_allowed",
            RedirectRequest(url: url.absoluteString),
            as: Bool.self
        )) ?? false
    }

    static func parse(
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
}
