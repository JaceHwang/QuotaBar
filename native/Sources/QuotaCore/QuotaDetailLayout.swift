import CoreGraphics
import Foundation

public struct QuotaDetailHeaderFrames: Equatable, Sendable {
    public let title: CGRect
    public let lockButton: CGRect
    public let versionBadge: CGRect
    public let primaryLabel: CGRect
    public let remaining: CGRect
    public let progress: CGRect
    public let secondaryLabel: CGRect
    public let secondaryRemaining: CGRect
    public let secondaryProgress: CGRect

    public init(
        title: CGRect,
        lockButton: CGRect = .zero,
        versionBadge: CGRect,
        primaryLabel: CGRect = .zero,
        remaining: CGRect,
        progress: CGRect,
        secondaryLabel: CGRect = .zero,
        secondaryRemaining: CGRect = .zero,
        secondaryProgress: CGRect = .zero
    ) {
        self.title = title
        self.lockButton = lockButton
        self.versionBadge = versionBadge
        self.primaryLabel = primaryLabel
        self.remaining = remaining
        self.progress = progress
        self.secondaryLabel = secondaryLabel
        self.secondaryRemaining = secondaryRemaining
        self.secondaryProgress = secondaryProgress
    }
}

public struct QuotaDetailInformationFrames: Equatable, Sendable {
    public let topDivider: CGRect
    public let tokenBand: CGRect
    public let tokenDivider: CGRect
    public let rowArea: CGRect
    public let footerDivider: CGRect
    public let footer: CGRect

    public init(
        topDivider: CGRect,
        tokenBand: CGRect,
        tokenDivider: CGRect,
        rowArea: CGRect,
        footerDivider: CGRect,
        footer: CGRect
    ) {
        self.topDivider = topDivider
        self.tokenBand = tokenBand
        self.tokenDivider = tokenDivider
        self.rowArea = rowArea
        self.footerDivider = footerDivider
        self.footer = footer
    }
}

public enum QuotaDetailLayout {
    public static let width: CGFloat = 360
    public static let headerHeight: CGFloat = 120
    public static let dualQuotaHeaderHeight: CGFloat = 171
    public static let rowHeight: CGFloat = 32
    public static let verticalPadding: CGFloat = 16
    public static let screenMargin: CGFloat = 8
    public static let controlGap: CGFloat = 8
    public static let tokenBandHeight: CGFloat = 150
    public static let tokenBandGap: CGFloat = 6
    public static let tokenBandReservedHeight: CGFloat = tokenBandHeight + tokenBandGap * 2
    public static let contentHorizontalInset: CGFloat = 18
    public static let rowTopGap: CGFloat = 10
    public static let footerHeight: CGFloat = 44
    public static let minimumRowViewportHeight: CGFloat = rowHeight * 2
    public static let defaultRowViewportHeight: CGFloat = rowHeight * 8

    private struct HeaderFramesDTO: Decodable {
        let title: FFIRect
        let lockButton: FFIRect
        let versionBadge: FFIRect
        let primaryLabel: FFIRect
        let remaining: FFIRect
        let progress: FFIRect
        let secondaryLabel: FFIRect
        let secondaryRemaining: FFIRect
        let secondaryProgress: FFIRect
    }

    private struct InfoFramesDTO: Decodable {
        let topDivider: FFIRect
        let tokenBand: FFIRect
        let tokenDivider: FFIRect
        let rowArea: FFIRect
        let footerDivider: FFIRect
        let footer: FFIRect
    }

    public static func headerHeight(secondaryQuotaVisible: Bool) -> CGFloat {
        secondaryQuotaVisible ? dualQuotaHeaderHeight : headerHeight
    }

    public static func titleWidth(intrinsicWidth: CGFloat, fittingWidth: CGFloat) -> CGFloat {
        struct Req: Encodable { let op = "titleWidth"; let intrinsicWidth: Double; let fittingWidth: Double }
        let value = (try? RustFFI.invoke("layout.detail", Req(intrinsicWidth: Double(intrinsicWidth), fittingWidth: Double(fittingWidth)), as: Double.self)) ?? 0
        return CGFloat(value)
    }

    public static func headerFrames(
        in bounds: CGRect,
        titleWidth: CGFloat,
        versionBadgeWidth: CGFloat,
        lockButtonWidth: CGFloat = 0,
        secondaryQuotaVisible: Bool = false
    ) -> QuotaDetailHeaderFrames {
        struct Req: Encodable {
            let op = "headerFrames"
            let bounds: FFIRect
            let titleWidth: Double
            let versionBadgeWidth: Double
            let lockButtonWidth: Double
            let secondaryQuotaVisible: Bool
        }
        guard let dto = try? RustFFI.invoke(
            "layout.detail",
            Req(
                bounds: FFIRect(bounds),
                titleWidth: Double(titleWidth),
                versionBadgeWidth: Double(versionBadgeWidth),
                lockButtonWidth: Double(lockButtonWidth),
                secondaryQuotaVisible: secondaryQuotaVisible
            ),
            as: HeaderFramesDTO.self
        ) else {
            return QuotaDetailHeaderFrames(title: .zero, versionBadge: .zero, remaining: .zero, progress: .zero)
        }
        return QuotaDetailHeaderFrames(
            title: dto.title.cgRect,
            lockButton: dto.lockButton.cgRect,
            versionBadge: dto.versionBadge.cgRect,
            primaryLabel: dto.primaryLabel.cgRect,
            remaining: dto.remaining.cgRect,
            progress: dto.progress.cgRect,
            secondaryLabel: dto.secondaryLabel.cgRect,
            secondaryRemaining: dto.secondaryRemaining.cgRect,
            secondaryProgress: dto.secondaryProgress.cgRect
        )
    }

    public static func informationFrames(
        in bounds: CGRect,
        tokenUsageVisible: Bool,
        secondaryQuotaVisible: Bool = false
    ) -> QuotaDetailInformationFrames {
        struct Req: Encodable {
            let op = "informationFrames"
            let bounds: FFIRect
            let tokenUsageVisible: Bool
            let secondaryQuotaVisible: Bool
        }
        guard let dto = try? RustFFI.invoke(
            "layout.detail",
            Req(bounds: FFIRect(bounds), tokenUsageVisible: tokenUsageVisible, secondaryQuotaVisible: secondaryQuotaVisible),
            as: InfoFramesDTO.self
        ) else {
            return QuotaDetailInformationFrames(topDivider: .zero, tokenBand: .zero, tokenDivider: .zero, rowArea: .zero, footerDivider: .zero, footer: .zero)
        }
        return QuotaDetailInformationFrames(
            topDivider: dto.topDivider.cgRect,
            tokenBand: dto.tokenBand.cgRect,
            tokenDivider: dto.tokenDivider.cgRect,
            rowArea: dto.rowArea.cgRect,
            footerDivider: dto.footerDivider.cgRect,
            footer: dto.footer.cgRect
        )
    }

    public static func rowAreaFrame(
        in bounds: CGRect,
        tokenUsageVisible: Bool,
        secondaryQuotaVisible: Bool = false
    ) -> CGRect {
        struct Req: Encodable {
            let op = "rowAreaFrame"
            let bounds: FFIRect
            let tokenUsageVisible: Bool
            let secondaryQuotaVisible: Bool
        }
        return (try? RustFFI.invoke(
            "layout.detail",
            Req(bounds: FFIRect(bounds), tokenUsageVisible: tokenUsageVisible, secondaryQuotaVisible: secondaryQuotaVisible),
            as: FFIRect.self
        ))?.cgRect ?? .zero
    }

    public static func footerFrame(in bounds: CGRect) -> CGRect {
        struct Req: Encodable { let op = "footerFrame"; let bounds: FFIRect }
        return (try? RustFFI.invoke("layout.detail", Req(bounds: FFIRect(bounds)), as: FFIRect.self))?.cgRect ?? .zero
    }

    public static func contentHeight(
        rowCount: Int,
        tokenUsageVisible: Bool = false,
        secondaryQuotaVisible: Bool = false
    ) -> CGFloat {
        struct Req: Encodable {
            let op = "contentHeightForRows"
            let rowCount: Int
            let tokenUsageVisible: Bool
            let secondaryQuotaVisible: Bool
        }
        let val = (try? RustFFI.invoke(
            "layout.detail",
            Req(rowCount: max(0, rowCount), tokenUsageVisible: tokenUsageVisible, secondaryQuotaVisible: secondaryQuotaVisible),
            as: Double.self
        )) ?? 0
        return CGFloat(val)
    }

    public static func minimumResizableHeight(
        tokenUsageVisible: Bool = false,
        secondaryQuotaVisible: Bool = false
    ) -> CGFloat {
        struct Req: Encodable {
            let op = "minimumResizableHeight"
            let tokenUsageVisible: Bool
            let secondaryQuotaVisible: Bool
        }
        let val = (try? RustFFI.invoke(
            "layout.detail",
            Req(tokenUsageVisible: tokenUsageVisible, secondaryQuotaVisible: secondaryQuotaVisible),
            as: Double.self
        )) ?? 0
        return CGFloat(val)
    }

    public static func contentHeight(
        rowContentHeight: CGFloat,
        tokenUsageVisible: Bool = false,
        secondaryQuotaVisible: Bool = false
    ) -> CGFloat {
        struct Req: Encodable {
            let op = "contentHeight"
            let rowContentHeight: Double
            let tokenUsageVisible: Bool
            let secondaryQuotaVisible: Bool
        }
        let val = (try? RustFFI.invoke(
            "layout.detail",
            Req(rowContentHeight: Double(rowContentHeight), tokenUsageVisible: tokenUsageVisible, secondaryQuotaVisible: secondaryQuotaVisible),
            as: Double.self
        )) ?? 0
        return CGFloat(val)
    }

    public static func frame(
        indicatorFrame: CGRect,
        rowCount: Int,
        visibleFrame: CGRect,
        tokenUsageVisible: Bool = false,
        secondaryQuotaVisible: Bool = false
    ) -> CGRect {
        frame(
            indicatorFrame: indicatorFrame,
            rowContentHeight: CGFloat(max(0, rowCount)) * rowHeight,
            visibleFrame: visibleFrame,
            tokenUsageVisible: tokenUsageVisible,
            secondaryQuotaVisible: secondaryQuotaVisible
        )
    }

    public static func frame(
        indicatorFrame: CGRect,
        rowContentHeight: CGFloat,
        visibleFrame: CGRect,
        tokenUsageVisible: Bool = false,
        secondaryQuotaVisible: Bool = false,
        requestedHeight: CGFloat? = nil
    ) -> CGRect {
        struct Req: Encodable {
            let op = "frame"
            let indicatorFrame: FFIRect
            let rowContentHeight: Double
            let visibleFrame: FFIRect
            let tokenUsageVisible: Bool
            let secondaryQuotaVisible: Bool
            let requestedHeight: Double?
        }
        return (try? RustFFI.invoke(
            "layout.detail",
            Req(
                indicatorFrame: FFIRect(indicatorFrame),
                rowContentHeight: Double(rowContentHeight),
                visibleFrame: FFIRect(visibleFrame),
                tokenUsageVisible: tokenUsageVisible,
                secondaryQuotaVisible: secondaryQuotaVisible,
                requestedHeight: requestedHeight.map(Double.init)
            ),
            as: FFIRect.self
        ))?.cgRect ?? .zero
    }

    public static func hoverBridgeFrame(
        indicatorFrame: CGRect,
        detailFrame: CGRect
    ) -> CGRect {
        struct Req: Encodable {
            let op = "hoverBridgeFrame"
            let indicatorFrame: FFIRect
            let detailFrame: FFIRect
        }
        guard let rect = try? RustFFI.invokeNullable(
            "layout.detail",
            Req(indicatorFrame: FFIRect(indicatorFrame), detailFrame: FFIRect(detailFrame)),
            as: FFIRect.self
        ) else {
            return .null
        }
        return rect.cgRect
    }
}
