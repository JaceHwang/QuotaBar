import Foundation

public struct ProductIdentity: Equatable, Sendable {
    private struct ResolveRequest: Encodable {
        let numeric: String
        let full: String?
        let provenanceJson: String
    }
    private struct ResolveResponse: Decodable {
        let version: String
        let development: Bool
    }

    public let version: String
    public let development: Bool

    public static func resolve(numeric: String, full: String?, provenance: Data) throws -> ProductIdentity {
        guard let json = String(data: provenance, encoding: .utf8) else {
            throw CocoaError(.fileReadCorruptFile)
        }
        do {
            let res = try RustFFI.invoke(
                "product.identity.resolve",
                ResolveRequest(numeric: numeric, full: full, provenanceJson: json),
                as: ResolveResponse.self
            )
            return ProductIdentity(version: res.version, development: res.development)
        } catch {
            throw CocoaError(.fileReadCorruptFile)
        }
    }
}
