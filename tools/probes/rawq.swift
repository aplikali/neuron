// READ-ONLY: send one Razer GET and print the raw replies. usage: rawq <pid> <class> <cmd> <size> <args hex...>
import Foundation
import IOKit.hid
let a = CommandLine.arguments
let pid = Int(a[1], radix: 16)!, cls = UInt8(a[2], radix: 16)!, cmd = UInt8(a[3], radix: 16)!, size = UInt8(a[4], radix: 16)!
let args = a.dropFirst(5).map { UInt8($0, radix: 16)! }
precondition(cmd & 0x80 != 0, "read-only tool: GET commands (0x8x) only")
let m = IOHIDManagerCreate(kCFAllocatorDefault, 0)
IOHIDManagerSetDeviceMatching(m, [kIOHIDVendorIDKey: 0x1532, kIOHIDProductIDKey: pid] as CFDictionary)
guard let dev = ((IOHIDManagerCopyDevices(m) as? Set<IOHIDDevice>) ?? [])
        .first(where: { (IOHIDDeviceGetProperty($0, kIOHIDMaxFeatureReportSizeKey as CFString) as? Int) == 90 }),
      IOHIDDeviceOpen(dev, 0) == kIOReturnSuccess else { print("no control interface"); exit(1) }
var r = [UInt8](repeating: 0, count: 90)
r[1] = 0x1f; r[5] = size; r[6] = cls; r[7] = cmd
for (i, v) in args.enumerated() { r[8 + i] = v }
r[88] = r[2..<88].reduce(0, ^)
print("set -> \(IOHIDDeviceSetReport(dev, kIOHIDReportTypeFeature, 0, r, 90) == kIOReturnSuccess ? "OK" : "FAIL")")
for i in 0..<4 {
    usleep(20_000)
    var resp = [UInt8](repeating: 0, count: 90); var len = 90
    let g = IOHIDDeviceGetReport(dev, kIOHIDReportTypeFeature, 0, &resp, &len)
    let used = resp.prefix(20).map { String(format: "%02x", $0) }.joined(separator: " ")
    print("get #\(i) -> \(g == kIOReturnSuccess ? "OK" : String(format: "0x%08x", g)) len=\(len): \(used) … crc=\(String(format: "%02x", resp[88]))")
}
