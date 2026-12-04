// neuron-stick — Tartarus V2 Pro thumbstick → keyboard keys.
//
// The stick shows up on one of two channels depending on the Tartarus' current mode:
//   • xinput : driverless Xbox 360 interface 0 (IOUSBHost, no permission needed)
//   • hid#11 : Razer analog report #11 on the composite keyboard interface (needs Input Monitoring)
// By default both are read and whichever one moves drives the keys.
import Foundation
import NeuronCore
import XInputUSB

setvbuf(stdout, nil, _IOLBF, 0)

let usage = """
usage: neuron-stick [options]
  --output print|keys     print = dry run (default), keys = inject real key events
  --source auto|xinput|hid  input channel(s) to read (default: auto = both)
  --stick right|left      which XInput stick carries the thumbstick (default: right)
  --keys wasd|arrows      direction keys, by position (default: wasd; ZQSD on AZERTY)
  --click <key>|none      key for the stick click (default: space; XInput channel only for now)
  --deadzone <0-1>        deflection needed to press (default: 0.30)
  --diagonal <0-90>       width in degrees of diagonal sectors (default: 45)
  --rotate <degrees>      XInput channel: counter-clockwise rotation fixing orientation
                          (default: 90 for the Tartarus V2 Pro, calibrated; else 0)
  --invert-x, --invert-y  XInput channel: mirror an axis
  --hid-rotate <degrees>, --hid-invert-x, --hid-invert-y   same for the hid#11 channel
                          (default: 90 for the Tartarus V2 Pro, calibrated; else 0)
  --trace                 also print unknown report #11 elements and other HID reports (on change)
  --stats                 every second: reports received per channel, frontmost app, Secure Input owner
  --duration <seconds>    stop automatically (default: run until Ctrl-C)
  --delay <seconds>       wait before reading the stick, to switch to the target app first
  --vid/--pid <hex>       USB device (default: 1532:02eb, Razer Tartarus V2 Pro)
"""

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data("neuron-stick: \(message)\n".utf8))
    exit(1)
}

// MARK: Arguments

var outputMode = "print"
var source = "auto"
var side = StickSide.right
var binding = StickKeyBinding.wasd
var clickKey: Key? = .space
var config = StickMapperConfig()
var hidConfig = StickMapperConfig()
var duration: Double?
var delay: Double = 0
var rotation: Double?
var hidRotation: Double?
var trace = false
var stats = false
var vendorID: UInt16 = 0x1532
var productID: UInt16 = 0x02eb

var args = Array(CommandLine.arguments.dropFirst())
func value(_ flag: String) -> String {
    guard !args.isEmpty else { fail("\(flag) needs a value") }
    return args.removeFirst()
}
func number(_ flag: String) -> Double {
    let raw = value(flag)
    guard let n = Double(raw) else { fail("\(flag): '\(raw)' is not a number") }
    return n
}
func hex(_ flag: String) -> UInt16 {
    let raw = value(flag)
    guard let n = UInt16(raw.replacingOccurrences(of: "0x", with: ""), radix: 16) else { fail("\(flag): bad hex '\(raw)'") }
    return n
}

while !args.isEmpty {
    let flag = args.removeFirst()
    switch flag {
    case "--output": outputMode = value(flag)
    case "--source":
        source = value(flag)
        guard ["auto", "xinput", "hid"].contains(source) else { fail("--source must be auto, xinput or hid") }
    case "--stick":
        guard let s = StickSide(rawValue: value(flag)) else { fail("--stick must be left or right") }
        side = s
    case "--keys":
        switch value(flag) {
        case "wasd": binding = .wasd
        case "arrows": binding = .arrows
        default: fail("--keys must be wasd or arrows")
        }
    case "--click":
        let name = value(flag)
        if name == "none" { clickKey = nil } else {
            guard let key = Key.named(name) else {
                fail("unknown key '\(name)'. Known: \(Key.all.map(\.name).joined(separator: ", "))")
            }
            clickKey = key
        }
    case "--deadzone": config.deadzone = number(flag)
    case "--diagonal": config.diagonalWidth = number(flag)
    case "--rotate": rotation = number(flag)
    case "--invert-x": config.invertX = true
    case "--invert-y": config.invertY = true
    case "--hid-rotate": hidRotation = number(flag)
    case "--hid-invert-x": hidConfig.invertX = true
    case "--hid-invert-y": hidConfig.invertY = true
    case "--trace": trace = true
    case "--stats": stats = true
    case "--duration": duration = number(flag)
    case "--delay": delay = number(flag)
    case "--vid": vendorID = hex(flag)
    case "--pid": productID = hex(flag)
    case "-h", "--help": print(usage); exit(0)
    default: fail("unknown option \(flag)\n\(usage)")
    }
}
binding.click = clickKey
// Calibrated with the hardware on both channels (xinput 2026-11-27, hid#11 2026-11-28):
// pushing forward reads +X (RX / element 0xFB) and pushing right reads -Y (RY / element 0xFC).
let isTartarusV2Pro = vendorID == 0x1532 && productID == 0x02eb
config.rotation = rotation ?? (isTartarusV2Pro ? 90 : 0)
hidConfig.rotation = hidRotation ?? (isTartarusV2Pro ? 90 : 0)
hidConfig.deadzone = config.deadzone
hidConfig.diagonalWidth = config.diagonalWidth

// MARK: Wiring

let output: KeyOutput
switch outputMode {
case "print": output = ConsoleKeyOutput()
case "keys":
    do { output = try CGEventKeyOutput() } catch { fail("\(error)") }
default: fail("--output must be print or keys")
}

final class ReportCounter: @unchecked Sendable {
    private let lock = NSLock()
    private var value = 0
    func increment() { lock.lock(); value += 1; lock.unlock() }
    var count: Int { lock.lock(); defer { lock.unlock() }; return value }
}

func makeEngine(_ label: String, side: StickSide, config: StickMapperConfig) -> StickEngine {
    StickEngine(side: side, mapper: StickMapper(config: config), binding: binding, output: output) { change in
        print(String(format: "[%@] %@  (x=%+.2f y=%+.2f)", label, change.direction.description, change.x, change.y))
    }
}

let xinputEngine = makeEngine("xinput", side: side, config: config)
let hidEngine = makeEngine("hid#11", side: .right, config: hidConfig)
let xinputReader = NRXInputReader(vendorID: vendorID, productID: productID, interfaceNumber: 0)
let hidReader = RazerHIDReader(vendorID: vendorID, productID: productID)
let xinputCount = ReportCounter()
let hidCount = ReportCounter()

/// `--trace`: prints what else the Tartarus sends, only when it changes (used to locate the stick click).
/// Called from the HID reader's serial queue only.
final class Tracer: @unchecked Sendable {
    private var lastReports: [UInt32: [UInt8]] = [:]
    private var lastExtra: [UInt8: Int16] = [:]

    func analog(_ elements: [UInt8: Int16]) {
        let extra = elements.filter { $0.key != RazerAnalogReport.stickAxisA && $0.key != RazerAnalogReport.stickAxisB }
        guard extra != lastExtra else { return }
        lastExtra = extra
        let text = extra.isEmpty ? "(none)"
            : extra.sorted { $0.key < $1.key }.map { String(format: "0x%02X=%d", $0.key, $0.value) }.joined(separator: " ")
        print("[trace] hid#11 other elements: \(text)")
    }

    func report(_ id: UInt32, _ bytes: [UInt8]) {
        guard lastReports[id] != bytes else { return }
        lastReports[id] = bytes
        let used = bytes.lastIndex { $0 != 0 }.map { bytes[...$0] } ?? []
        print("[trace] report #\(id): " + (used.isEmpty ? "(all zero)" : used.map { String(format: "%02x", $0) }.joined(separator: " ")))
    }
}
let tracer = trace ? Tracer() : nil

func shutdown(_ reason: String, code: Int32 = 0) -> Never {
    xinputReader.stop()
    hidReader.stop()
    xinputEngine.releaseAll()
    hidEngine.releaseAll()
    print("— \(reason) — reports received: xinput \(xinputCount.count), hid#11 \(hidCount.count)")
    exit(code)
}

func startReading() {
    var live: [String] = []
    if source != "hid" {
        do {
            try xinputReader.start(stateHandler: { raw in
                xinputCount.increment()
                var state = GamepadState()
                state.leftX = raw.leftX
                state.leftY = raw.leftY
                state.rightX = raw.rightX
                state.rightY = raw.rightY
                state.leftStickClick = raw.buttons & UInt16(NRXInputButton.leftStick.rawValue) != 0
                state.rightStickClick = raw.buttons & UInt16(NRXInputButton.rightStick.rawValue) != 0
                xinputEngine.handle(state)
            }, errorHandler: { error in
                xinputEngine.releaseAll()
                print("— xinput channel stopped: \(error.localizedDescription)")
            })
            live.append("xinput")
        } catch {
            print("xinput channel unavailable: \(error.localizedDescription)")
        }
    }
    if source != "xinput" {
        let (opened, errors) = hidReader.start(handler: { elements in
            hidCount.increment()
            tracer?.analog(elements)
            var state = GamepadState()
            state.rightX = elements[RazerAnalogReport.stickAxisA] ?? 0
            state.rightY = elements[RazerAnalogReport.stickAxisB] ?? 0
            hidEngine.handle(state)
        }, otherReports: tracer.map { t in { id, bytes in t.report(id, bytes) } })
        if opened > 0 { live.append("hid#11") } else {
            print("hid#11 channel unavailable: \(errors.joined(separator: ", "))")
        }
    }
    guard !live.isEmpty else { fail("no input channel could be opened") }
    print("▶︎ stick live on: \(live.joined(separator: " + "))")
    if stats { startStats() }
}

func startStats() {
    var last = (xinput: 0, hid: 0)
    var elapsed = 0
    let timer = DispatchSource.makeTimerSource(queue: .main)
    timer.schedule(deadline: .now() + 1, repeating: 1)
    timer.setEventHandler {
        elapsed += 1
        let now = (xinput: xinputCount.count, hid: hidCount.count)
        let secure = Diagnostics.secureInputPID().map { "ON (\(Diagnostics.appName(pid: $0)))" } ?? "off"
        print(String(format: "[stats] %3ds  xinput %+5d  hid#11 %+5d  | front: %@ | secure input: %@",
                     elapsed, now.xinput - last.xinput, now.hid - last.hid, Diagnostics.frontmostAppName(), secure))
        last = now
    }
    timer.resume()
    _ = Unmanaged.passRetained(timer)
}

// Always release held keys on Ctrl-C / kill, so nothing stays stuck in a game.
for sig in [SIGINT, SIGTERM] {
    signal(sig, SIG_IGN)
    let signalSource = DispatchSource.makeSignalSource(signal: sig, queue: .main)
    signalSource.setEventHandler { shutdown("interrupted") }
    signalSource.resume()
    _ = Unmanaged.passRetained(signalSource)
}

let mode = outputMode == "keys" ? "INJECTING keys" : "dry run (print only)"
print("neuron-stick: \(mode), source \(source), keys \(binding.up?.name ?? "-")/\(binding.left?.name ?? "-")/"
    + "\(binding.down?.name ?? "-")/\(binding.right?.name ?? "-"), click \(binding.click?.name ?? "none"), "
    + "deadzone \(config.deadzone), rotate xinput \(config.rotation)° / hid \(hidConfig.rotation)°")

if delay > 0 {
    print("starting in \(Int(delay))s — switch to the target app now")
    DispatchQueue.main.asyncAfter(deadline: .now() + delay) { startReading() }
} else {
    startReading()
}
if let duration {
    DispatchQueue.main.asyncAfter(deadline: .now() + delay + duration) { shutdown("done (\(Int(duration))s)") }
}
dispatchMain()
