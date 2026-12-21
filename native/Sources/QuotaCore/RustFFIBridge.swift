import CQuotaBarFFI
import Foundation

public struct RustFFIError: Error, Equatable, Sendable {
    public let code: String
    public let message: String

    public init(code: String, message: String) {
        self.code = code
        self.message = message
    }
}

public enum RustFFI {
    public static var abiVersion: UInt32 {
        quotabar_ffi_abi_version()
    }

    static func makeEncoder() -> JSONEncoder {
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .custom { date, enc in
            var container = enc.singleValueContainer()
            try container.encode(formatRFC3339(date))
        }
        return encoder
    }

    static func makeDecoder() -> JSONDecoder {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .custom { dec in
            let container = try dec.singleValueContainer()
            if let text = try? container.decode(String.self) {
                if let parsed = parseRFC3339(text) {
                    return parsed
                }
                throw DecodingError.dataCorruptedError(
                    in: container,
                    debugDescription: "Invalid RFC3339 date: \(text)"
                )
            }
            if let number = try? container.decode(Double.self) {
                return Date(timeIntervalSinceReferenceDate: number)
            }
            throw DecodingError.dataCorruptedError(
                in: container,
                debugDescription: "Expected RFC3339 string or numeric timestamp"
            )
        }
        return decoder
    }

    private final class RFC3339DateCodec: @unchecked Sendable {
        static let shared = RFC3339DateCodec()

        private let lock = NSLock()
        private let fractional: ISO8601DateFormatter
        private let whole: ISO8601DateFormatter

        private init() {
            let utc = TimeZone(secondsFromGMT: 0)
            let fractional = ISO8601DateFormatter()
            fractional.timeZone = utc
            fractional.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
            self.fractional = fractional

            let whole = ISO8601DateFormatter()
            whole.timeZone = utc
            whole.formatOptions = [.withInternetDateTime]
            self.whole = whole
        }

        func format(_ date: Date) -> String {
            lock.lock()
            defer { lock.unlock() }
            return fractional.string(from: date)
        }

        func parse(_ value: String) -> Date? {
            lock.lock()
            defer { lock.unlock() }
            if let date = fractional.date(from: value) {
                return date
            }
            return whole.date(from: value)
        }
    }

    static func formatRFC3339(_ date: Date) -> String {
        RFC3339DateCodec.shared.format(date)
    }

    static func parseRFC3339(_ value: String) -> Date? {
        RFC3339DateCodec.shared.parse(value)
    }

    static func takeJSONString(_ ptr: UnsafeMutablePointer<CChar>?) throws -> Data {
        guard let ptr else {
            throw RustFFIError(code: "null_response", message: "Rust FFI returned NULL")
        }
        defer { quotabar_ffi_string_free(ptr) }
        return Data(String(cString: ptr).utf8)
    }

    private struct FFIEnvelope<T: Decodable>: Decodable {
        let ok: T?
        let error: FFIErrorBody?
    }

    private struct FFIErrorBody: Decodable {
        let code: String
        let message: String
    }

    private struct FFIEmpty: Encodable {}

    static func decodeEnvelope<Res: Decodable>(_ data: Data, as _: Res.Type = Res.self) throws -> Res {
        let envelope = try makeDecoder().decode(FFIEnvelope<Res>.self, from: data)
        if let err = envelope.error {
            throw RustFFIError(code: err.code, message: err.message)
        }
        guard let ok = envelope.ok else {
            throw RustFFIError(code: "malformed_envelope", message: "Missing ok/error field")
        }
        return ok
    }

    static func decodeNullableEnvelope<Res: Decodable>(_ data: Data, as _: Res.Type = Res.self) throws -> Res? {
        let envelope = try makeDecoder().decode(FFIEnvelope<Res>.self, from: data)
        if let err = envelope.error {
            throw RustFFIError(code: err.code, message: err.message)
        }
        return envelope.ok
    }

    static func invoke<Req: Encodable, Res: Decodable>(
        _ op: String,
        _ req: Req,
        as _: Res.Type = Res.self
    ) throws -> Res {
        let reqData = try makeEncoder().encode(req)
        let reqString = String(decoding: reqData, as: UTF8.self)
        let raw = try op.withCString { cOp in
            try reqString.withCString { cReq in
                try takeJSONString(quotabar_ffi_invoke(cOp, cReq))
            }
        }
        return try decodeEnvelope(raw, as: Res.self)
    }

    static func invokeNullable<Req: Encodable, Res: Decodable>(
        _ op: String,
        _ req: Req,
        as _: Res.Type = Res.self
    ) throws -> Res? {
        let reqData = try makeEncoder().encode(req)
        let reqString = String(decoding: reqData, as: UTF8.self)
        let raw = try op.withCString { cOp in
            try reqString.withCString { cReq in
                try takeJSONString(quotabar_ffi_invoke(cOp, cReq))
            }
        }
        return try decodeNullableEnvelope(raw, as: Res.self)
    }

    static func invokeNoArgs<Res: Decodable>(_ op: String, as _: Res.Type = Res.self) throws -> Res {
        try invoke(op, FFIEmpty(), as: Res.self)
    }
}

struct FFIRect: Codable, Equatable, Sendable {
    let x: Double
    let y: Double
    let width: Double
    let height: Double

    init(_ rect: CGRect) {
        self.x = Double(rect.origin.x)
        self.y = Double(rect.origin.y)
        self.width = Double(rect.size.width)
        self.height = Double(rect.size.height)
    }

    var cgRect: CGRect {
        CGRect(x: x, y: y, width: width, height: height)
    }
}

struct FFISize: Codable, Equatable, Sendable {
    let width: Double
    let height: Double

    init(_ size: CGSize) {
        self.width = Double(size.width)
        self.height = Double(size.height)
    }

    var cgSize: CGSize {
        CGSize(width: width, height: height)
    }
}

extension CodexDisplayLanguage {
    var ffiWireValue: String {
        switch self {
        case .simplifiedChinese: return "zh-CN"
        case .traditionalChinese: return "zh-TW"
        case .english: return "en"
        }
    }

    init(ffiWireValue: String) {
        switch ffiWireValue {
        case "zh-CN", "simplifiedChinese": self = .simplifiedChinese
        case "zh-TW", "traditionalChinese": self = .traditionalChinese
        default: self = .english
        }
    }
}

extension TimeZone {
    func ffiOffsetSeconds(for date: Date = Date()) -> Int32 {
        Int32(secondsFromGMT(for: date))
    }
}

public struct RustUpdateFeedFetchResult: Sendable, Equatable {
    public let status: Int
    public let etag: String?
    public let rawBody: Data
    public let selection: UpdateFeed.Selection
}

public enum RustRestrictedHTTP {
    private struct BarkPushRequest: Encodable {
        let endpoint: String
        let payloadJson: String
        let allowInsecureLoopback: Bool
    }

    private struct UpdateFeedRequest: Encodable {
        let endpoint: String
        let etag: String?
        let cachedBody: String?
        let platform: String
        let currentVersion: String
        let osVersion: String
        let allowBeta: Bool
        let allowInsecureLoopback: Bool
    }

    private struct UpdateFeedResponseDTO: Decodable {
        let status: Int
        let etag: String?
        let rawBody: String
        let selection: UpdateFeed.Selection
    }

    public static func sendBarkPush(
        endpoint: String = "https://api.day.app/push",
        payload: Data,
        allowInsecureLoopback: Bool = false
    ) -> BarkResponse {
        guard payload.count <= 3000, let text = String(data: payload, encoding: .utf8) else {
            return .rejected
        }
        return (try? RustFFI.invoke(
            "http.bark_push",
            BarkPushRequest(
                endpoint: endpoint,
                payloadJson: text,
                allowInsecureLoopback: allowInsecureLoopback
            ),
            as: BarkResponse.self
        )) ?? .unknown
    }

    public static func fetchUpdateFeed(
        endpoint: String = UpdateFeed.endpoint.absoluteString,
        etag: String?,
        cachedBody: Data?,
        platform: String,
        currentVersion: String,
        osVersion: String,
        allowBeta: Bool,
        allowInsecureLoopback: Bool = false
    ) throws -> RustUpdateFeedFetchResult {
        let dto = try RustFFI.invoke(
            "http.fetch_update_feed",
            UpdateFeedRequest(
                endpoint: endpoint,
                etag: etag,
                cachedBody: cachedBody.flatMap { String(data: $0, encoding: .utf8) },
                platform: platform,
                currentVersion: currentVersion,
                osVersion: osVersion,
                allowBeta: allowBeta,
                allowInsecureLoopback: allowInsecureLoopback
            ),
            as: UpdateFeedResponseDTO.self
        )
        return RustUpdateFeedFetchResult(
            status: dto.status,
            etag: dto.etag,
            rawBody: Data(dto.rawBody.utf8),
            selection: dto.selection
        )
    }
}
