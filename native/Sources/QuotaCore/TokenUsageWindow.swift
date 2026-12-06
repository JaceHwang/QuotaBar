import Foundation

public enum TokenUsageWindow {
    private struct Request: Encodable {
        let snapshot: TokenUsageSnapshot
        let allowance: AllowanceSnapshot
        let now: Date
        let tzOffsetSecs: Int32
    }

    public static func referenceDays(
        from snapshot: TokenUsageSnapshot,
        allowance: AllowanceSnapshot,
        now: Date,
        timeZone: TimeZone
    ) -> [TokenUsageDay] {
        (try? RustFFI.invoke(
            "decode.token_usage_reference_days",
            Request(
                snapshot: snapshot,
                allowance: allowance,
                now: now,
                tzOffsetSecs: timeZone.ffiOffsetSeconds(for: now)
            ),
            as: [TokenUsageDay].self
        )) ?? []
    }

    public static func currentCycle(
        from snapshot: TokenUsageSnapshot,
        allowance: AllowanceSnapshot,
        now: Date,
        timeZone: TimeZone
    ) -> TokenUsageCycle? {
        try? RustFFI.invokeNullable(
            "decode.token_usage_window",
            Request(
                snapshot: snapshot,
                allowance: allowance,
                now: now,
                tzOffsetSecs: timeZone.ffiOffsetSeconds(for: now)
            ),
            as: TokenUsageCycle.self
        )
    }
}
