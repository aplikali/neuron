// Puts a Razer mouse in driver mode (0x03) for N seconds, logs every raw HID report that changes
// (mouse iface: button bytes only), then ALWAYS restores normal mode (0x00) — also on Ctrl-C.
// usage: razerdriver <pid hex> <seconds>
import Foundation
import IOKit.hid

setvbuf(stdout, nil, _IOLBF, 0)
let pid = Int(CommandLine.arguments[1], radix: 16)!
let seconds = Double(CommandLine.arguments[2]) ?? 15
let tid: UInt8 = 0x1f

func request(_ dev: IOHIDDevice, cls: UInt8, id: UInt8, size: UInt8, args: [UInt8] = []) -> [UInt8]? {
    var r = [UInt8](repeating: 0, count: 90)
    r[1] = tid; r[5] = size; r[6] = cls; r[7] = id
    for (i, a) in args.enumerated() { r[8 + i] = a }
    r[88] = r[2..<88].reduce(0, ^)
    guard IOHIDDeviceSetReport(dev, kIOHIDReportTypeFeature, 0, r, 90) == kIOReturnSuccess else { return nil }
    for _ in 0..<20 {
        usleep(15_000)
        var resp = [UInt8](repeating: 0, count: 90); var len = 90
        guard IOHIDDeviceGetReport(dev, kIOHIDReportTypeFeature, 0, &resp, &len) == kIOReturnSuccess else { return nil }
        if resp[0] == 0x01 { continue }
        if resp[6] == cls && resp[7] == id { return resp }
    }
    return nil
}
func getMode(_ d: IOHIDDevice) -> String {
    guard let r = request(d, cls: 0x00, id: 0x84, size: 0x02), r[0] == 2 else { return "?" }
    return String(format: "0x%02x", r[8])
}
func setMode(_ d: IOHIDDevice, _ mode: UInt8) -> Bool {
    guard let r = request(d, cls: 0x00, id: 0x04, size: 0x02, args: [mode, 0x00]) else { return false }
    return r[0] == 2
}

let manager = IOHIDManagerCreate(kCFAllocatorDefault, 0)
IOHIDManagerSetDeviceMatching(manager, [kIOHIDVendorIDKey: 0x1532, kIOHIDProductIDKey: pid] as CFDictionary)
IOHIDManagerScheduleWithRunLoop(manager, CFRunLoopGetCurrent(), CFRunLoopMode.defaultMode.rawValue)
guard IOHIDManagerOpen(manager, 0) == kIOReturnSuccess else { print("cannot open device (Input Monitoring?)"); exit(1) }
let devices = (IOHIDManagerCopyDevices(manager) as? Set<IOHIDDevice>) ?? []
guard let control = devices.first(where: { (IOHIDDeviceGetProperty($0, kIOHIDMaxFeatureReportSizeKey as CFString) as? Int) == 90 }) else {
    print("no control interface"); exit(1)
}
func prop(_ d: IOHIDDevice, _ k: String) -> Int { (IOHIDDeviceGetProperty(d, k as CFString) as? Int) ?? 0 }
func label(_ d: IOHIDDevice) -> String {
    String(format: "page=0x%x usage=0x%x in=%d", prop(d, kIOHIDPrimaryUsagePageKey), prop(d, kIOHIDPrimaryUsageKey), prop(d, kIOHIDMaxInputReportSizeKey))
}

var restored = false
func restore() {
    guard !restored else { return }
    restored = true
    let ok = setMode(control, 0x00)
    print("— restore normal mode: \(ok ? "OK" : "FAILED") → mode now \(getMode(control))")
}
var signalSources: [DispatchSourceSignal] = []
for sig in [SIGINT, SIGTERM] {          // main queue is drained by the CFRunLoop below
    signal(sig, SIG_IGN)
    let src = DispatchSource.makeSignalSource(signal: sig, queue: .main)
    src.setEventHandler { restore(); exit(0) }
    src.resume()
    signalSources.append(src)
}

print("mode before: \(getMode(control))")
guard setMode(control, 0x03) else { print("could not set driver mode"); restore(); exit(1) }
print("driver mode set → mode now \(getMode(control)). Press the buttons now (\(Int(seconds))s)…")

var last: [String: [UInt8]] = [:]
let t0 = Date()
IOHIDManagerRegisterInputReportCallback(manager, { _, _, sender, _, reportID, report, length in
    guard let sender else { return }
    let dev = Unmanaged<IOHIDDevice>.fromOpaque(sender).takeUnretainedValue()
    let bytes = Array(UnsafeBufferPointer(start: report, count: length))
    let isMouse = prop(dev, kIOHIDPrimaryUsageKey) == 2 && prop(dev, kIOHIDPrimaryUsagePageKey) == 1
    let key = label(dev) + "#\(reportID)"
    let watched = isMouse ? Array(bytes.prefix(2)) : bytes      // ignore motion on the mouse iface
    guard last[key] != watched else { return }
    last[key] = watched
    let used = bytes.lastIndex { $0 != 0 }.map { Array(bytes[...$0]) } ?? []
    print(String(format: "%6.3fs [%@] id=%d : %@", Date().timeIntervalSince(t0), label(dev), Int(reportID),
                 used.isEmpty ? "(zero)" : used.map { String(format: "%02x", $0) }.joined(separator: " ")))
}, nil)
CFRunLoopRunInMode(.defaultMode, seconds, false)
restore()
