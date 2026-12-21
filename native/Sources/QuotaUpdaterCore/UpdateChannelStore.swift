import Foundation

public final class UpdateChannelStore {
    private static let maxBytes: Int64 = 65_536

    private let url: URL
    public init(url: URL) { self.url = url }

    private var recoveryMarkerURL: URL {
        URL(fileURLWithPath: url.path + ".recovery-required")
    }

    private var backupURL: URL {
        URL(fileURLWithPath: url.path + ".backup")
    }

    public func load() -> Bool {
        let fm = FileManager.default
        if fm.fileExists(atPath: recoveryMarkerURL.path) {
            return false
        }
        guard let attrs = try? fm.attributesOfItem(atPath: url.path) else {
            return false
        }
        if let enabled = try? readStrict(attributes: attrs) {
            return enabled
        }
        if !fm.fileExists(atPath: backupURL.path) {
            quarantineCorruptFile()
        }
        return false
    }

    public func save(enabled: Bool) throws {
        let fm = FileManager.default
        if fm.fileExists(atPath: recoveryMarkerURL.path) {
            throw CocoaError(.fileWriteUnknown)
        }
        let parent = url.deletingLastPathComponent()
        if let parentAttrs = try? fm.attributesOfItem(atPath: parent.path),
           parentAttrs[.type] as? FileAttributeType != .typeDirectory {
            throw CocoaError(.fileWriteUnknown)
        }
        do {
            try fm.createDirectory(at: parent, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        } catch {
            throw CocoaError(.fileWriteUnknown)
        }
        if let attrs = try? fm.attributesOfItem(atPath: url.path) {
            if attrs[.type] as? FileAttributeType == .typeSymbolicLink {
                throw CocoaError(.fileWriteUnknown)
            }
            if (try? readStrict(attributes: attrs)) == nil {
                if fm.fileExists(atPath: backupURL.path) {
                    throw CocoaError(.fileWriteUnknown)
                }
                quarantineCorruptFile()
            }
        }
        let payload = Data("{\"schema\":1,\"betaEnabled\":\(enabled ? "true" : "false")}\n".utf8)
        do {
            try payload.write(to: url, options: .atomic)
            try? fm.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
        } catch {
            throw CocoaError(.fileWriteUnknown)
        }
    }

    private func readStrict(attributes: [FileAttributeKey: Any]) throws -> Bool {
        guard attributes[.type] as? FileAttributeType == .typeRegular else {
            throw CocoaError(.fileReadCorruptFile)
        }
        let size = (attributes[.size] as? NSNumber)?.int64Value ?? (Self.maxBytes + 1)
        guard size >= 0, size <= Self.maxBytes else {
            throw CocoaError(.fileReadCorruptFile)
        }
        let data = try Data(contentsOf: url)
        guard Self.hasExactlyTwoTopLevelObjectKeys(data),
              let object = try JSONSerialization.jsonObject(with: data) as? [String: Any],
              object.count == 2,
              let schemaObj = object["schema"] as? NSNumber,
              CFGetTypeID(schemaObj) != CFBooleanGetTypeID(),
              schemaObj.intValue == 1,
              schemaObj.doubleValue == 1.0,
              let betaObj = object["betaEnabled"] as? NSNumber,
              CFGetTypeID(betaObj) == CFBooleanGetTypeID() else {
            throw CocoaError(.fileReadCorruptFile)
        }
        return betaObj.boolValue
    }

    private static func hasExactlyTwoTopLevelObjectKeys(_ data: Data) -> Bool {
        var depth = 0
        var inString = false
        var escaped = false
        var colonCountAtRoot = 0
        for byte in data {
            if inString {
                if escaped {
                    escaped = false
                } else if byte == UInt8(ascii: "\\") {
                    escaped = true
                } else if byte == UInt8(ascii: "\"") {
                    inString = false
                }
                continue
            }
            switch byte {
            case UInt8(ascii: "\""):
                inString = true
            case UInt8(ascii: "{"), UInt8(ascii: "["):
                depth += 1
            case UInt8(ascii: "}"), UInt8(ascii: "]"):
                depth -= 1
            case UInt8(ascii: ":") where depth == 1:
                colonCountAtRoot += 1
            default:
                break
            }
        }
        return depth == 0 && !inString && colonCountAtRoot == 2
    }

    private func quarantineCorruptFile() {
        let fm = FileManager.default
        let quarantine = URL(fileURLWithPath: url.path + ".corrupt-\(UUID().uuidString)")
        try? fm.moveItem(at: url, to: quarantine)
    }
}
