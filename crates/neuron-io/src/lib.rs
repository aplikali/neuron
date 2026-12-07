//! Device transports and the device scan used by the app.
//!
//! - `razer`: Razer control channel (90-byte HID feature reports) through `hidapi`, opened in
//!   shared mode so macOS does not require root and other apps keep working.
//! - `defy`: Dygma Focus protocol over the keyboard's serial port.
//! - `scan`: one snapshot of every supported device (battery, DPI, firmware…).
//! - `onboard`: the buttons a device's neutral configuration sets on the device itself.
//! - `service`: the single long-lived thread every HID call must go through.
//! - `input`: input routing, from intercepted events through the layer engine to posted events.
//! - `config`: the configuration folder (profiles, settings, button backups).

pub mod config;
pub mod defy;
pub mod input;
pub mod onboard;
pub mod razer;
pub mod scan;
pub mod service;

pub use onboard::SetupItem;
pub use scan::{DeviceKind, DeviceStatus};
pub use service::DeviceService;
