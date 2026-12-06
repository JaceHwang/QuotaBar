import Foundation

public struct AccountIdentity: Equatable, Sendable {
    public let displayName: String?
    public let email: String?
    public let avatarURL: URL?

    public init(
        displayName: String? = nil,
        email: String? = nil,
        avatarURL: URL? = nil
    ) {
        self.displayName = displayName
        self.email = email
        self.avatarURL = avatarURL
    }

    public var preferredName: String? {
        let candidates = [displayName, email]
        return candidates
            .compactMap { $0?.trimmingCharacters(in: .whitespacesAndNewlines) }
            .first { !$0.isEmpty }
    }
}

public enum AccountIdentityDecodingError: Error, Equatable, Sendable {
    case invalidJSON
    case missingAccount
}

public enum AccountIdentityDecoder {
    private struct Request: Encodable { let rawJson: String }
    struct WireIdentity: Decodable {
        let displayName: String?
        let email: String?
        let avatarUrl: String?

        var swiftValue: AccountIdentity {
            AccountIdentity(
                displayName: displayName,
                email: email,
                avatarURL: avatarUrl.flatMap(URL.init(string:))
            )
        }
    }

    public static func decodeResponse(_ data: Data) throws -> AccountIdentity {
        guard let raw = String(data: data, encoding: .utf8) else {
            throw AccountIdentityDecodingError.invalidJSON
        }
        do {
            let wire = try RustFFI.invoke("decode.account_identity", Request(rawJson: raw), as: WireIdentity.self)
            return wire.swiftValue
        } catch let err as RustFFIError {
            if err.code == "missing_account" {
                throw AccountIdentityDecodingError.missingAccount
            }
            throw AccountIdentityDecodingError.invalidJSON
        } catch {
            throw AccountIdentityDecodingError.invalidJSON
        }
    }
}
