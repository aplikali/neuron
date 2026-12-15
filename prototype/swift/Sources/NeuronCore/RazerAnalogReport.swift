/// Razer "analog" HID input report, as sent by the Tartarus V2 Pro on its composite keyboard
/// interface (report ID 0x0B). XInput can carry the click at the same time.
///
/// Payload: up to 15 triples `(elementID, value high byte, value low byte)` — value is a big-endian
/// Int16 — terminated by a zero element ID. Elements absent from a report are at rest (0);
/// an all-zero payload means everything is at rest. Observed stick elements: 0xFB and 0xFC.
public enum RazerAnalogReport {
    public static let reportID: UInt8 = 0x0B
    public static let stickAxisA: UInt8 = 0xFB
    public static let stickAxisB: UInt8 = 0xFC

    /// `bytes` may start with the report ID byte (as IOHID delivers it) or directly with the payload.
    public static func parse(_ bytes: [UInt8]) -> [UInt8: Int16] {
        var payload = bytes[...]
        if payload.first == reportID { payload = payload.dropFirst() }
        var elements: [UInt8: Int16] = [:]
        var i = payload.startIndex
        while i + 2 < payload.endIndex {
            let id = payload[i]
            if id == 0 { break }
            elements[id] = Int16(bitPattern: UInt16(payload[i + 1]) << 8 | UInt16(payload[i + 2]))
            i += 3
        }
        return elements
    }
}
