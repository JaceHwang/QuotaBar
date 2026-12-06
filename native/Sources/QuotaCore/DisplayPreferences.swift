import Foundation

public enum CodexDisplayLanguage: String, Equatable, Sendable {
    case simplifiedChinese
    case traditionalChinese
    case english
}

public enum CodexInterfaceTheme: String, Equatable, Sendable {
    case light, dark
}

public enum CodexLanguageResolver {
    private struct Request: Encodable { let locale: String }

    public static func map(_ localeIdentifier: String) -> CodexDisplayLanguage {
        guard let wire = try? RustFFI.invoke("language.resolve", Request(locale: localeIdentifier), as: String.self) else {
            return .english
        }
        return CodexDisplayLanguage(ffiWireValue: wire)
    }
}
