import Foundation

/// Device-independent gamepad snapshot (decoupled from the USB reader so the core stays testable).
public struct GamepadState: Sendable, Equatable {
    public var leftX: Int16 = 0, leftY: Int16 = 0
    public var rightX: Int16 = 0, rightY: Int16 = 0
    public var leftStickClick = false
    public var rightStickClick = false

    public init() {}
}

public enum StickSide: String, Sendable {
    case left, right
}

/// Feeds gamepad states through a `StickMapper` and turns direction changes into key down/up
/// events on a `KeyOutput`. Guarantees no key stays stuck: `releaseAll()` lifts everything.
public final class StickEngine: @unchecked Sendable {
    public struct Change: Sendable {
        public let direction: Direction
        public let x: Double
        public let y: Double
    }

    private let lock = NSLock()
    private var mapper: StickMapper
    private let binding: StickKeyBinding
    private let side: StickSide
    private let output: KeyOutput
    private var pressed = Set<Key>()
    private var clickPressed = false
    private let onChange: (@Sendable (Change) -> Void)?

    public init(
        side: StickSide,
        mapper: StickMapper,
        binding: StickKeyBinding,
        output: KeyOutput,
        onChange: (@Sendable (Change) -> Void)? = nil
    ) {
        self.side = side
        self.mapper = mapper
        self.binding = binding
        self.output = output
        self.onChange = onChange
    }

    public func handle(_ state: GamepadState) {
        lock.lock()
        defer { lock.unlock() }

        let (rawX, rawY) = side == .right ? (state.rightX, state.rightY) : (state.leftX, state.leftY)
        let before = mapper.direction
        let direction = mapper.update(rawX: rawX, rawY: rawY)
        if direction != before {
            onChange?(Change(direction: direction, x: StickMapper.normalize(rawX), y: StickMapper.normalize(rawY)))
            apply(binding.keys(for: direction))
        }

        let click = side == .right ? state.rightStickClick : state.leftStickClick
        if click != clickPressed, let key = binding.click {
            clickPressed = click
            click ? output.keyDown(key) : output.keyUp(key)
        }
    }

    /// Releases every key this engine holds down (call on stop, disconnect or profile switch).
    public func releaseAll() {
        lock.lock()
        defer { lock.unlock() }
        apply([])
        mapper.reset()
        if clickPressed, let key = binding.click { output.keyUp(key) }
        clickPressed = false
    }

    private func apply(_ wanted: Set<Key>) {
        for key in pressed.subtracting(wanted) { output.keyUp(key) }
        for key in wanted.subtracting(pressed) { output.keyDown(key) }
        pressed = wanted
    }
}
