import Foundation

public struct QuotaResetCountdownFormatter: Sendable {
    private struct Request: Encodable {
        let target: Date
        let now: Date
        let language: String
    }

    public init() {}

    public func string(
        from now: Date,
        to reset: Date,
        language: CodexDisplayLanguage
    ) -> String {
        (try? RustFFI.invoke(
            "format.reset_countdown",
            Request(target: reset, now: now, language: language.ffiWireValue),
            as: String.self
        )) ?? "<1m"
    }
}
