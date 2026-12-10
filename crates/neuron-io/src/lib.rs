//! Device transports and the device scan used by the app.
//!
//! - `razer`: Razer control channel (90-byte HID feature reports) through `hidapi`, opened in
//!   shared mode so macOS does not require root and other apps keep working.
//! - `defy`: Dygma Focus protocol over the keyboard's serial port.
//! - `scan`: one snapshot of every supported device (battery, DPI, firmware…).
//! - `onboard`: Neuron's own profile in the memory of a device whose model sets buttons there.
//! - `defy_layer`: Neuron's own layer on the Dygma Defy.
//! - `dpi`: a mouse's DPI, for the `dpi` and `dpi_hold` commands of `device` actions.
//! - `service`: the single long-lived thread every HID call must go through.
//! - `input`: input routing, from intercepted events through the layer engine to posted events.
//! - `config`: the configuration folder (profiles, settings, Neuron's profile on each device).

pub mod config;
pub mod defy;
mod defy_layer;
mod dpi;
pub mod input;
pub mod onboard;
pub mod razer;
mod razer_buttons;
pub mod scan;
pub mod service;

pub use defy_layer::{KeyChange, KeymapStatus, is_dygma};
pub use onboard::{OnboardStatus, SetupItem};
pub use razer_buttons::{ButtonActions, ButtonChange, ProfileButtons};
pub use scan::{DeviceKind, DeviceStatus};
pub use service::DeviceService;
