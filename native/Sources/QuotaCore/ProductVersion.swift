import Foundation

/// Restricted, deterministic version identity shared by stable and beta updates, backed by Rust `quotabar-model`.
public struct ProductVersion: Comparable, Sendable, Equatable {
    private struct ParseRequest: Encodable { let raw: String }
    private struct ParseResponse: Decodable {
        let major: Int
        let minor: Int
        let patch: Int
        let betaNumber: Int?
        let isBeta: Bool
        let numericVersion: String
    }
    private struct CompareRequest: Encodable { let lhs: String; let rhs: String }

    public let major: Int
    public let minor: Int
    public let patch: Int
    public let beta: Int?

    public init(_ value: String) throws {
        do {
            let parsed = try RustFFI.invoke("product.version.parse", ParseRequest(raw: value), as: ParseResponse.self)
            major = parsed.major
            minor = parsed.minor
            patch = parsed.patch
            beta = parsed.betaNumber
        } catch {
            throw CocoaError(.fileReadCorruptFile)
        }
    }

    public var isBeta: Bool { beta != nil }
    public var numericVersion: String { "\(major).\(minor).\(patch)" }
    private var rawValue: String { beta.map { "\(numericVersion)-beta.\($0)" } ?? numericVersion }

    public static func < (lhs: ProductVersion, rhs: ProductVersion) -> Bool {
        (try? RustFFI.invoke("product.version.compare", CompareRequest(lhs: lhs.rawValue, rhs: rhs.rawValue), as: Int32.self)) == -1
    }
}
