import Foundation

public final class QuotaWarningStore {
    private struct LoadRequest: Encodable { let path: String }
    private struct SaveRequest: Encodable { let path: String; let state: QuotaWarningState }

    private let url: URL
    public init(url: URL) { self.url = url }

    public func load() -> QuotaWarningState {
        (try? RustFFI.invoke("store.warning.load", LoadRequest(path: url.path), as: QuotaWarningState.self))
            ?? QuotaWarningState()
    }

    public func save(_ state: QuotaWarningState) throws {
        _ = try RustFFI.invoke("store.warning.save", SaveRequest(path: url.path, state: state), as: Bool.self)
    }
}
