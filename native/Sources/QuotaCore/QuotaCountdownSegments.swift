import Foundation

public enum QuotaCountdownSegmentRole: String, Equatable, Sendable, Codable {
    case plain
    case punctuation
    case digits
    case unit
    case suffix
}

public struct QuotaCountdownSegment: Equatable, Sendable, Codable {
    public let text: String
    public let role: QuotaCountdownSegmentRole

    public init(text: String, role: QuotaCountdownSegmentRole) {
        self.text = text
        self.role = role
    }
}

public enum QuotaCountdownSegmenter {
    private struct Request: Encodable { let value: String }

    public static func segments(in value: String) -> [QuotaCountdownSegment] {
        (try? RustFFI.invoke("format.countdown_segments", Request(value: value), as: [QuotaCountdownSegment].self))
            ?? [QuotaCountdownSegment(text: value, role: .plain)]
    }
}
