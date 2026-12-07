// Naga V3 Pro onboard mapping tool.
//   nagactl <pid> ringtest                      read-only: DPI/profile before & after one ring-finger click (voice prompt)
//   nagactl <pid> get <id>                      read-only: one mapping record
//   nagactl <pid> set <id> <10 record bytes>    write one record, then read it back and compare (never id 0x01)
//   nagactl <pid> restore <backup.json> <id>    write back the record saved in the backup for that id,
//                                               on the normal layer: byte 2 of a record read is not the
//                                               layer, but in a write it picks it (1 = Hypershift)
import Foundation
import IOKit.hid
setvbuf(stdout, nil, _IOLBF, 0)
let a = CommandLine.arguments
func hex(_ s: String) -> UInt8 { guard let v = UInt8(s.replacingOccurrences(of: "0x", with: ""), radix: 16) else { print("bad hex \(s)"); exit(1) }; return v }
let pid = Int(a[1], radix: 16)!
let m = IOHIDManagerCreate(kCFAllocatorDefault, 0)
IOHIDManagerSetDeviceMatching(m, [kIOHIDVendorIDKey: 0x1532, kIOHIDProductIDKey: pid] as CFDictionary)
guard let dev = ((IOHIDManagerCopyDevices(m) as? Set<IOHIDDevice>) ?? [])
        .first(where: { (IOHIDDeviceGetProperty($0, kIOHIDMaxFeatureReportSizeKey as CFString) as? Int) == 90 }),
      IOHIDDeviceOpen(dev, 0) == kIOReturnSuccess else { print("no control interface"); exit(1) }

/// Sends one command; retries while the mouse sleeps (status 0x04); returns the reply args (80 bytes) on status 0x02.
func call(_ cls: UInt8, _ cmd: UInt8, _ size: UInt8, _ args: [UInt8], matchArg1: Bool = false) -> [UInt8]? {
    var r = [UInt8](repeating: 0, count: 90)
    r[1] = 0x1f; r[5] = size; r[6] = cls; r[7] = cmd
    for (i, v) in args.enumerated() { r[8 + i] = v }
    r[88] = r[2..<88].reduce(0, ^)
    for attempt in 0..<40 {
        guard IOHIDDeviceSetReport(dev, kIOHIDReportTypeFeature, 0, r, 90) == kIOReturnSuccess else { return nil }
        for _ in 0..<20 {
            usleep(12_000)
            var resp = [UInt8](repeating: 0, count: 90); var len = 90
            guard IOHIDDeviceGetReport(dev, kIOHIDReportTypeFeature, 0, &resp, &len) == kIOReturnSuccess else { return nil }
            if resp[0] == 0x01 { continue }
            if resp[0] == 0x04 { break }
            guard resp[6] == cls, resp[7] == cmd, !matchArg1 || resp[9] == args[1] else { continue }
            return resp[0] == 0x02 ? Array(resp[8..<88]) : nil
        }
        if attempt == 0 { print("(mouse asleep? move it a little)") }
        usleep(200_000)
    }
    return nil
}
func record(_ id: UInt8) -> [UInt8]? { call(0x02, 0x8C, 0x0A, [0x01, id, 0x00], matchArg1: true).map { Array($0.prefix(10)) } }
func show(_ r: [UInt8]?) -> String { r.map { $0.map { String(format: "%02x", $0) }.joined(separator: " ") } ?? "no reply" }
func write(_ id: UInt8, _ rec: [UInt8]) -> Never {
    guard id != 0x01 else { print("refusing to touch left click"); exit(1) }
    guard rec.count == 10, rec[0] == 0x01, rec[1] == id else { print("record must be 10 bytes starting with 01 \(String(format: "%02x", id))"); exit(1) }
    print("before : \(show(record(id)))")
    let ack = call(0x02, 0x0C, 0x0A, rec)
    usleep(40_000)
    let after = record(id)
    print("write  : \(ack == nil ? "NOT acknowledged" : "acknowledged")")
    print("after  : \(show(after))")
    print(after == rec ? "✔ stored and verified" : "✘ read-back differs from what was written")
    exit(after == rec ? 0 : 3)
}
func state() -> String {
    let dpi = call(0x04, 0x85, 0x07, [0x00]).map { "\(Int($0[1]) << 8 | Int($0[2])) DPI" } ?? "DPI ?"
    let stage = call(0x04, 0x86, 0x26, [0x01]).map { "stage \($0[1])/\($0[2])" } ?? "stage ?"
    let profile = call(0x05, 0x84, 0x01, []).map { "profile \($0[0])" } ?? "profile ?"
    return "\(dpi), \(stage), \(profile)"
}

switch a.count > 2 ? a[2] : "" {
case "ringtest":
    print("before : \(state())")
    let p = Process(); p.executableURL = URL(fileURLWithPath: "/usr/bin/say"); p.arguments = ["-v", "Flo (French (France))", "clic annulaire, une fois"]
    try? p.run(); p.waitUntilExit()
    sleep(4)
    print("after  : \(state())")
case "get": print(show(record(hex(a[3]))))
case "set": write(hex(a[3]), a[4...].map(hex))
case "restore":
    let id = hex(a[4])
    guard let data = FileManager.default.contents(atPath: a[3]),
          let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
          let maps = json["mappings"] as? [[String: Any]],
          let entry = maps.first(where: { ($0["id"] as? Int) == Int(id) }), let rec = entry["record"] as? [Int] else {
        print("id not found in backup"); exit(1)
    }
    var record = rec.map { UInt8($0) }
    record[2] = 0
    write(id, record)
default: print("usage: nagactl <pid> ringtest | get <id> | set <id> <10 bytes> | restore <backup.json> <id>")
}
