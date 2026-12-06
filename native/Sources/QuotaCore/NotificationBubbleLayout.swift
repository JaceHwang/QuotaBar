import CoreGraphics
import Foundation

public enum NotificationBubbleLayout {
    private struct Request: Encodable {
        let anchor: FFIRect
        let workArea: FFIRect
        let size: FFISize
    }

    public static func place(anchor: CGRect, workArea: CGRect, size: CGSize) -> CGRect? {
        (try? RustFFI.invokeNullable(
            "layout.notification_bubble",
            Request(anchor: FFIRect(anchor), workArea: FFIRect(workArea), size: FFISize(size)),
            as: FFIRect.self
        ))?.cgRect
    }
}
