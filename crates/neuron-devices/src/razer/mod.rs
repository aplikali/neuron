//! Razer devices. Control goes through 90-byte HID feature reports (no report ID) on the
//! interface whose max feature report size is 90.

pub mod analog;
pub mod ble;
pub mod brightness;
pub mod mapping;
pub mod mouse;
pub mod presets;
pub mod report;
pub mod tartarus;

pub const VENDOR_ID: u16 = 0x1532;

/// The vendor id a Razer device gives over Bluetooth, where it takes no control reports: the
/// Basilisk V3 Pro's feature reports hold 1 byte there (2026-12-11). Another maker's USB devices
/// have this id too, so a device is Razer's by its manufacturer name as well.
pub const BLUETOOTH_VENDOR_ID: u16 = 0x068E;

/// Product IDs seen on the user's hardware (2026-11-28). A wireless mouse has another one on its
/// cable: the Basilisk V3 Pro's, seen on 2026-12-11.
pub mod pid {
    pub const BASILISK_V3_PRO_WIRED: u16 = 0x00AA;
    pub const BASILISK_V3_PRO_WIRELESS: u16 = 0x00AB;
    /// Over Bluetooth, with `BLUETOOTH_VENDOR_ID`.
    pub const BASILISK_V3_PRO_BLUETOOTH: u16 = 0x00AC;
    pub const NAGA_V3_PRO: u16 = 0x00E8;
    pub const TARTARUS_PRO: u16 = 0x0244;
    pub const TARTARUS_V2_PRO: u16 = 0x02EB;
}

/// Whether the device's profiles hold keys as a keyboard's (`02/8D`, `02/12`, `02/0D`), not buttons
/// as a mouse's: the Tartarus V2 Pro (2026-12-10).
pub fn holds_keys(product_id: u16) -> bool {
    product_id == pid::TARTARUS_V2_PRO
}

/// The USB interface that answers the control reports, on the devices where it was measured
/// (2026-12-07, macOS). The other interfaces echo the request back without answering: asking one
/// costs 300 ms, or 5 s when its reads time out (keyboard interfaces, the Tartarus V2 Pro's 64-byte
/// vendor one), and one of the Naga receiver's sometimes hands over a reply meant for interface 3.
pub fn control_interface(product_id: u16) -> Option<i32> {
    match product_id {
        // The mouse interface; on the cable, interfaces 1 and 2 answer as well (2026-12-11).
        pid::BASILISK_V3_PRO_WIRELESS | pid::BASILISK_V3_PRO_WIRED => Some(0),
        pid::NAGA_V3_PRO => Some(3),     // generic desktop usage 3
        pid::TARTARUS_PRO => Some(2),    // the mouse interface
        pid::TARTARUS_V2_PRO => Some(3), // a consumer-control collection
        _ => None,
    }
}
