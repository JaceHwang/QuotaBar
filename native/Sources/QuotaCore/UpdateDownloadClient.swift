import CQuotaBarFFI
import Foundation

public protocol UpdateTransport: Sendable {
    func metadata(_ url: URL, limit: Int) async throws -> Data
    func download(_ asset: UpdateAsset, to url: URL, progress: @escaping @Sendable (Int64) -> Void) async throws
}

public struct DownloadedUpdate: Sendable {
    public let release: TrustedUpdateRelease
    public let directory: URL
    public let archive: URL
    public let provenance: URL
}

public enum UpdateFileIntegrity {
    private struct Sha256Request: Encodable { let path: String }
    private struct ProvenanceRequest: Encodable {
        let rawJson: String
        let release: TrustedUpdateRelease
    }

    public static func sha256(_ url: URL) throws -> String {
        try Task.checkCancellation()
        return try RustFFI.invoke("store.sha256_file", Sha256Request(path: url.path), as: String.self)
    }

    public static func verify(_ file: URL, asset: UpdateAsset) throws {
        let values = try file.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey, .fileSizeKey])
        guard values.isRegularFile == true, values.isSymbolicLink != true, Int64(values.fileSize ?? -1) == asset.size,
              try sha256(file) == asset.sha256 else { throw CocoaError(.fileReadCorruptFile) }
    }

    public static func provenance(_ bytes: Data, release: TrustedUpdateRelease) throws {
        guard bytes.count <= 1024 * 1024 else { throw CocoaError(.fileReadTooLarge) }
        guard let raw = String(data: bytes, encoding: .utf8) else { throw CocoaError(.fileReadCorruptFile) }
        do {
            _ = try RustFFI.invoke(
                "policy.trusted_release_verify_provenance",
                ProvenanceRequest(rawJson: raw, release: release),
                as: Bool.self
            )
        } catch {
            throw CocoaError(.fileReadCorruptFile)
        }
    }
}

public struct UpdateDownloadClient: Sendable {
    private let transport: any UpdateTransport
    public init(transport: any UpdateTransport = UpdateHTTPTransport()) { self.transport = transport }

    public func download(
        version: String,
        platform: String,
        currentVersion: String,
        cache: URL,
        allowBeta: Bool = false,
        progress: @escaping @Sendable (Int64, Int64) -> Void = { _, _ in }
    ) async throws -> DownloadedUpdate {
        let metadata = try await transport.metadata(TrustedUpdateRelease.apiURL(version: version), limit: 2 * 1024 * 1024)
        var tag = try await transport.metadata(TrustedUpdateRelease.tagURL(version: version), limit: 1024 * 1024)
        for _ in 0..<2 {
            struct Ref: Decodable { struct Object: Decodable { let type: String; let sha: String }; let object: Object }
            let ref = try JSONDecoder().decode(Ref.self, from: tag)
            if ref.object.type == "commit" { break }
            guard ref.object.type == "tag", TrustedUpdateRelease.hex(ref.object.sha, count: 40) else { throw CocoaError(.fileReadCorruptFile) }
            tag = try await transport.metadata(URL(string: "https://api.github.com/repos/\(TrustedUpdateRelease.repository)/git/tags/\(ref.object.sha)")!, limit: 1024 * 1024)
        }
        let release = try TrustedUpdateRelease.parse(releaseJSON: metadata, tagJSON: tag, version: version, platform: platform, currentVersion: currentVersion, allowBeta: allowBeta)
        try Task.checkCancellation()
        let fm = FileManager.default
        let assets = try UpdateDownloadCache(root: cache)
        defer { withExtendedLifetime(assets) {} }
        let cachedArchive = try await assets.get(release.package, transport: transport) { progress($0, release.package.size) }
        let cachedProof = try await assets.get(release.provenance, transport: transport) { _ in }
        try UpdateFileIntegrity.provenance(Data(contentsOf: cachedProof), release: release)
        try Task.checkCancellation()
        let directory = cache.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try fm.createDirectory(at: directory, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700])
        do {
            let free = (try fm.attributesOfFileSystem(forPath: directory.path)[.systemFreeSize] as? NSNumber)?.int64Value ?? 0
            guard free > release.package.size + release.provenance.size + 64 * 1024 * 1024 else { throw CocoaError(.fileWriteOutOfSpace) }
            let archive = directory.appendingPathComponent(release.package.name), proof = directory.appendingPathComponent(release.provenance.name)
            try fm.copyItem(at: cachedArchive, to: archive)
            try Task.checkCancellation(); try UpdateFileIntegrity.verify(archive, asset: release.package)
            try fm.copyItem(at: cachedProof, to: proof)
            try Task.checkCancellation(); try UpdateFileIntegrity.verify(proof, asset: release.provenance)
            try UpdateFileIntegrity.provenance(Data(contentsOf: proof), release: release)
            try Task.checkCancellation()
            return DownloadedUpdate(release: release, directory: directory, archive: archive, provenance: proof)
        } catch { try? fm.removeItem(at: directory); throw error }
    }
}

/// Per-request delegate for custom URLSession test overrides.
private final class UpdateTransferGuard: NSObject, URLSessionTaskDelegate, URLSessionDownloadDelegate, @unchecked Sendable {
    let maximum: Int64
    let api: Bool
    let progress: @Sendable (Int64) -> Void
    private let lock = NSLock()
    private var redirects = 0
    init(maximum: Int64, api: Bool = false, progress: @escaping @Sendable (Int64) -> Void = { _ in }) { self.maximum = maximum; self.api = api; self.progress = progress }
    func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) {
        lock.lock(); redirects += 1; let count = redirects; lock.unlock()
        guard !api, count <= 10, let url = request.url, TrustedUpdateRelease.allowedDownloadRedirect(url) else { completionHandler(nil); task.cancel(); return }
        var redirected = request
        redirected.setValue(task.currentRequest?.value(forHTTPHeaderField: "Range"), forHTTPHeaderField: "Range")
        redirected.setValue("identity", forHTTPHeaderField: "Accept-Encoding")
        completionHandler(redirected)
    }
    func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didWriteData bytesWritten: Int64, totalBytesWritten: Int64, totalBytesExpectedToWrite: Int64) {
        if totalBytesWritten > maximum || totalBytesExpectedToWrite > maximum { downloadTask.cancel(); return }
        progress(totalBytesWritten)
    }
    func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didFinishDownloadingTo location: URL) {}
}

public final class UpdateHTTPTransport: UpdateTransport, @unchecked Sendable {
    private struct MetadataRequest: Encodable {
        let url: String
        let limit: UInt64
        let allowInsecureLoopback: Bool
    }
    private struct DownloadRequest: Encodable {
        let asset: UpdateAsset
        let destination: String
        let allowInsecureLoopback: Bool
    }
    private struct DownloadResponse: Decodable { let received: Int64 }

    private let session: URLSession?

    public init() {
        self.session = nil
    }

    public init(configuration: URLSessionConfiguration) {
        configuration.httpCookieStorage = nil
        configuration.urlCredentialStorage = nil
        configuration.urlCache = nil
        configuration.requestCachePolicy = .reloadIgnoringLocalCacheData
        configuration.timeoutIntervalForRequest = 30
        configuration.timeoutIntervalForResource = 900
        self.session = URLSession(configuration: configuration)
    }

    deinit { session?.invalidateAndCancel() }

    public func metadata(_ url: URL, limit: Int) async throws -> Data {
        guard let session else {
            return try await Task.detached {
                let text = try RustFFI.invoke(
                    "http.fetch_release_metadata",
                    MetadataRequest(url: url.absoluteString, limit: UInt64(max(0, limit)), allowInsecureLoopback: false),
                    as: String.self
                )
                return Data(text.utf8)
            }.value
        }
        guard url.scheme == "https", url.host == "api.github.com", url.port == nil, url.user == nil, url.password == nil, url.fragment == nil, url.query == nil,
              url.path.hasPrefix("/repos/\(TrustedUpdateRelease.repository)/") else { throw URLError(.unsupportedURL) }
        var request = URLRequest(url: url); request.setValue("QuotaBar", forHTTPHeaderField: "User-Agent"); request.setValue("application/vnd.github+json", forHTTPHeaderField: "Accept"); request.setValue("2022-11-28", forHTTPHeaderField: "X-GitHub-Api-Version")
        let (bytes, response) = try await session.bytes(for: request, delegate: UpdateTransferGuard(maximum: Int64(limit), api: true))
        guard let http = response as? HTTPURLResponse, http.statusCode == 200, response.url == url, response.expectedContentLength <= limit else { throw URLError(.badServerResponse) }
        var data = Data()
        for try await byte in bytes { try Task.checkCancellation(); guard data.count < limit else { throw URLError(.dataLengthExceedsMaximum) }; data.append(byte) }
        return data
    }

    private final class DownloadCancellation: @unchecked Sendable {
        let handle: OpaquePointer

        init() throws {
            guard let handle = quotabar_ffi_download_cancel_new() else {
                throw URLError(.unknown)
            }
            self.handle = handle
        }

        deinit { quotabar_ffi_download_cancel_free(handle) }
    }

    private final class DownloadProgress {
        let callback: @Sendable (Int64) -> Void

        init(_ callback: @escaping @Sendable (Int64) -> Void) {
            self.callback = callback
        }
    }

    func downloadUsingRust(
        _ asset: UpdateAsset,
        to destination: URL,
        allowInsecureLoopback: Bool = false,
        progress: @escaping @Sendable (Int64) -> Void
    ) async throws {
        let cancellation = try DownloadCancellation()
        try await withTaskCancellationHandler {
            do {
                try await Task.detached {
                    let request = DownloadRequest(
                        asset: asset, destination: destination.path, allowInsecureLoopback: allowInsecureLoopback
                    )
                    let json = String(decoding: try RustFFI.makeEncoder().encode(request), as: UTF8.self)
                    let context = Unmanaged.passRetained(DownloadProgress(progress))
                    defer { context.release() }
                    let result = json.withCString {
                        quotabar_ffi_download_asset($0, cancellation.handle, { received, data in
                            guard let data else { return }
                            Unmanaged<DownloadProgress>.fromOpaque(data).takeUnretainedValue()
                                .callback(Int64(clamping: received))
                        }, context.toOpaque())
                    }
                    _ = try RustFFI.decodeEnvelope(RustFFI.takeJSONString(result), as: DownloadResponse.self)
                }.value
            } catch {
                try Task.checkCancellation()
                throw error
            }
            try Task.checkCancellation()
        } onCancel: {
            quotabar_ffi_download_cancel_trigger(cancellation.handle)
        }
    }

    public func download(_ asset: UpdateAsset, to destination: URL, progress: @escaping @Sendable (Int64) -> Void) async throws {
        guard let session else {
            try await downloadUsingRust(asset, to: destination, progress: progress)
            return
        }
        guard asset.url.host == "github.com", asset.url.path.hasPrefix("/\(TrustedUpdateRelease.repository)/releases/download/"), asset.url.query == nil, TrustedUpdateRelease.allowedDownloadRedirect(asset.url) else { throw URLError(.unsupportedURL) }
        let fm = FileManager.default
        try Task.checkCancellation(); try UpdateDownloadCache.rejectLink(destination)
        var offset = ((try? fm.attributesOfItem(atPath: destination.path)[.size]) as? NSNumber)?.int64Value ?? 0
        if offset > asset.size { offset = 0 }
        if offset == asset.size {
            do { try UpdateFileIntegrity.verify(destination, asset: asset); progress(offset); return }
            catch is CancellationError { throw CancellationError() }
            catch { try fm.removeItem(at: destination); offset = 0 }
        }
        for attempt in 0...1 {
            var request = URLRequest(url: asset.url)
            request.setValue("QuotaBar", forHTTPHeaderField: "User-Agent")
            request.setValue("identity", forHTTPHeaderField: "Accept-Encoding")
            if offset > 0 { request.setValue("bytes=\(offset)-", forHTTPHeaderField: "Range") }
            let (bytes, response) = try await session.bytes(for: request, delegate: UpdateTransferGuard(maximum: asset.size))
            guard let http = response as? HTTPURLResponse else { throw URLError(.badServerResponse) }
            if http.statusCode == 416 && offset > 0 && attempt == 0 { offset = 0; continue }
            let encoding = http.value(forHTTPHeaderField: "Content-Encoding")?.lowercased() ?? "identity"
            guard encoding == "identity" else { throw URLError(.badServerResponse) }
            if http.statusCode == 206 {
                let expected = "bytes \(offset)-\(asset.size - 1)/\(asset.size)"
                guard offset > 0, http.value(forHTTPHeaderField: "Content-Range")?.lowercased() == expected else { throw URLError(.badServerResponse) }
            } else if http.statusCode == 200 { offset = 0 }
            else { throw URLError(.badServerResponse) }
            guard response.expectedContentLength <= asset.size - offset else { throw URLError(.dataLengthExceedsMaximum) }
            try UpdateDownloadCache.rejectLink(destination)
            if !fm.fileExists(atPath: destination.path) { try Data().write(to: destination, options: .withoutOverwriting) }
            let output = try FileHandle(forWritingTo: destination)
            defer { try? output.close() }
            if offset == 0 { try output.truncate(atOffset: 0) }
            else {
                guard try output.seekToEnd() == UInt64(offset) else { throw URLError(.cannotWriteToFile) }
            }
            var buffer = Data(); buffer.reserveCapacity(65536)
            var received = offset
            progress(received)
            do {
                for try await byte in bytes {
                    try Task.checkCancellation()
                    guard received < asset.size else { throw URLError(.dataLengthExceedsMaximum) }
                    buffer.append(byte); received += 1
                    if buffer.count == 65536 {
                        try output.write(contentsOf: buffer); buffer.removeAll(keepingCapacity: true)
                        progress(received)
                    }
                }
                if !buffer.isEmpty { try output.write(contentsOf: buffer); buffer.removeAll() }
            } catch {
                if !buffer.isEmpty { try? output.write(contentsOf: buffer) }
                throw error
            }
            guard received == asset.size else { throw URLError(.networkConnectionLost) }
            try output.close(); try Task.checkCancellation()
            do { try UpdateFileIntegrity.verify(destination, asset: asset) }
            catch is CancellationError { throw CancellationError() }
            catch { try? fm.removeItem(at: destination); throw error }
            progress(received); return
        }
        throw URLError(.badServerResponse)
    }
}
