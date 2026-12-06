import Foundation

public final class UpdateChannelStore {
    private struct LoadRequest: Encodable { let path: String }
    private struct SaveRequest: Encodable { let path: String; let enabled: Bool }

    private let url: URL
    public init(url: URL) { self.url = url }

    public func load() -> Bool {
        (try? RustFFI.invoke("store.update_channel.load", LoadRequest(path: url.path), as: Bool.self)) ?? false
    }

    public func save(enabled: Bool) throws {
        do {
            _ = try RustFFI.invoke("store.update_channel.save", SaveRequest(path: url.path, enabled: enabled), as: Bool.self)
        } catch {
            throw CocoaError(.fileWriteUnknown)
        }
    }
}
