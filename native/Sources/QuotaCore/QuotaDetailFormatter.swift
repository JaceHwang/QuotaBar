import Foundation

public enum QuotaDetailRowValueStyle: String, Equatable, Sendable, Codable {
    case standard
    case resetCountdown
}

public struct QuotaDetailRow: Equatable, Sendable, Codable {
    public let label: String
    public let value: String
    public let valueStyle: QuotaDetailRowValueStyle
    public let accentRemainingPercent: Int?

    public init(
        label: String,
        value: String,
        valueStyle: QuotaDetailRowValueStyle = .standard,
        accentRemainingPercent: Int? = nil
    ) {
        self.label = label
        self.value = value
        self.valueStyle = valueStyle
        self.accentRemainingPercent = accentRemainingPercent
    }
}

public struct QuotaInformationEntry: Equatable, Sendable {
    public let title: String
    public let accessibilityLabel: String
    public let destination: URL

    public init(
        title: String,
        accessibilityLabel: String,
        destination: URL
    ) {
        self.title = title
        self.accessibilityLabel = accessibilityLabel
        self.destination = destination
    }
}

public struct QuotaTokenUsageDay: Equatable, Sendable, Codable {
    public let label: String
    public let tokens: Int64
    public let isCurrentDay: Bool

    public init(label: String, tokens: Int64, isCurrentDay: Bool) {
        self.label = label
        self.tokens = tokens
        self.isCurrentDay = isCurrentDay
    }
}

public struct QuotaTokenUsagePresentation: Equatable, Sendable, Codable {
    public let title: String
    public let totalLabel: String
    public let totalTokens: Int64
    public let days: [QuotaTokenUsageDay]
    public let delayNote: String
    public let availability: TokenUsageAvailability

    public init(
        title: String,
        totalLabel: String,
        totalTokens: Int64,
        days: [QuotaTokenUsageDay],
        delayNote: String,
        availability: TokenUsageAvailability
    ) {
        self.title = title
        self.totalLabel = totalLabel
        self.totalTokens = totalTokens
        self.days = days
        self.delayNote = delayNote
        self.availability = availability
    }
}

public struct QuotaWindowPresentation: Equatable, Sendable, Codable {
    public let label: String
    public let remainingPercent: Int

    public init(label: String, remainingPercent: Int) {
        self.label = label
        self.remainingPercent = remainingPercent
    }
}

public struct QuotaDetailContent: Equatable, Sendable {
    public let title: String
    public let remainingPercent: Int
    public let remainingSummary: String?
    public let footerName: String?
    public let footerAvatarURL: URL?
    public let resizeHint: String
    public let informationEntry: QuotaInformationEntry
    public let tokenUsage: QuotaTokenUsagePresentation?
    public let quotaWindows: [QuotaWindowPresentation]
    public let rows: [QuotaDetailRow]
    public let windowResetRows: [QuotaDetailRow]
    public let bankRows: [QuotaDetailRow]
    public let creditsSummary: String?

    public init(
        title: String,
        remainingPercent: Int,
        remainingSummary: String? = nil,
        footerName: String? = nil,
        footerAvatarURL: URL? = nil,
        resizeHint: String = "Adjust height",
        informationEntry: QuotaInformationEntry,
        tokenUsage: QuotaTokenUsagePresentation? = nil,
        quotaWindows: [QuotaWindowPresentation] = [],
        rows: [QuotaDetailRow],
        windowResetRows: [QuotaDetailRow] = [],
        bankRows: [QuotaDetailRow] = [],
        creditsSummary: String? = nil
    ) {
        self.title = title
        self.remainingPercent = remainingPercent
        self.remainingSummary = remainingSummary
        self.footerName = footerName
        self.footerAvatarURL = footerAvatarURL
        self.resizeHint = resizeHint
        self.informationEntry = informationEntry
        self.tokenUsage = tokenUsage
        self.quotaWindows = quotaWindows
        self.rows = rows
        self.windowResetRows = windowResetRows
        self.bankRows = bankRows
        self.creditsSummary = creditsSummary
    }
}

public struct QuotaDetailFormatter: Sendable {
    private struct Request: Encodable {
        let snapshot: AllowanceSnapshot
        let tokenUsage: TokenUsageSnapshot?
        let footerName: String?
        let footerAvatarUrl: String?
        let now: Date
        let language: String
        let tzOffsetSecs: Int32
    }

    private struct InformationDTO: Decodable {
        let title: String
        let accessibilityLabel: String
        let destination: String
    }

    private struct ContentDTO: Decodable {
        let title: String
        let remainingPercent: Int
        let remainingSummary: String?
        let footerName: String?
        let footerAvatarUrl: String?
        let resizeHint: String
        let informationEntry: InformationDTO
        let tokenUsage: QuotaTokenUsagePresentation?
        let quotaWindows: [QuotaWindowPresentation]
        let rows: [QuotaDetailRow]
        let windowResetRows: [QuotaDetailRow]
        let bankRows: [QuotaDetailRow]
        let creditsSummary: String?
    }

    public init() {}

    public func content(
        snapshot: AllowanceSnapshot,
        tokenUsage: TokenUsageSnapshot? = nil,
        footerName: String? = nil,
        footerAvatarURL: URL? = nil,
        now: Date,
        language: CodexDisplayLanguage,
        timeZone: TimeZone
    ) -> QuotaDetailContent {
        let dto = try? RustFFI.invoke(
            "format.detail_content",
            Request(
                snapshot: snapshot,
                tokenUsage: tokenUsage,
                footerName: footerName,
                footerAvatarUrl: footerAvatarURL?.absoluteString,
                now: now,
                language: language.ffiWireValue,
                tzOffsetSecs: timeZone.ffiOffsetSeconds(for: now)
            ),
            as: ContentDTO.self
        )
        guard let dto else {
            return QuotaDetailContent(
                title: QuotaLocalization(language: language).title,
                remainingPercent: snapshot.remainingPercent,
                informationEntry: QuotaInformationEntry(
                    title: "",
                    accessibilityLabel: "",
                    destination: ProductLinks.tiboProfileURL
                ),
                rows: []
            )
        }
        return QuotaDetailContent(
            title: dto.title,
            remainingPercent: dto.remainingPercent,
            remainingSummary: dto.remainingSummary,
            footerName: dto.footerName,
            footerAvatarURL: dto.footerAvatarUrl.flatMap(URL.init(string:)),
            resizeHint: dto.resizeHint,
            informationEntry: QuotaInformationEntry(
                title: dto.informationEntry.title,
                accessibilityLabel: dto.informationEntry.accessibilityLabel,
                destination: URL(string: dto.informationEntry.destination) ?? ProductLinks.tiboProfileURL
            ),
            tokenUsage: dto.tokenUsage,
            quotaWindows: dto.quotaWindows,
            rows: dto.rows,
            windowResetRows: dto.windowResetRows,
            bankRows: dto.bankRows,
            creditsSummary: dto.creditsSummary
        )
    }
}
