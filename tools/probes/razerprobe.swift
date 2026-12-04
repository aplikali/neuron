// Read-only Razer protocol probe (90-byte feature reports, GET commands only).
// usage: razerprobe <pid hex>...
import Foundation
import IOKit.hid

func crc(_ r: [UInt8]) -> UInt8 { r[2..<88].reduce(0, ^) }

func request(_ dev: IOHIDDevice, tid: UInt8, cls: UInt8, id: UInt8, size: UInt8, args: [UInt8] = []) -> [UInt8]? {
    var r = [UInt8](repeating: 0, count: 90)
    r[1] = tid; r[5] = size; r[6] = cls; r[7] = id
    for (i, a) in args.enumerated() { r[8 + i] = a }
    r[88] = crc(r)
    guard IOHIDDeviceSetReport(dev, kIOHIDReportTypeFeature, 0, r, 90) == kIOReturnSuccess else { return nil }
    for _ in 0..<20 {
        usleep(15_000)
        var resp = [UInt8](repeating: 0, count: 90); var len = 90
        guard IOHIDDeviceGetReport(dev, kIOHIDReportTypeFeature, 0, &resp, &len) == kIOReturnSuccess else { return nil }
        if resp[0] == 0x01 { continue }                   // busy
        if resp[6] == cls && resp[7] == id { return resp }
    }
    return nil
}

let status = [0: "new", 1: "busy", 2: "ok", 3: "fail", 4: "timeout", 5: "unsupported"]
let manager = IOHIDManagerCreate(kCFAllocatorDefault, 0)
for arg in CommandLine.arguments.dropFirst() {
    let pid = Int(arg, radix: 16)!
    IOHIDManagerSetDeviceMatching(manager, [kIOHIDVendorIDKey: 0x1532, kIOHIDProductIDKey: pid] as CFDictionary)
    let devices = (IOHIDManagerCopyDevices(manager) as? Set<IOHIDDevice>) ?? []
    guard let dev = devices.first(where: { (IOHIDDeviceGetProperty($0, kIOHIDMaxFeatureReportSizeKey as CFString) as? Int) == 90 }) else {
        print("1532:\(arg): no 90-byte control interface"); continue
    }
    let name = IOHIDDeviceGetProperty(dev, kIOHIDProductKey as CFString) as? String ?? "?"
    let open = IOHIDDeviceOpen(dev, 0)
    print("== \(name) (1532:\(arg)) open=\(open == kIOReturnSuccess ? "OK" : String(format: "0x%08x", open))")
    guard open == kIOReturnSuccess else { continue }
    var tid: UInt8 = 0
    for t: UInt8 in [0x1f, 0xff, 0x3f, 0x9f] {
        if let r = request(dev, tid: t, cls: 0x00, id: 0x81, size: 0x02), r[0] == 2 { tid = t; print(String(format: "  transaction id 0x%02x, firmware v%d.%d", t, r[8], r[9])); break }
    }
    guard tid != 0 else { print("  no answer to firmware query"); continue }
    func q(_ label: String, _ cls: UInt8, _ id: UInt8, _ size: UInt8, _ args: [UInt8] = [], _ show: ([UInt8]) -> String) {
        guard let r = request(dev, tid: tid, cls: cls, id: id, size: size, args: args) else { print("  \(label): no reply"); return }
        print("  \(label): " + (r[0] == 2 ? show(Array(r[8..<88])) : "status \(status[Int(r[0])] ?? "\(r[0])")"))
    }
    q("serial", 0x00, 0x82, 0x16) { String(bytes: $0.prefix(22).filter { $0 > 0x20 }, encoding: .ascii) ?? "?" }
    q("device mode", 0x00, 0x84, 0x02) { String(format: "0x%02x (0x00 normal, 0x03 driver)", $0[0]) }
    q("poll rate", 0x00, 0x85, 0x01) { a in ["\(a[0])": ""].keys.first.map { _ in [0x01: "1000 Hz", 0x02: "500 Hz", 0x08: "125 Hz"][Int(a[0])] ?? String(format: "code 0x%02x", a[0]) }! }
    q("poll rate (HyperPolling)", 0x00, 0xC0, 0x01) { a in [0x01: "8000 Hz", 0x02: "4000 Hz", 0x04: "2000 Hz", 0x08: "1000 Hz", 0x10: "500 Hz", 0x40: "125 Hz"][Int(a[0])] ?? String(format: "code 0x%02x", a[0]) }
    q("current DPI", 0x04, 0x85, 0x07, [0x00]) { a in "\(Int(a[1]) << 8 | Int(a[2])) x \(Int(a[3]) << 8 | Int(a[4]))" }
    q("DPI stages", 0x04, 0x86, 0x26, [0x01]) { a in
        let n = Int(a[2]); return "active \(a[1]) of \(n): " + (0..<min(n, 5)).map { i in let o = 3 + i * 7; return "\(Int(a[o + 1]) << 8 | Int(a[o + 2]))" }.joined(separator: ", ")
    }
    q("scroll mode", 0x02, 0x94, 0x02, [0x01]) { a in a[1] == 0 ? "tactile (crantée)" : a[1] == 1 ? "free spin (roue libre)" : String(format: "code 0x%02x", a[1]) }
    q("scroll acceleration", 0x02, 0x96, 0x02, [0x01]) { a in a[1] == 0 ? "off" : "on" }
    q("smart reel", 0x02, 0x97, 0x02, [0x01]) { a in a[1] == 0 ? "off" : "on" }
    q("battery", 0x07, 0x80, 0x02) { a in "\(Int(Double(a[1]) / 255 * 100))%" }
    q("charging", 0x07, 0x84, 0x02) { a in a[1] == 1 ? "yes" : "no" }
    IOHIDDeviceClose(dev, 0)
}
