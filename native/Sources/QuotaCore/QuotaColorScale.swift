import Foundation

public struct QuotaColorComponents: Equatable, Sendable, Codable {
    public let hue: Double
    public let saturation: Double
    public let brightness: Double

    public init(hue: Double, saturation: Double, brightness: Double) {
        self.hue = hue
        self.saturation = saturation
        self.brightness = brightness
    }
}

public struct QuotaGradientStop: Equatable, Sendable, Codable {
    public let location: Double
    public let components: QuotaColorComponents

    public init(location: Double, components: QuotaColorComponents) {
        self.location = location
        self.components = components
    }
}

public enum QuotaColorScale {
    private struct ResolveRequest: Encodable { let remainingPercent: Int }

    public static let progressGradientStops: [QuotaGradientStop] = {
        (try? RustFFI.invokeNoArgs("color.gradient_stops", as: [QuotaGradientStop].self)) ?? []
    }()

    public static func components(remainingPercent: Int) -> QuotaColorComponents {
        (try? RustFFI.invoke("color.resolve", ResolveRequest(remainingPercent: remainingPercent), as: QuotaColorComponents.self))
            ?? QuotaColorComponents(hue: 0, saturation: 0.96, brightness: 0.76)
    }
}
