//! Device transports and the device scan used by the app.
//!
//! - `razer`: Razer control channel (90-byte HID feature reports) through `hidapi`, opened in
//!   shared mode so macOS does not require root and other apps keep working.
//! - `defy`: Dygma Focus protocol over the keyboard's serial port.
//! - `bluetooth`: Razer devices over Bluetooth, through their vendor GATT service.
//! - `scan`: one snapshot of every supported device (battery, DPI, firmware…).
//! - `onboard`: the profiles in a Razer device's memory, and the records of its buttons.
//! - `razer_buttons`: a Razer device's profiles as the device page edits them.
//! - `defy_layer`: the Dygma Defy's layers, as the device page edits and switches them.
//! - `dpi`: a mouse's DPI, for the `dpi`, `dpi_stage` and `dpi_hold` commands of `device` actions.
//! - `service`: the single long-lived thread every HID call must go through.
//! - `registry`: what macOS says of a device, as where it is plugged in.
//! - `units`: which physical unit each device is, by its serial number.
//! - `input`: input routing, from intercepted events through the layer engine to posted events.
//! - `config`: the configuration folder (profiles, settings, shortcuts, scripts, backups).

#[cfg(target_os = "macos")]
mod bluetooth;
pub mod config;
pub mod defy;
mod defy_layer;
mod dpi;
mod dpi_presets;
mod mouse_settings;
pub use mouse_settings::MouseEdit;
mod mouse_brightness;
pub use mouse_brightness::live::{LightingEdit, LightingFrame, LiveTarget, ZoneEdit, ZoneLight};
pub use mouse_brightness::{LightingRead, LightingTarget, MouseLighting};
mod polling;
pub use dpi_presets::{MouseSnapshot, PresetBackup, PresetTarget};
pub use polling::PollingTarget;
pub mod input;
pub mod onboard;
pub mod razer;
mod razer_ble;
mod razer_buttons;
#[cfg(target_os = "macos")]
mod registry;
pub mod scan;
pub mod service;
mod tartarus_light;
pub use tartarus_light::{PadEdit, PadFrame, PadLight, PadTarget};
mod tartarus_key;
pub use tartarus_key::TartarusKey;
mod tartarus_stick;
pub mod units;

pub use defy_layer::{KeyChange, KeymapStatus, is_dygma};
pub use dpi::DpiChange;
pub use onboard::{OnboardStatus, SetupItem};
pub use razer_buttons::{ButtonActions, ButtonChange, ProfileButtons};
pub use scan::{DeviceKind, DeviceStatus};
pub use service::DeviceService;
pub use units::Units;
mod via;
pub use via::ViaSnapshot;
