//! Neuron's platform-independent core.
//!
//! Nothing in this crate talks to an operating system or a device: it only turns inputs into
//! decisions, so it builds and tests the same on macOS and Windows. Keys are identified by their
//! USB HID usage (keyboard page 0x07), i.e. by physical position, and are translated to macOS key
//! codes or Windows virtual keys only at the platform edge.

pub mod key;
pub mod stick;
pub mod stick_engine;

pub use key::Key;
pub use stick::{Direction, StickMapper, StickMapperConfig};
pub use stick_engine::{GamepadState, KeySink, StickEngine, StickKeyBinding, StickSide};
