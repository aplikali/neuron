//! Razer devices. Control goes through 90-byte HID feature reports (no report ID) on the
//! interface whose max feature report size is 90.

pub mod analog;
pub mod mapping;
pub mod report;

pub const VENDOR_ID: u16 = 0x1532;

/// Product IDs seen on the user's hardware (2026-11-28).
pub mod pid {
    pub const BASILISK_V3_PRO_WIRELESS: u16 = 0x00AB;
    pub const NAGA_V3_PRO: u16 = 0x00E8;
    pub const TARTARUS_V2_PRO: u16 = 0x02EB;
}
