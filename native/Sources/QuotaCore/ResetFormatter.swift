import Foundation

public struct ResetIndicatorSummary: Equatable, Sendable, Codable {
    public let primary: String
    public let secondary: String?
    public let primaryRemainingPercent: Int
    public let secondaryRemainingPercent: Int?

    public init(
        primary: String,
        secondary: String?,
        primaryRemainingPercent: Int,
        secondaryRemainingPercent: Int?
    ) {
        self.primary = primary
        self.secondary = secondary
        self.primaryRemainingPercent = primaryRemainingPercent
        self.secondaryRemainingPercent = secondaryRemainingPercent
    }
}

public struct ResetFormatter: Sendable {
    private struct Request: Encodable {
        let snapshot: AllowanceSnapshot
        let language: String
        let tzOffsetSecs: Int32
        let maxWidth: Double
    }

    public init() {}

    public func indicatorSummary(
        snapshot: AllowanceSnapshot,
        language: CodexDisplayLanguage,
        timeZone: TimeZone,
        maxWidth: Double
    ) -> ResetIndicatorSummary {
        (try? RustFFI.invoke(
            "format.reset_summary",
            Request(
                snapshot: snapshot,
                language: language.ffiWireValue,
                tzOffsetSecs: timeZone.ffiOffsetSeconds(for: snapshot.resetsAt),
                maxWidth: maxWidth
            ),
            as: ResetIndicatorSummary.self
        )) ?? ResetIndicatorSummary(
            primary: "",
            secondary: nil,
            primaryRemainingPercent: snapshot.remainingPercent,
            secondaryRemainingPercent: snapshot.secondary?.remainingPercent
        )
    }

    public func label(
        snapshot: AllowanceSnapshot,
        now _: Date,
        language: CodexDisplayLanguage,
        timeZone: TimeZone,
        maxWidth: Double
    ) -> String {
        (try? RustFFI.invoke(
            "format.reset_label",
            Request(
                snapshot: snapshot,
                language: language.ffiWireValue,
                tzOffsetSecs: timeZone.ffiOffsetSeconds(for: snapshot.resetsAt),
                maxWidth: maxWidth
            ),
            as: String.self
        )) ?? ""
    }
}
