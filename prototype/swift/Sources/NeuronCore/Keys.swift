/// A macOS virtual key code. Codes are *positional* (ANSI layout positions), which is what games
/// and streaming clients expect: `.w` is the key left of E whatever the active keyboard layout.
public struct Key: Hashable, Sendable, CustomStringConvertible {
    public let code: UInt16
    public let name: String

    public init(code: UInt16, name: String) {
        self.code = code
        self.name = name
    }

    public var description: String { name }

    public static let w = Key(code: 13, name: "W")
    public static let a = Key(code: 0, name: "A")
    public static let s = Key(code: 1, name: "S")
    public static let d = Key(code: 2, name: "D")
    public static let q = Key(code: 12, name: "Q")
    public static let e = Key(code: 14, name: "E")
    public static let r = Key(code: 15, name: "R")
    public static let f = Key(code: 3, name: "F")
    public static let c = Key(code: 8, name: "C")
    public static let space = Key(code: 49, name: "Space")
    public static let tab = Key(code: 48, name: "Tab")
    public static let leftShift = Key(code: 56, name: "LeftShift")
    public static let leftControl = Key(code: 59, name: "LeftControl")
    public static let leftOption = Key(code: 58, name: "LeftOption")
    public static let up = Key(code: 126, name: "Up")
    public static let down = Key(code: 125, name: "Down")
    public static let left = Key(code: 123, name: "Left")
    public static let right = Key(code: 124, name: "Right")

    public static let all: [Key] = [
        .w, .a, .s, .d, .q, .e, .r, .f, .c, .space, .tab,
        .leftShift, .leftControl, .leftOption, .up, .down, .left, .right,
    ]

    /// Case-insensitive lookup by name ("space", "leftshift", "w"…).
    public static func named(_ name: String) -> Key? {
        let wanted = name.lowercased()
        let aliases = ["shift": "leftshift", "ctrl": "leftcontrol", "control": "leftcontrol",
                       "alt": "leftoption", "option": "leftoption"]
        let resolved = aliases[wanted] ?? wanted
        return all.first { $0.name.lowercased() == resolved }
    }
}

/// Which key each stick direction (and the stick click) produces.
public struct StickKeyBinding: Sendable, Equatable {
    public var up: Key?
    public var down: Key?
    public var left: Key?
    public var right: Key?
    public var click: Key?

    public init(up: Key?, down: Key?, left: Key?, right: Key?, click: Key? = nil) {
        self.up = up
        self.down = down
        self.left = left
        self.right = right
        self.click = click
    }

    /// WASD by position (prints ZQSD on an AZERTY layout).
    public static let wasd = StickKeyBinding(up: .w, down: .s, left: .a, right: .d)
    public static let arrows = StickKeyBinding(up: .up, down: .down, left: .left, right: .right)

    public func keys(for direction: Direction) -> Set<Key> {
        var keys = Set<Key>()
        if direction.contains(.up), let up { keys.insert(up) }
        if direction.contains(.down), let down { keys.insert(down) }
        if direction.contains(.left), let left { keys.insert(left) }
        if direction.contains(.right), let right { keys.insert(right) }
        return keys
    }
}
