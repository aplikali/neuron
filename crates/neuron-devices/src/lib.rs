//! Device protocols, as pure encode/decode logic. Transports (HID feature reports, serial ports)
//! live elsewhere so everything here is testable without hardware.

pub mod defy;
pub mod models;
pub mod razer;
pub mod via;
