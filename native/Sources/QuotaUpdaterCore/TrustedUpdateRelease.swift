import CryptoKit
import Foundation

public struct UpdateAsset: Sendable, Equatable, Codable {
    public let name: String
    public let url: URL
    public let size: Int64
    public let sha256: String

    public init(name: String, url: URL, size: Int64, sha256: String) {
        self.name = name
        self.url = url
        self.size = size
        self.sha256 = sha256
    }
}

public struct TrustedUpdateRelease: Sendable, Equatable, Codable {
    public let version: String
    public let platform: String
    public let sourceCommit: String
    public let package: UpdateAsset
    public let provenance: UpdateAsset
    public static let repository = "JaceHwang/QuotaBar"
    public static let maxDownloadBytes: Int64 = 512 * 1024 * 1024

    public init(
        version: String,
        platform: String,
        sourceCommit: String,
        package: UpdateAsset,
        provenance: UpdateAsset
    ) {
        self.version = version
        self.platform = platform
        self.sourceCommit = sourceCommit
        self.package = package
        self.provenance = provenance
    }

    public static func apiURL(version: String) throws -> URL {
        _ = try ProductVersion(version)
        return URL(string: "https://api.github.com/repos/\(repository)/releases/tags/v\(version)")!
    }

    public static func tagURL(version: String) throws -> URL {
        _ = try ProductVersion(version)
        return URL(string: "https://api.github.com/repos/\(repository)/git/ref/tags/v\(version)")!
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

public struct DownloadedUpdate: Sendable {
    public let release: TrustedUpdateRelease
    public let directory: URL
    public let archive: URL
    public let provenance: URL

    public init(release: TrustedUpdateRelease, directory: URL, archive: URL, provenance: URL) {
        self.release = release
        self.directory = directory
        self.archive = archive
        self.provenance = provenance
    }
}

public enum UpdateFileIntegrity {
    public static func sha256(_ url: URL) throws -> String {
        try Task.checkCancellation()
        let values = try url.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey])
        guard values.isRegularFile == true, values.isSymbolicLink != true else {
            throw CocoaError(.fileReadCorruptFile)
        }
        let handle = try FileHandle(forReadingFrom: url)
        defer { try? handle.close() }
        var hasher = SHA256()
        while true {
            try Task.checkCancellation()
            let chunk = try handle.read(upToCount: 1024 * 1024) ?? Data()
            if chunk.isEmpty { break }
            hasher.update(data: chunk)
        }
        let digest = hasher.finalize()
        return digest.map { String(format: "%02x", $0) }.joined()
    }

    public static func verify(_ file: URL, asset: UpdateAsset) throws {
        let values = try file.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey, .fileSizeKey])
        guard values.isRegularFile == true, values.isSymbolicLink != true, Int64(values.fileSize ?? -1) == asset.size,
              try sha256(file) == asset.sha256 else { throw CocoaError(.fileReadCorruptFile) }
    }

    public static func provenance(_ bytes: Data, release: TrustedUpdateRelease) throws {
        guard bytes.count <= 1024 * 1024 else { throw CocoaError(.fileReadTooLarge) }
        guard let doc = (try? JSONSerialization.jsonObject(with: bytes)) as? [String: Any],
              let kind = doc["kind"] as? String,
              let dirtyObj = doc["workingTreeDirty"] as? NSNumber,
              CFGetTypeID(dirtyObj) == CFBooleanGetTypeID(),
              let version = doc["version"] as? String,
              let releaseTag = doc["releaseTag"] as? String,
              let sourceCommit = doc["sourceCommit"] as? String,
              kind == "release",
              !dirtyObj.boolValue,
              version == release.version,
              releaseTag == "v\(release.version)",
              sourceCommit == release.sourceCommit else {
            throw CocoaError(.fileReadCorruptFile)
        }
    }
}
