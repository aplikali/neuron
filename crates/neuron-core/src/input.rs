//! Devices, their physical inputs, and the signals those inputs send.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::Key;

/// Stable identifier of a device, chosen by the I/O layer (for instance `"1532:00e8"`, the USB
/// vendor and product ids). Free-form, so a serial number can be appended later to tell two
/// identical devices apart.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DeviceId(pub String);

impl DeviceId {
    pub fn new(id: impl Into<String>) -> DeviceId {
        DeviceId(id.into())
    }
}

impl From<&str> for DeviceId {
    fn from(id: &str) -> DeviceId {
        DeviceId(id.to_string())
    }
}

impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A physical input of a device: a key, a button, a wheel notch, a stick direction.
///
/// Identified by the id its device model gives it (`"ring_click"`, `"r2c4"`), so profiles do not
/// depend on what the input sends. A device without a model identifies its inputs by the text form
/// of the signal they send (`"key:a"`, `"button:4"`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct InputId(pub String);

/// An id in the text form of a signal is read in its canonical form, the one routing looks up: a key
/// saved by its usage before it had a name (`key:0x5f`) is the input that sends it (`key:num_7`).
impl<'de> Deserialize<'de> for InputId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let id = String::deserialize(deserializer)?;
        Ok(id.parse::<Signal>().map_or(InputId(id), InputId::from))
    }
}

impl From<&str> for InputId {
    fn from(id: &str) -> InputId {
        InputId(id.to_string())
    }
}

/// The input of a device without a model that sends `signal`.
impl From<Signal> for InputId {
    fn from(signal: Signal) -> InputId {
        InputId(signal.to_string())
    }
}

impl fmt::Display for InputId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cardinal {
    Up,
    Down,
    Left,
    Right,
}

impl Cardinal {
    pub const ALL: [Cardinal; 4] = [Cardinal::Up, Cardinal::Down, Cardinal::Left, Cardinal::Right];

    pub fn name(self) -> &'static str {
        match self {
            Cardinal::Up => "up",
            Cardinal::Down => "down",
            Cardinal::Left => "left",
            Cardinal::Right => "right",
        }
    }

    pub fn from_name(name: &str) -> Option<Cardinal> {
        Cardinal::ALL.into_iter().find(|c| c.name() == name)
    }
}

/// What the system receives when an input is used. Device models say which input sends which
/// signal in the device's neutral configuration.
///
/// Text form: `"key:f19"`, `"button:4"`, `"wheel:up"`, `"stick:left"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Signal {
    /// A key, by HID usage: a key position, not a character.
    Key(Key),
    /// A mouse button, HID numbering: 1 left, 2 right, 3 middle, 4 back, 5 forward…
    Button(u8),
    /// One wheel notch (up, down) or tilt (left, right): pressed and released at once.
    Wheel(Cardinal),
    /// One direction of an analog stick, turned into an on/off signal by the stick mapper.
    Stick(Cardinal),
}

impl fmt::Display for Signal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Signal::Key(key) => match key.name() {
                Some(name) => write!(f, "key:{name}"),
                None => write!(f, "key:0x{:02x}", key.usage()),
            },
            Signal::Button(button) => write!(f, "button:{button}"),
            Signal::Wheel(c) => write!(f, "wheel:{}", c.name()),
            Signal::Stick(c) => write!(f, "stick:{}", c.name()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseSignalError(pub String);

impl fmt::Display for ParseSignalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid signal '{}'", self.0)
    }
}

impl std::error::Error for ParseSignalError {}

impl FromStr for Signal {
    type Err = ParseSignalError;

    fn from_str(s: &str) -> Result<Signal, ParseSignalError> {
        let error = || ParseSignalError(s.to_string());
        let (kind, value) = s.split_once(':').ok_or_else(error)?;
        match kind {
            "key" => Key::from_name(value).map(Signal::Key),
            "button" => value.parse().ok().filter(|b| *b > 0).map(Signal::Button),
            "wheel" => Cardinal::from_name(value).map(Signal::Wheel),
            "stick" => Cardinal::from_name(value).map(Signal::Stick),
            _ => None,
        }
        .ok_or_else(error)
    }
}

impl Serialize for Signal {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Signal {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signal_text_form_round_trips() {
        for text in ["key:f19", "key:w", "key:0x99", "button:4", "wheel:up", "wheel:right", "stick:left"] {
            let signal: Signal = text.parse().unwrap();
            assert_eq!(signal.to_string(), text);
        }
        assert_eq!("key:F19".parse::<Signal>(), Ok(Signal::Key(Key::F19)));
        assert_eq!("key:option".parse::<Signal>().unwrap().to_string(), "key:left_alt");
    }

    #[test]
    fn rejects_malformed_signals() {
        for text in ["", "f19", "key:nope", "button:0", "button:x", "wheel:north", "pedal:1"] {
            assert!(text.parse::<Signal>().is_err(), "{text}");
        }
    }

    #[test]
    fn serde_uses_the_text_form() {
        assert_eq!(serde_json::to_string(&Signal::Button(4)).unwrap(), "\"button:4\"");
        assert_eq!(serde_json::from_str::<Signal>("\"stick:up\"").unwrap(), Signal::Stick(Cardinal::Up));
        assert!(serde_json::from_str::<Signal>("\"stick:north\"").is_err());
        assert_eq!(serde_json::to_string(&InputId::from("ring_click")).unwrap(), "\"ring_click\"");
        let read = |id: &str| serde_json::from_str::<InputId>(&format!("\"{id}\"")).unwrap();
        assert_eq!(read("ring_click"), InputId::from("ring_click"));
        // The keypad's 7, saved by its usage before it had a name.
        assert_eq!(read("key:0x5f"), InputId::from("key:num_7"));
    }

    #[test]
    fn inputs_of_devices_without_a_model_are_named_after_their_signal() {
        assert_eq!(InputId::from(Signal::Key(Key::A)), InputId::from("key:a"));
        assert_eq!(InputId::from(Signal::Button(4)), InputId::from("button:4"));
    }
}
