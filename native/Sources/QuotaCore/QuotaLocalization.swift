import Foundation

public struct QuotaLocalization: Sendable {
    private final class StaticLookupCache: @unchecked Sendable {
        static let shared = StaticLookupCache()
        private let lock = NSLock()
        private var entries: [String: [String: String]] = [:]

        func value(language: String, key: String, resolve: () -> String) -> String {
            lock.lock()
            if let cached = entries[language]?[key] {
                lock.unlock()
                return cached
            }
            lock.unlock()

            let resolved = resolve()
            lock.lock()
            var byKey = entries[language] ?? [:]
            byKey[key] = resolved
            entries[language] = byKey
            lock.unlock()
            return resolved
        }
    }

    private struct LookupRequest: Encodable {
        let language: String
        let key: String
        let minutes: Int64?
        let percent: Int32?
        let count: Int64?
        let index: Int?
        let hours: Int64?
        let tokens: Int64?
        let value: String?
        let date: Date?
        let tzOffsetSecs: Int32?
    }

    public let language: CodexDisplayLanguage

    public init(language: CodexDisplayLanguage) {
        self.language = language
    }

    private func lookupStatic(_ key: String) -> String {
        let lang = language.ffiWireValue
        return StaticLookupCache.shared.value(language: lang, key: key) {
            invokeLookup(key)
        }
    }

    private func invokeLookup(
        _ key: String,
        minutes: Int64? = nil,
        percent: Int32? = nil,
        count: Int64? = nil,
        index: Int? = nil,
        hours: Int64? = nil,
        tokens: Int64? = nil,
        value: String? = nil,
        date: Date? = nil,
        tzOffsetSecs: Int32? = nil
    ) -> String {
        (try? RustFFI.invoke(
            "localization.lookup",
            LookupRequest(
                language: language.ffiWireValue,
                key: key,
                minutes: minutes,
                percent: percent,
                count: count,
                index: index,
                hours: hours,
                tokens: tokens,
                value: value,
                date: date,
                tzOffsetSecs: tzOffsetSecs
            ),
            as: String.self
        )) ?? ""
    }

    private func lookup(
        _ key: String,
        minutes: Int64? = nil,
        percent: Int32? = nil,
        count: Int64? = nil,
        index: Int? = nil,
        hours: Int64? = nil,
        tokens: Int64? = nil,
        value: String? = nil,
        date: Date? = nil,
        tzOffsetSecs: Int32? = nil
    ) -> String {
        if minutes == nil && percent == nil && count == nil && index == nil
            && hours == nil && tokens == nil && value == nil && date == nil && tzOffsetSecs == nil {
            return lookupStatic(key)
        }
        return invokeLookup(
            key,
            minutes: minutes,
            percent: percent,
            count: count,
            index: index,
            hours: hours,
            tokens: tokens,
            value: value,
            date: date,
            tzOffsetSecs: tzOffsetSecs
        )
    }

    public var locale: Locale { Locale(identifier: lookup("localeIdentifier")) }
    public var title: String { lookup("title") }
    public var plan: String { lookup("plan") }
    public var quotaWindow: String { lookup("quotaWindow") }
    public var primaryQuotaWindow: String { lookup("primaryQuotaWindow") }
    public var secondaryQuotaWindow: String { lookup("secondaryQuotaWindow") }
    public var secondaryQuotaWindowValue: String { lookup("secondaryQuotaWindowValue") }
    public var secondaryNextReset: String { lookup("secondaryNextReset") }
    public var nextReset: String { lookup("nextReset") }
    public var primaryNextReset: String { lookup("primaryNextReset") }
    public var resizeHeight: String { lookup("resizeHeight") }
    public var settings: String { lookup("settings") }
    public var lockDetailWindow: String { lookup("lockDetailWindow") }
    public var unlockDetailWindow: String { lookup("unlockDetailWindow") }
    public var checkForUpdates: String { lookup("checkForUpdates") }
    public var reloadCompanion: String { lookup("reloadCompanion") }
    public var quitCompanion: String { lookup("quitCompanion") }
    public var bankAvailable: String { lookup("bankAvailable") }
    public func bankExpiryLabel(_ index: Int) -> String { lookup("bankExpiryLabel", index: index) }
    public var bankDetails: String { lookup("bankDetails") }
    var partialBankExpiryNote: String { lookup("partialBankExpiryNote") }
    public var updated: String { lookup("updated") }
    public var tokenUsageTitle: String { lookup("tokenUsageTitle") }
    public func remainingSummary(_ percent: Int) -> String { lookup("remainingSummary", percent: Int32(percent)) }
    public func tokenUsageTotal(_ tokens: String) -> String { lookup("tokenUsageTotal", value: tokens) }
    public var tokenUsageDelayNote: String { lookup("tokenUsageDelayNote") }
    public var tokenUsageUnavailable: String { lookup("tokenUsageUnavailable") }
    public func tokenUsageDayLabel(_ date: Date, timeZone: TimeZone) -> String {
        lookup("tokenUsageDayLabel", date: date, tzOffsetSecs: timeZone.ffiOffsetSeconds(for: date))
    }
    public func compactTokenCount(_ tokens: Int64) -> String { lookup("compactTokenCount", tokens: tokens) }
    public var tiboXTitle: String { lookup("tiboXTitle") }
    public var tiboXAccessibilityLabel: String { lookup("tiboXAccessibilityLabel") }
    public var noData: String { lookup("noData") }
    public var unlimited: String { lookup("unlimited") }
    public var available: String { lookup("available") }
    public var none: String { lookup("none") }
    public var noExpiry: String { lookup("noExpiry") }
    public var used: String { lookup("used") }
    public var expired: String { lookup("expired") }
    public var justNow: String { lookup("justNow") }
    public var detailDateFormat: String {
        language == .english ? "MMM d, HH:mm" : "M月d日 HH:mm"
    }
    public var resetTimestampDateFormat: String { "yyyy/MM/dd HH:mm" }
    public var fullIndicatorDateFormat: String {
        language == .english ? "MMM d, HH:mm" : "M月d日 HH:mm"
    }
    public var openingParenthesis: String { lookup("openingParenthesis") }
    public var closingParenthesis: String { lookup("closingParenthesis") }
    public var pastSuffix: String { lookup("pastSuffix") }
    public func bankCount(_ count: Int) -> String { lookup("bankCount", count: Int64(count)) }
    public func period(minutes: Int) -> String { lookup("period", minutes: Int64(minutes)) }
    public func freshness(minutes: Int) -> String { lookup("freshnessMinutes", minutes: Int64(minutes)) }
    public func freshness(hours: Int) -> String { lookup("freshnessHours", hours: Int64(hours)) }
}
