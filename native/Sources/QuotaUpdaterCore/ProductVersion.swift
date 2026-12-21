import Foundation

/// Restricted, deterministic version identity shared by stable and beta updates.
public struct ProductVersion: Comparable, Sendable, Equatable {
    private static let maxNumericPart = 65_534
    private static let maxBetaPart = 2_147_483_647

    public let major: Int
    public let minor: Int
    public let patch: Int
    public let beta: Int?

    public init(_ value: String) throws {
        guard !value.isEmpty, value.utf8.count <= 128 else {
            throw CocoaError(.fileReadCorruptFile)
        }
        let numericSubstring: Substring
        let parsedBeta: Int?
        if let range = value.range(of: "-beta.") {
            numericSubstring = value[..<range.lowerBound]
            let betaSubstring = value[range.upperBound...]
            guard let betaNum = Self.parseCanonicalPart(betaSubstring, min: 1, max: Self.maxBetaPart) else {
                throw CocoaError(.fileReadCorruptFile)
            }
            parsedBeta = betaNum
        } else {
            numericSubstring = value[...]
            parsedBeta = nil
        }

        let parts = numericSubstring.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count == 3,
              let parsedMajor = Self.parseCanonicalPart(parts[0], min: 0, max: Self.maxNumericPart),
              let parsedMinor = Self.parseCanonicalPart(parts[1], min: 0, max: Self.maxNumericPart),
              let parsedPatch = Self.parseCanonicalPart(parts[2], min: 0, max: Self.maxNumericPart) else {
            throw CocoaError(.fileReadCorruptFile)
        }

        major = parsedMajor
        minor = parsedMinor
        patch = parsedPatch
        beta = parsedBeta
    }

    public var isBeta: Bool { beta != nil }
    public var numericVersion: String { "\(major).\(minor).\(patch)" }

    public static func < (lhs: ProductVersion, rhs: ProductVersion) -> Bool {
        if lhs.major != rhs.major { return lhs.major < rhs.major }
        if lhs.minor != rhs.minor { return lhs.minor < rhs.minor }
        if lhs.patch != rhs.patch { return lhs.patch < rhs.patch }
        switch (lhs.beta, rhs.beta) {
        case (nil, nil):
            return false
        case (.some, nil):
            return true
        case (nil, .some):
            return false
        case let (.some(a), .some(b)):
            return a < b
        }
    }

    public static func osVersionParts(_ value: String) throws -> [Int] {
        let parts = value.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count == 2 || parts.count == 3 else {
            throw CocoaError(.fileReadCorruptFile)
        }
        var out = [0, 0, 0]
        for (idx, part) in parts.enumerated() {
            guard let parsed = parseCanonicalPart(part, min: 0, max: Int.max) else {
                throw CocoaError(.fileReadCorruptFile)
            }
            out[idx] = parsed
        }
        return out
    }

    private static func parseCanonicalPart(_ raw: Substring, min: Int, max: Int) -> Int? {
        guard !raw.isEmpty else { return nil }
        let bytes = raw.utf8
        if bytes.count > 1, bytes.first == UInt8(ascii: "0") {
            return nil
        }
        for byte in bytes where byte < UInt8(ascii: "0") || byte > UInt8(ascii: "9") {
            return nil
        }
        guard let value = Int(raw), value >= min, value <= max else {
            return nil
        }
        return value
    }
}
