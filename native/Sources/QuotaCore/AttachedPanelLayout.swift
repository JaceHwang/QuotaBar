import CoreGraphics
import Foundation

public enum AttachedPanelLayout {
    private struct Request: Encodable {
        let indicatorFrame: FFIRect
        let panelSize: FFISize
        let visibleFrame: FFIRect
        let screenMargin: Double
        let controlGap: Double
    }

    public static func frame(
        indicatorFrame: CGRect,
        panelSize: CGSize,
        visibleFrame: CGRect,
        screenMargin: CGFloat,
        controlGap: CGFloat
    ) -> CGRect {
        (try? RustFFI.invoke(
            "layout.attached_panel",
            Request(
                indicatorFrame: FFIRect(indicatorFrame),
                panelSize: FFISize(panelSize),
                visibleFrame: FFIRect(visibleFrame),
                screenMargin: Double(screenMargin),
                controlGap: Double(controlGap)
            ),
            as: FFIRect.self
        ))?.cgRect ?? .zero
    }
}
