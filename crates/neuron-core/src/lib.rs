//! Neuron's platform-independent core.
//!
//! Nothing in this crate talks to an operating system or a device: it only turns inputs into
//! decisions, so it builds and tests the same on macOS and Windows. Keys are identified by their
//! USB HID usage (keyboard page 0x07), i.e. by physical position, and are translated to macOS key
//! codes or Windows virtual keys only at the platform edge. Media keys (playback, volume,
//! brightness) are consumer page (0x0C) usages.

pub mod device_model;
pub mod input;
pub mod key;
pub mod layer_engine;
pub mod media;
pub mod profile;
pub mod script;
pub mod shortcut;
pub mod stick;
pub mod stick_engine;

pub use device_model::{DeviceModel, InputDef, ModelProblem, Sends};
pub use input::{Cardinal, DeviceId, Diagonal, InputId, Signal};
pub use key::Key;
pub use layer_engine::{LayerEngine, Output, Reaction};
pub use media::MediaKey;
pub use profile::{
    Action, DeviceCommand, DpiStep, Layer, LayerId, LayerMode, LocalStick, Profile, StickSetting, TartarusAction,
    WheelMode,
};
pub use script::{ScriptCall, ScriptRunner, combo_name};
pub use shortcut::{Modifiers, ProfileId, Shortcut, ShortcutProblem, Shortcuts, Trigger};
pub use stick::{Direction, StickMapper, StickMapperConfig};
pub use stick_engine::{GamepadState, KeySink, StickEngine, StickKeyBinding, StickSide};
