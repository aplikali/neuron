import Foundation
import IOKit.hid
import NeuronCore

/// Reads Razer analog report #11 from the Tartarus V2 Pro's composite keyboard interface.
/// Opening a keyboard-class HID interface requires the Input Monitoring permission.
final class RazerHIDReader: @unchecked Sendable {
    private let manager: IOHIDManager
    private let queue = DispatchQueue(label: "neuron.razer-hid")
    private var devices: [IOHIDDevice] = []
    private var handler: (([UInt8: Int16]) -> Void)?
    private var otherReports: ((UInt32, [UInt8]) -> Void)?

    init(vendorID: UInt16, productID: UInt16) {
        manager = IOHIDManagerCreate(kCFAllocatorDefault, IOOptionBits(kIOHIDOptionsTypeNone))
        IOHIDManagerSetDeviceMatching(manager, [
            kIOHIDVendorIDKey: Int(vendorID), kIOHIDProductIDKey: Int(productID),
            kIOHIDPrimaryUsagePageKey: 0x01, kIOHIDPrimaryUsageKey: 0x06,
        ] as CFDictionary)
    }

    /// Opens every candidate interface; returns how many opened and why the others failed.
    /// `otherReports` (optional) receives every non-#11 input report, raw, for tracing.
    func start(handler: @escaping ([UInt8: Int16]) -> Void,
               otherReports: ((UInt32, [UInt8]) -> Void)? = nil) -> (opened: Int, errors: [String]) {
        self.handler = handler
        self.otherReports = otherReports
        let candidates = (IOHIDManagerCopyDevices(manager) as? Set<IOHIDDevice>) ?? []
        var errors: [String] = []
        for device in candidates {
            let maxIn = (IOHIDDeviceGetProperty(device, kIOHIDMaxInputReportSizeKey as CFString) as? NSNumber)?.intValue ?? 0
            guard maxIn >= 16 else { continue }  // the 8-byte boot keyboard never carries report #11
            let result = IOHIDDeviceOpen(device, IOOptionBits(kIOHIDOptionsTypeNone))
            guard result == kIOReturnSuccess else {
                errors.append(result == kIOReturnNotPermitted
                    ? "Input Monitoring permission missing" : String(format: "open failed 0x%08x", result))
                continue
            }
            let buffer = UnsafeMutablePointer<UInt8>.allocate(capacity: maxIn)
            IOHIDDeviceRegisterInputReportCallback(device, buffer, maxIn, { context, _, _, _, reportID, report, length in
                guard let context else { return }
                let reader = Unmanaged<RazerHIDReader>.fromOpaque(context).takeUnretainedValue()
                let bytes = Array(UnsafeBufferPointer(start: report, count: length))
                if reportID == UInt32(RazerAnalogReport.reportID) {
                    reader.handler?(RazerAnalogReport.parse(bytes))
                } else {
                    reader.otherReports?(reportID, bytes)
                }
            }, Unmanaged.passUnretained(self).toOpaque())
            IOHIDDeviceSetDispatchQueue(device, queue)
            IOHIDDeviceSetCancelHandler(device) { buffer.deallocate() }
            IOHIDDeviceActivate(device)
            devices.append(device)
        }
        if candidates.isEmpty { errors.append("no keyboard interface found") }
        return (devices.count, errors)
    }

    func stop() {
        for device in devices {
            IOHIDDeviceCancel(device)
            IOHIDDeviceClose(device, IOOptionBits(kIOHIDOptionsTypeNone))
        }
        devices.removeAll()
    }
}
