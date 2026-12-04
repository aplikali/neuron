import Foundation

/// Digital directions produced from an analog stick. Diagonals combine two directions.
public struct Direction: OptionSet, Hashable, Sendable, CustomStringConvertible {
    public let rawValue: UInt8
    public init(rawValue: UInt8) { self.rawValue = rawValue }

    public static let up = Direction(rawValue: 1 << 0)
    public static let down = Direction(rawValue: 1 << 1)
    public static let left = Direction(rawValue: 1 << 2)
    public static let right = Direction(rawValue: 1 << 3)

    public var description: String {
        switch self {
        case []: "·"
        case .up: "↑"
        case .down: "↓"
        case .left: "←"
        case .right: "→"
        case [.up, .right]: "↗"
        case [.up, .left]: "↖"
        case [.down, .right]: "↘"
        case [.down, .left]: "↙"
        default: "?"
        }
    }
}

public struct StickMapperConfig: Sendable, Equatable {
    /// Deflection (0…1) needed to start pressing a direction.
    public var deadzone: Double = 0.30
    /// Directions are released only once deflection drops below `deadzone - releaseHysteresis`.
    public var releaseHysteresis: Double = 0.05
    /// Angular width in degrees of each diagonal sector (0 = never diagonal, 90 = no pure cardinal).
    public var diagonalWidth: Double = 45
    /// Extra degrees the stick must travel past a sector edge before switching sectors.
    public var angularHysteresis: Double = 6
    /// Counter-clockwise rotation (degrees) applied after inversion, to fix device orientation.
    public var rotation: Double = 0
    public var invertX = false
    public var invertY = false

    public init() {}
}

/// Turns analog stick positions into 8-way digital directions, with deadzone and hysteresis
/// so that holding the stick near a threshold or a sector edge does not make keys flicker.
public struct StickMapper: Sendable {
    public var config: StickMapperConfig
    public private(set) var direction: Direction = []
    private var sector: Int?

    // Sectors counter-clockwise from +X: E, NE, N, NW, W, SW, S, SE.
    private static let sectorDirections: [Direction] = [
        .right, [.up, .right], .up, [.up, .left], .left, [.down, .left], .down, [.down, .right],
    ]

    public init(config: StickMapperConfig = .init()) {
        self.config = config
    }

    /// Raw XInput axis values (-32768…32767, Y+ = up).
    @discardableResult
    public mutating func update(rawX: Int16, rawY: Int16) -> Direction {
        update(x: Self.normalize(rawX), y: Self.normalize(rawY))
    }

    /// Normalized position, each axis in -1…1, Y+ = up.
    @discardableResult
    public mutating func update(x inputX: Double, y inputY: Double) -> Direction {
        let (x, y) = transform(inputX, inputY)
        let magnitude = min((x * x + y * y).squareRoot(), 1)

        let active = sector != nil
        let threshold = active ? config.deadzone - config.releaseHysteresis : config.deadzone
        guard magnitude >= threshold, magnitude > 0 else {
            sector = nil
            direction = []
            return direction
        }

        let angle = atan2(y, x) * 180 / .pi
        if let current = sector,
           Self.angularDistance(angle, Self.center(current)) <= halfWidth(current) + config.angularHysteresis {
            // Stay in the current sector.
        } else {
            sector = (0..<8).min { a, b in
                Self.angularDistance(angle, Self.center(a)) - halfWidth(a)
                    < Self.angularDistance(angle, Self.center(b)) - halfWidth(b)
            }
        }
        direction = sector.map { Self.sectorDirections[$0] } ?? []
        return direction
    }

    public mutating func reset() {
        sector = nil
        direction = []
    }

    // MARK: Helpers

    public static func normalize(_ raw: Int16) -> Double {
        max(-1, min(1, Double(raw) / 32767))
    }

    private func transform(_ x: Double, _ y: Double) -> (Double, Double) {
        let x = config.invertX ? -x : x
        let y = config.invertY ? -y : y
        guard config.rotation != 0 else { return (x, y) }
        let r = config.rotation * .pi / 180
        return (x * cos(r) - y * sin(r), x * sin(r) + y * cos(r))
    }

    private func halfWidth(_ sector: Int) -> Double {
        let diagonal = max(0, min(90, config.diagonalWidth))
        return sector.isMultiple(of: 2) ? (90 - diagonal) / 2 : diagonal / 2
    }

    private static func center(_ sector: Int) -> Double { Double(sector) * 45 }

    private static func angularDistance(_ a: Double, _ b: Double) -> Double {
        abs(remainder(a - b, 360))
    }
}
