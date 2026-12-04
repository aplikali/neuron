// hidprobe — opens every HID interface of a given VID/PID (non-exclusive) and logs raw input reports.
// Usage: hidprobe <vid hex> <pid hex> <seconds>
import Foundation
import IOKit.hid

setvbuf(stdout, nil, _IOLBF, 0)

let args = CommandLine.arguments
let vid = Int(args.count > 1 ? args[1] : "1532", radix: 16)!
let pid = Int(args.count > 2 ? args[2] : "2eb", radix: 16)!
let seconds = Double(args.count > 3 ? args[3] : "60")!
let t0 = Date()

let access = IOHIDCheckAccess(kIOHIDRequestTypeListenEvent)
print("input monitoring: \(access == kIOHIDAccessTypeGranted ? "granted" : access == kIOHIDAccessTypeDenied ? "denied" : "not determined")")
if access != kIOHIDAccessTypeGranted {
    print("requesting access -> \(IOHIDRequestAccess(kIOHIDRequestTypeListenEvent))")
}

final class Iface {
    let device: IOHIDDevice
    let label: String
    let buffer: UnsafeMutablePointer<UInt8>
    let size: Int
    var last: [UInt8: [UInt8]] = [:]
    init(device: IOHIDDevice, label: String, size: Int) {
        self.device = device; self.label = label; self.size = size
        buffer = .allocate(capacity: size)
    }
}

func prop(_ d: IOHIDDevice, _ key: String) -> Int {
    (IOHIDDeviceGetProperty(d, key as CFString) as? NSNumber)?.intValue ?? -1
}

let manager = IOHIDManagerCreate(kCFAllocatorDefault, IOOptionBits(kIOHIDOptionsTypeNone))
IOHIDManagerSetDeviceMatching(manager, [kIOHIDVendorIDKey: vid, kIOHIDProductIDKey: pid] as CFDictionary)
guard let set = IOHIDManagerCopyDevices(manager) as? Set<IOHIDDevice>, !set.isEmpty else {
    print("no device matching \(String(vid, radix: 16)):\(String(pid, radix: 16))"); exit(1)
}

var ifaces: [Iface] = []
for d in set {
    let page = prop(d, kIOHIDPrimaryUsagePageKey), usage = prop(d, kIOHIDPrimaryUsageKey)
    let maxIn = max(prop(d, kIOHIDMaxInputReportSizeKey), 1)
    let label = String(format: "page=0x%04x usage=0x%02x maxIn=%d", page, usage, maxIn)
    let r = IOHIDDeviceOpen(d, IOOptionBits(kIOHIDOptionsTypeNone))
    print("open [\(label)] -> \(r == kIOReturnSuccess ? "OK" : String(format: "ERR 0x%08x", r))")
    guard r == kIOReturnSuccess else { continue }
    let i = Iface(device: d, label: label, size: maxIn)
    ifaces.append(i)
    let ctx = Unmanaged.passUnretained(i).toOpaque()
    IOHIDDeviceRegisterInputReportCallback(d, i.buffer, maxIn, { ctx, _, _, _, reportID, report, len in
        let i = Unmanaged<Iface>.fromOpaque(ctx!).takeUnretainedValue()
        let bytes = Array(UnsafeBufferPointer(start: report, count: len))
        let key = UInt8(truncatingIfNeeded: reportID)
        if i.last[key] == bytes { return }          // only print changes
        i.last[key] = bytes
        var trimmed = bytes
        while trimmed.count > 1 && trimmed.last == 0 { trimmed.removeLast() }
        let hex = trimmed.map { String(format: "%02x", $0) }.joined(separator: " ")
        print(String(format: "%7.3fs [%@] id=%d len=%d : %@", Date().timeIntervalSince(t0), i.label, Int(reportID), len, hex))
    }, ctx)
    IOHIDDeviceScheduleWithRunLoop(d, CFRunLoopGetCurrent(), CFRunLoopMode.defaultMode.rawValue)
}

print("listening \(Int(seconds))s on \(ifaces.count) interface(s)…")
CFRunLoopRunInMode(.defaultMode, seconds, false)
print("done")
