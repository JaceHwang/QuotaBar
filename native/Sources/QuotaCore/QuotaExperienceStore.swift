import Foundation

public final class QuotaExperienceStore {
    private struct LoadRequest: Encodable { let path: String }
    private struct LoadResponse: Decodable {
        let state: ExperienceState
        let corrupted: Bool
    }
    private struct SaveRequest: Encodable { let path: String; let state: ExperienceState }

    private let url: URL
    public private(set) var corrupted = false

    public init(url: URL) { self.url = url }

    public func load() -> ExperienceState {
        guard let res = try? RustFFI.invoke(
            "store.experience.load",
            LoadRequest(path: url.path),
            as: LoadResponse.self
        ) else {
            return ExperienceState()
        }
        corrupted = res.corrupted
        return res.state
    }

    public func save(_ state: ExperienceState) throws {
        _ = try RustFFI.invoke("store.experience.save", SaveRequest(path: url.path, state: state), as: Bool.self)
    }
}
