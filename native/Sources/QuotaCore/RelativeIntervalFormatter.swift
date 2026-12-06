import Foundation

public struct RelativeIntervalFormatter: Sendable {
    private struct Request: Encodable {
        let date: Date
        let now: Date
        let language: String
    }

    public init() {}

    public func string(
        from now: Date,
        to target: Date,
        language: CodexDisplayLanguage
    ) -> String {
        (try? RustFFI.invoke(
            "format.relative_interval",
            Request(date: target, now: now, language: language.ffiWireValue),
            as: String.self
        )) ?? "<1m"
    }
}
