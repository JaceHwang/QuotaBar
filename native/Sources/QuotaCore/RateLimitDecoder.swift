import Foundation

public enum RateLimitDecoder {
    private struct Request: Encodable {
        let rawJson: String
        let receivedAt: Date
    }

    public static func decodeResponse(
        _ data: Data,
        receivedAt: Date = Date()
    ) throws -> AllowanceSnapshot {
        try decode(data, receivedAt: receivedAt, op: "decode.rate_limit_response")
    }

    public static func decodeNotification(
        _ data: Data,
        receivedAt: Date = Date()
    ) throws -> AllowanceSnapshot {
        try decode(data, receivedAt: receivedAt, op: "decode.rate_limit_notification")
    }

    private static func decode(
        _ data: Data,
        receivedAt: Date,
        op: String
    ) throws -> AllowanceSnapshot {
        guard let raw = String(data: data, encoding: .utf8) else {
            throw RateLimitDecodingError.invalidJSON
        }
        do {
            return try RustFFI.invoke(op, Request(rawJson: raw, receivedAt: receivedAt), as: AllowanceSnapshot.self)
        } catch let err as RustFFIError {
            switch err.code {
            case "missing_codex_bucket": throw RateLimitDecodingError.missingCodexBucket
            case "missing_used_percent": throw RateLimitDecodingError.missingUsedPercent
            case "missing_reset_time": throw RateLimitDecodingError.missingResetTime
            case "invalid_number": throw RateLimitDecodingError.invalidNumber
            default: throw RateLimitDecodingError.invalidJSON
            }
        } catch {
            throw RateLimitDecodingError.invalidJSON
        }
    }
}
