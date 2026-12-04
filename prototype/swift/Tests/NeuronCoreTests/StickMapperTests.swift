import Foundation
import Testing
@testable import NeuronCore

@Suite struct StickMapperTests {
    @Test func centerIsNeutral() {
        var m = StickMapper()
        #expect(m.update(x: 0, y: 0) == [])
        #expect(m.update(x: 0.1, y: -0.1) == [])
    }

    @Test func cardinalsAndDiagonals() {
        var m = StickMapper()
        #expect(m.update(x: 0, y: 1) == .up)
        #expect(m.update(x: 1, y: 0) == .right)
        #expect(m.update(x: 0, y: -1) == .down)
        #expect(m.update(x: -1, y: 0) == .left)
        #expect(m.update(x: 0.7, y: 0.7) == [.up, .right])
        #expect(m.update(x: -0.7, y: -0.7) == [.down, .left])
    }

    @Test func rawXInputValues() {
        var m = StickMapper()
        #expect(m.update(rawX: 0, rawY: 32767) == .up)
        #expect(m.update(rawX: -32768, rawY: 0) == .left)
    }

    @Test func deadzoneHasReleaseHysteresis() {
        var c = StickMapperConfig()
        c.deadzone = 0.30
        c.releaseHysteresis = 0.05
        var m = StickMapper(config: c)
        #expect(m.update(x: 0.28, y: 0) == [])       // below press threshold
        #expect(m.update(x: 0.31, y: 0) == .right)   // pressed
        #expect(m.update(x: 0.27, y: 0) == .right)   // still held: above 0.25 release threshold
        #expect(m.update(x: 0.24, y: 0) == [])       // released
    }

    @Test func angularHysteresisPreventsFlicker() {
        var m = StickMapper()  // diagonal 45° → sector edges at 22.5°, 67.5°…
        let at = { (deg: Double) -> (Double, Double) in (cos(deg * .pi / 180), sin(deg * .pi / 180)) }
        var p = at(20); #expect(m.update(x: p.0, y: p.1) == .right)
        p = at(25); #expect(m.update(x: p.0, y: p.1) == .right)            // past edge but within 6° hysteresis
        p = at(30); #expect(m.update(x: p.0, y: p.1) == [.up, .right])     // clearly in NE
        p = at(20); #expect(m.update(x: p.0, y: p.1) == [.up, .right])     // back within hysteresis of NE
        p = at(15); #expect(m.update(x: p.0, y: p.1) == .right)
    }

    /// Measured on the hardware, identical on both channels (XInput RX/RY and report #11 0xFB/0xFC):
    /// forward reads (+X, 0), right reads (0, -Y). Rotating 90° CCW fixes it.
    @Test func tartarusV2ProCalibration() {
        var c = StickMapperConfig()
        c.rotation = 90
        var m = StickMapper(config: c)
        #expect(m.update(rawX: 32767, rawY: 0) == .up)       // physical forward
        #expect(m.update(rawX: 0, rawY: -32768) == .right)   // physical right
        #expect(m.update(rawX: -32768, rawY: 0) == .down)    // physical back
        #expect(m.update(rawX: 0, rawY: 32767) == .left)     // physical left
        #expect(m.update(rawX: 23000, rawY: -23000) == [.up, .right])
    }

    @Test func diagonalWidthZeroDisablesDiagonals() {
        var c = StickMapperConfig()
        c.diagonalWidth = 0
        var m = StickMapper(config: c)
        #expect(m.update(x: 0.75, y: 0.66) == .right)
    }

    @Test func rotationAndInversion() {
        var c = StickMapperConfig()
        c.rotation = 90  // device "right" becomes "up"
        var m = StickMapper(config: c)
        #expect(m.update(x: 1, y: 0) == .up)

        var c2 = StickMapperConfig()
        c2.invertY = true
        var m2 = StickMapper(config: c2)
        #expect(m2.update(x: 0, y: 1) == .down)
    }
}

/// Samples captured from the real Tartarus V2 Pro (report #11, ID byte included).
@Suite struct RazerAnalogReportTests {
    @Test func parsesStickTriples() {
        let r = RazerAnalogReport.parse([0x0b, 0xfb, 0xf8, 0xb3, 0xfc, 0x05, 0x31, 0, 0, 0])
        #expect(r == [0xfb: -1869, 0xfc: 1329])
    }

    @Test func orderDoesNotMatterAndSaturates() {
        let r = RazerAnalogReport.parse([0x0b, 0xfc, 0x17, 0x06, 0xfb, 0x7f, 0xff, 0])
        #expect(r == [0xfc: 5894, 0xfb: 32767])
        #expect(RazerAnalogReport.parse([0x0b, 0xfb, 0x80, 0x00]) == [0xfb: -32768])
    }

    @Test func emptyPayloadMeansRest() {
        #expect(RazerAnalogReport.parse([0x0b] + Array(repeating: 0, count: 47)).isEmpty)
        #expect(RazerAnalogReport.parse([0x0b, 0xfb, 0x01]).isEmpty)  // truncated triple ignored
    }
}

@Suite struct StickEngineTests {
    final class Recorder: KeyOutput, @unchecked Sendable {
        var events: [String] = []
        func keyDown(_ key: Key) { events.append("+\(key.name)") }
        func keyUp(_ key: Key) { events.append("-\(key.name)") }
    }

    func state(x: Int16, y: Int16, click: Bool = false) -> GamepadState {
        var s = GamepadState()
        s.rightX = x
        s.rightY = y
        s.rightStickClick = click
        return s
    }

    @Test func diagonalTransitionsOnlyTouchChangedKeys() {
        let out = Recorder()
        var b = StickKeyBinding.wasd
        b.click = .space
        let engine = StickEngine(side: .right, mapper: StickMapper(), binding: b, output: out)
        engine.handle(state(x: 0, y: 32767))          // up
        engine.handle(state(x: 23000, y: 23000))      // up-right: only D goes down
        engine.handle(state(x: 32767, y: 0))          // right: only W goes up
        engine.handle(state(x: 0, y: 0, click: true)) // center + click
        engine.handle(state(x: 0, y: 0))
        #expect(out.events == ["+W", "+D", "-W", "-D", "+Space", "-Space"])
    }

    @Test func releaseAllLiftsEverything() {
        let out = Recorder()
        var b = StickKeyBinding.wasd
        b.click = .space
        let engine = StickEngine(side: .right, mapper: StickMapper(), binding: b, output: out)
        engine.handle(state(x: 23000, y: 23000, click: true))
        engine.releaseAll()
        #expect(Set(out.events.filter { $0.hasPrefix("-") }) == ["-W", "-D", "-Space"])
        #expect(out.events.count == 6)
    }

    @Test func ignoresOtherStick() {
        let out = Recorder()
        let engine = StickEngine(side: .right, mapper: StickMapper(), binding: .wasd, output: out)
        var s = GamepadState()
        s.leftX = 32767
        engine.handle(s)
        #expect(out.events.isEmpty)
    }
}
