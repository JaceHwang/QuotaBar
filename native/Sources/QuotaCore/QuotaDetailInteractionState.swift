import Foundation

public struct QuotaDetailInteractionState: Equatable, Sendable {
    private struct WireState: Codable, Equatable, Sendable {
        var isPinned: Bool
        var isLockedOpen: Bool
        var isPointerInside: Bool
        var suppressHoverUntilExit: Bool
    }
    private struct StepRequest: Encodable {
        let state: WireState
        let action: String
        let pointerInside: Bool
    }
    private struct StepResponse: Decodable {
        let state: WireState
        let isPinned: Bool
        let isLockedOpen: Bool
        let shouldShowDetail: Bool
    }

    private var wire = WireState(
        isPinned: false,
        isLockedOpen: false,
        isPointerInside: false,
        suppressHoverUntilExit: false
    )

    public var isPinned: Bool { wire.isPinned }
    public var isLockedOpen: Bool { wire.isLockedOpen }

    public init() {}

    public var shouldShowDetail: Bool {
        (try? RustFFI.invoke(
            "interaction.detail_step",
            StepRequest(state: wire, action: "query", pointerInside: false),
            as: StepResponse.self
        ))?.shouldShowDetail ?? false
    }

    public mutating func updatePointerInside(_ inside: Bool) {
        apply("updatePointerInside", pointerInside: inside)
    }

    public mutating func togglePinned(pointerInside: Bool) {
        apply("togglePinned", pointerInside: pointerInside)
    }

    public mutating func toggleLockedOpen(pointerInside: Bool) {
        apply("toggleLockedOpen", pointerInside: pointerInside)
    }

    public mutating func dismissForOutsideInteraction() {
        apply("dismissForOutsideInteraction", pointerInside: false)
    }

    public mutating func dismissForContextMenu() {
        apply("dismissForContextMenu", pointerInside: false)
    }

    public mutating func reset() {
        apply("reset", pointerInside: false)
    }

    private mutating func apply(_ action: String, pointerInside: Bool) {
        if let res = try? RustFFI.invoke(
            "interaction.detail_step",
            StepRequest(state: wire, action: action, pointerInside: pointerInside),
            as: StepResponse.self
        ) {
            wire = res.state
        }
    }
}
