// READ-ONLY dump of the Naga V3 Pro onboard button mappings (class 0x02 cmd 0x8C), profile 1, normal layer.
// usage: nagamap <pid hex> <backup.json>
import Foundation
import IOKit.hid

let pid = Int(CommandLine.arguments[1], radix: 16)!
let backupPath = CommandLine.arguments[2]
func request(_ dev: IOHIDDevice, cls: UInt8, id: UInt8, size: UInt8, args: [UInt8]) -> [UInt8]? {
    var r = [UInt8](repeating: 0, count: 90)
    r[1] = 0x1f; r[5] = size; r[6] = cls; r[7] = id
    for (i, a) in args.enumerated() { r[8 + i] = a }
    r[88] = r[2..<88].reduce(0, ^)
    for attempt in 0..<30 {                       // status 0x04 = mouse asleep / out of reach: wait and resend
        guard IOHIDDeviceSetReport(dev, kIOHIDReportTypeFeature, 0, r, 90) == kIOReturnSuccess else { return nil }
        for _ in 0..<20 {
            usleep(12_000)
            var resp = [UInt8](repeating: 0, count: 90); var len = 90
            guard IOHIDDeviceGetReport(dev, kIOHIDReportTypeFeature, 0, &resp, &len) == kIOReturnSuccess else { return nil }
            if resp[0] == 0x01 { continue }
            if resp[0] == 0x04 { break }
            if resp[6] == cls && resp[7] == id && resp[9] == args[1] { return resp }   // match the button id too (late replies)
        }
        if attempt == 0 && args[1] == 0x01 { print("mouse not answering (asleep?) — move it a little…") }
        usleep(150_000)
    }
    return nil
}
let m = IOHIDManagerCreate(kCFAllocatorDefault, 0)
IOHIDManagerSetDeviceMatching(m, [kIOHIDVendorIDKey: 0x1532, kIOHIDProductIDKey: pid] as CFDictionary)
guard let dev = ((IOHIDManagerCopyDevices(m) as? Set<IOHIDDevice>) ?? [])
        .first(where: { (IOHIDDeviceGetProperty($0, kIOHIDMaxFeatureReportSizeKey as CFString) as? Int) == 90 }),
      IOHIDDeviceOpen(dev, 0) == kIOReturnSuccess else { print("no control interface"); exit(1) }

let names: [UInt8: String] = [0x01: "left click", 0x02: "right click", 0x03: "wheel click", 0x04: "back", 0x05: "forward",
    0x09: "wheel up", 0x0A: "wheel down", 0x0B: "DPI btn front?", 0x0C: "DPI btn rear?", 0x0E: "bottom profile btn",
    0x34: "tilt left", 0x35: "tilt right", 0x39: "top btn 3?", 0x6A: "below wheel (scroll toggle)"]
func describe(_ rec: [UInt8]) -> String {
    let p = Array(rec[5...])
    switch rec[3] {
    case 0x00: return "disabled"
    case 0x01: return "mouse button \(p[0])"
    case 0x02: return String(format: "key mod=0x%02x hid=0x%02x", p[0], p[1])
    case 0x06: return "DPI " + (p[0] == 1 ? "up" : p[0] == 2 ? "down" : String(format: "0x%02x", p[0]))
    case 0x07: return String(format: "profile 0x%02x", p[0])
    case 0x0C: return String(format: "firmware default (0x%02x)", p[0])
    case 0x0E: return String(format: "tilt scroll 0x%02x", p[0])
    case 0x12: return "scroll-mode toggle"
    default: return String(format: "type 0x%02x", rec[3])
    }
}
// Wake check: firmware query answered by the mouse itself (0x04 = asleep / out of reach).
var awake = false
for _ in 0..<40 {
    var r = [UInt8](repeating: 0, count: 90)
    r[1] = 0x1f; r[5] = 0x02; r[6] = 0x00; r[7] = 0x81; r[88] = r[2..<88].reduce(0, ^)
    _ = IOHIDDeviceSetReport(dev, kIOHIDReportTypeFeature, 0, r, 90)
    usleep(40_000)
    var resp = [UInt8](repeating: 0, count: 90); var len = 90
    if IOHIDDeviceGetReport(dev, kIOHIDReportTypeFeature, 0, &resp, &len) == kIOReturnSuccess, resp[0] == 0x02 { awake = true; break }
    usleep(200_000)
}
guard awake else { print("Naga not answering (asleep?) — move it, then run again"); exit(2) }
var backup: [[String: Any]] = []
for id in UInt8(0x01)...UInt8(0x7F) {
    guard let r = request(dev, cls: 0x02, id: 0x8C, size: 0x0A, args: [0x01, id, 0x00]), r[0] == 0x02 else { continue }
    let rec = Array(r[8..<18])
    if rec.allSatisfy({ $0 == 0 }) { continue }
    let hex = rec.map { String(format: "%02x", $0) }.joined(separator: " ")
    let side = (0x40...0x4B).contains(id) ? "side \(Int(id) - 0x3F)" : (0x50...0x55).contains(id) ? "6-panel \(Int(id) - 0x4F)" : (names[id] ?? "?")
    print(String(format: "0x%02x  %-28@ %@   → %@", id, side as NSString, hex, describe(rec)))
    backup.append(["id": Int(id), "record": rec.map { Int($0) }])
}
let json = try! JSONSerialization.data(withJSONObject: ["device": "Razer Naga V3 Pro 1532:\(String(pid, radix: 16))", "profile": 1,
    "date": ISO8601DateFormatter().string(from: Date()), "mappings": backup], options: [.prettyPrinted, .sortedKeys])
try! json.write(to: URL(fileURLWithPath: backupPath))
print("\(backup.count) mappings saved to \(backupPath)")
