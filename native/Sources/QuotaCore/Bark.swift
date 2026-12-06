import Foundation

public struct BarkPreferences: Codable, Equatable, Sendable {
    public var schema = 1
    public var enabled: Bool
    public var configurationGeneration: String
    public init(enabled: Bool = false, configurationGeneration: String = UUID().uuidString) {
        self.enabled = enabled
        self.configurationGeneration = configurationGeneration
    }
    public func validated() -> Self {
        schema == 1 && !configurationGeneration.isEmpty ? self : Self()
    }
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        if c.contains(.schema), (try? c.decode(Int.self, forKey: .schema)) != 1 {
            self = Self()
            return
        }
        schema = (try? c.decode(Int.self, forKey: .schema)) ?? 1
        enabled = (try? c.decode(Bool.self, forKey: .enabled)) ?? false
        configurationGeneration = (try? c.decode(String.self, forKey: .configurationGeneration)) ?? UUID().uuidString
        self = validated()
    }
}

public struct BarkEventIdentity: Codable, Hashable, Sendable {
    public let id: String
    public let generation: String
    public init(id: String, generation: String = "initial") {
        self.id = id
        self.generation = generation
    }
}

public enum BarkPayload {
    public enum Failure: Error { case invalidKey, payloadTooLarge }

    private struct ValidateRequest: Encodable { let key: String }
    private struct EncodeRequest: Encodable {
        let deviceKey: String
        let title: String
        let body: String
    }

    public static func isValidDeviceKey(_ key: String) -> Bool {
        (try? RustFFI.invoke("policy.bark_validate_key", ValidateRequest(key: key), as: Bool.self)) ?? false
    }

    public static func encode(deviceKey: String, title: String, body: String) throws -> Data {
        guard isValidDeviceKey(deviceKey) else { throw Failure.invalidKey }
        do {
            let encoded = try RustFFI.invoke(
                "policy.bark_encode",
                EncodeRequest(deviceKey: deviceKey, title: title, body: body),
                as: String.self
            )
            return Data(encoded.utf8)
        } catch let err as RustFFIError {
            if err.message.lowercased().contains("key") {
                throw Failure.invalidKey
            }
            throw Failure.payloadTooLarge
        } catch {
            throw Failure.payloadTooLarge
        }
    }
}

public enum BarkResponse: String, Sendable, Codable, Equatable {
    case accepted, rejected, unknown

    private struct ClassifyRequest: Encodable {
        let statusCode: UInt16
        let body: String
    }

    public static func classify(statusCode: Int, body: Data) -> Self {
        guard (0...Int(UInt16.max)).contains(statusCode) else { return .rejected }
        guard body.count <= 65536 else { return .unknown }
        guard let bodyStr = String(data: body, encoding: .utf8) else { return .unknown }
        return (try? RustFFI.invoke(
            "policy.bark_classify",
            ClassifyRequest(statusCode: UInt16(statusCode), body: bodyStr),
            as: BarkResponse.self
        )) ?? .unknown
    }
}
