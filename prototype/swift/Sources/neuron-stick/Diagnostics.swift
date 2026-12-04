import AppKit
import CoreGraphics
import IOKit

/// Helpers for `--stats`: who is in front, and who holds Secure Event Input
/// (which stops keyboard-class HID reports from reaching other processes).
enum Diagnostics {
    /// PID of the process holding Secure Event Input, read from the console session in the IORegistry.
    static func secureInputPID() -> pid_t? {
        let root = IORegistryGetRootEntry(kIOMainPortDefault)
        defer { IOObjectRelease(root) }
        guard let property = IORegistryEntryCreateCFProperty(root, "IOConsoleUsers" as CFString, kCFAllocatorDefault, 0),
              let users = property.takeRetainedValue() as? [[String: Any]] else { return nil }
        for user in users {
            if let pid = user["kCGSSessionSecureInputPID"] as? NSNumber, pid.int32Value > 0 { return pid.int32Value }
        }
        return nil
    }

    static func appName(pid: pid_t) -> String {
        NSRunningApplication(processIdentifier: pid)?.localizedName ?? "pid \(pid)"
    }

    /// Owner of the frontmost normal window. Works without a run loop and without any permission.
    static func frontmostAppName() -> String {
        guard let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID)
                as? [[String: Any]],
              let front = windows.first(where: { ($0[kCGWindowLayer as String] as? Int) == 0 }) else { return "?" }
        return front[kCGWindowOwnerName as String] as? String ?? "?"
    }
}
