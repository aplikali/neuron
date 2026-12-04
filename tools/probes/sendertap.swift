// Does a CGEvent carry the IORegistry ID of the HID service that produced it?
// Listens (passive tap) and, for each key / mouse-button / first mouse move, scans every integer
// field for a value equal to a known HID service registry ID. usage: sendertap <seconds>
import Foundation
import IOKit
import CoreGraphics

var services: [UInt64: String] = [:]
for cls in ["IOHIDEventService", "IOHIDDevice", "IOHIDInterface"] {
    var it: io_iterator_t = 0
    guard IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching(cls), &it) == KERN_SUCCESS else { continue }
    while case let s = IOIteratorNext(it), s != 0 {
        var id: UInt64 = 0
        IORegistryEntryGetRegistryEntryID(s, &id)
        let product = IORegistryEntryCreateCFProperty(s, "Product" as CFString, nil, 0)?.takeRetainedValue() as? String ?? "?"
        let page = IORegistryEntryCreateCFProperty(s, "PrimaryUsagePage" as CFString, nil, 0)?.takeRetainedValue() as? Int ?? 0
        let usage = IORegistryEntryCreateCFProperty(s, "PrimaryUsage" as CFString, nil, 0)?.takeRetainedValue() as? Int ?? 0
        services[id] = "\(product) [\(cls) \(page):\(usage)]"
        IOObjectRelease(s)
    }
    IOObjectRelease(it)
}
print("known HID services: \(services.count)")

func poster(_ e: CGEvent) -> String {
    let pid = pid_t(e.getIntegerValueField(.eventSourceUnixProcessID))
    guard pid > 0 else { return "pid 0 (system / HID)" }
    var buf = [CChar](repeating: 0, count: 4096)
    let path = proc_pidpath(pid, &buf, UInt32(buf.count)) > 0 ? String(cString: buf) : "?"
    return "pid \(pid) \(path)"
}
let seconds = Double(CommandLine.arguments.dropFirst().first ?? "20") ?? 20
let t0 = Date()
var movedFrom = Set<String>()
let types: [CGEventType] = [.keyDown, .flagsChanged, .leftMouseDown, .rightMouseDown, .otherMouseDown, .mouseMoved, .scrollWheel]
let mask = types.reduce(CGEventMask(0)) { $0 | (1 << CGEventMask($1.rawValue)) } | (1 << 14)
let callback: CGEventTapCallBack = { _, type, event, _ in
    var hits: [String] = []
    for f in 0..<256 {
        let v = UInt64(bitPattern: event.getIntegerValueField(unsafeBitCast(UInt32(f), to: CGEventField.self)))
        if v > 0xFFFF, let name = services[v] { hits.append("field \(f) → \(name)") }
    }
    let label: String
    switch type {
    case .keyDown: label = "keyDown code=\(event.getIntegerValueField(.keyboardEventKeycode))"
    case .flagsChanged: label = "flags code=\(event.getIntegerValueField(.keyboardEventKeycode))"
    case .otherMouseDown: label = "mouse button \(event.getIntegerValueField(.mouseEventButtonNumber) + 1)"
    case .leftMouseDown: label = "left click"
    case .rightMouseDown: label = "right click"
    case .mouseMoved: label = "mouse move"
    case .scrollWheel: label = "scroll"
    default: label = "type \(type.rawValue)"
    }
    if type == .mouseMoved || type == .scrollWheel {          // one line per source only
        let key = label + (hits.first ?? "none")
        if movedFrom.contains(key) { return Unmanaged.passUnretained(event) }
        movedFrom.insert(key)
    }
    print(String(format: "%5.1fs %-22@ %@", Date().timeIntervalSince(t0), label as NSString,
                 hits.isEmpty ? "NO device id — posted by " + poster(event) : hits.joined(separator: " | ")))
    return Unmanaged.passUnretained(event)
}
guard let tap = CGEvent.tapCreate(tap: .cgSessionEventTap, place: .headInsertEventTap, options: .listenOnly,
                                  eventsOfInterest: mask, callback: callback, userInfo: nil) else {
    print("cannot create event tap (permission?)"); exit(1)
}
CFRunLoopAddSource(CFRunLoopGetCurrent(), CFMachPortCreateRunLoopSource(nil, tap, 0), .commonModes)
CGEvent.tapEnable(tap: tap, enable: true)
setvbuf(stdout, nil, _IOLBF, 0)
print("listening \(Int(seconds))s — press keys / buttons on each device")
CFRunLoopRunInMode(.defaultMode, seconds, false)
print("done")
