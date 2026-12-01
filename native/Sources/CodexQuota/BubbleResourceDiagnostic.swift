import AppKit
import QuotaCore

/// Explicit packaging diagnostic: no account, settings, delivery queue or network access.
@MainActor
enum BubbleResourceDiagnostic {
    static func run() -> Int32 {
        guard let screen = NSScreen.main else { print("No display for bubble diagnostic"); return 3 }
        let frame = screen.visibleFrame
        let anchor = CGRect(x: frame.midX, y: frame.midY, width: 40, height: 40)
        let examples: [(ExperienceNotificationKind, NotificationCategory)] = [
            (.test, .quotaLow), (.recovery, .quotaRecovered),
            (.bank, .bankExpiring72h), (.update, .updateAvailable)
        ]
        func descendants(_ view: NSView) -> [NSView] { [view] + view.subviews.flatMap(descendants) }
        for (index, example) in examples.enumerated() {
            let bubble = CharacterNotificationBubble()
            defer { bubble.dismiss() }
            let message = ExperienceNotification(id: "resource-check-\(index)", kind: example.0, epoch: nil, title: "Example notification", body: "Packaged resource check", createdAt: Date(), category: example.1)
            let view = bubble.content(message: message, dark: false, language: .english, width: 420)
            guard descendants(view).compactMap({ $0 as? NSImageView }).first?.image != nil else {
                print("Missing bubble artwork; content survived without a resource-bundle trap")
                return 2
            }
            guard bubble.show(message: message, anchor: anchor, dark: false, language: .english) else {
                print("Packaged bubble could not be shown")
                return 3
            }
            RunLoop.current.run(until: Date().addingTimeInterval(0.2))
            guard bubble.panel.isVisible else { return 3 }
        }
        print("PASS packaged notification artwork and visible bubbles (4)")
        return 0
    }
}
