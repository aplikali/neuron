//! Input routing: intercepts the keys and buttons of every device, works out which device and
//! which input each event comes from, and replaces it with what the active profile says (see
//! `docs/layers.md`).
//!
//! - `keycode`: macOS key codes and the HID usages they stand for.
//! - `router`: the decisions, free of OS calls.
//! - `macos`: the event tap, device attribution and event posting.
//! - `caps_lock`: Caps Lock, which macOS handles before any app.

pub mod keycode;
mod router;

#[cfg(target_os = "macos")]
mod caps_lock;
#[cfg(target_os = "macos")]
mod macos;

pub use router::Trace;

#[cfg(target_os = "macos")]
pub use caps_lock::restore_caps_lock;
#[cfg(target_os = "macos")]
pub use macos::{
    DpadDirections, Hooks, InputError, InputService, Observer, Requests, StickActivity, accessibility_granted,
    input_monitoring_granted, secure_input_enabled,
};
