import Foundation

public enum TokenUsageDecoder {
    private struct Request: Encodable {
        let rawJson: String
        let receivedAt: Date
        let tzOffsetSecs: Int32
    }

    public static func decodeResponse(
        _ data: Data,
        receivedAt: Date = Date(),
        timeZone: TimeZone = .current
    ) throws -> TokenUsageSnapshot {
        guard let raw = String(data: data, encoding: .utf8) else {
            throw TokenUsageDecodingError.invalidJSON
        }
        do {
            return try RustFFI.invoke(
                "decode.token_usage",
                Request(rawJson: raw, receivedAt: receivedAt, tzOffsetSecs: timeZone.ffiOffsetSeconds(for: receivedAt)),
                as: TokenUsageSnapshot.self
            )
        } catch let err as RustFFIError {
            switch err.code {
            case "unsupported": throw TokenUsageDecodingError.unsupported
            case "unavailable": throw TokenUsageDecodingError.unavailable
            case "invalid_date": throw TokenUsageDecodingError.invalidDate
            case "invalid_tokens": throw TokenUsageDecodingError.invalidTokens
            case "invalid_number": throw TokenUsageDecodingError.invalidNumber
            default: throw TokenUsageDecodingError.invalidJSON
            }
        } catch {
            throw TokenUsageDecodingError.invalidJSON
        }
    }
}
