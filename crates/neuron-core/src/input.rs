//! What a binding is attached to: one physical input of one device.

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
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

/// One physical input of a device: something that can be pressed and released.
///
/// Its text form (`"key:f19"`, `"button:4"`, `"wheel:up"`, `"stick:left"`) is what profiles store.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Input {
    /// A key, identified by the HID usage the device sends for it in its neutral configuration.
    Key(Key),
    /// A mouse button, HID numbering: 1 left, 2 right, 3 middle, 4 back, 5 forward…
    Button(u8),
    /// One wheel notch (up, down) or tilt (left, right): pressed and released at once.
    Wheel(Cardinal),
    /// One direction of an analog stick, turned into an on/off input by the stick mapper.
    Stick(Cardinal),
}

impl fmt::Display for Input {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Input::Key(key) => match key.name() {
                Some(name) => write!(f, "key:{name}"),
                None => write!(f, "key:0x{:02x}", key.usage()),
            },
            Input::Button(button) => write!(f, "button:{button}"),
            Input::Wheel(c) => write!(f, "wheel:{}", c.name()),
            Input::Stick(c) => write!(f, "stick:{}", c.name()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseInputError(pub String);

impl fmt::Display for ParseInputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid input '{}'", self.0)
    }
}

impl std::error::Error for ParseInputError {}

impl FromStr for Input {
    type Err = ParseInputError;

    fn from_str(s: &str) -> Result<Input, ParseInputError> {
        let error = || ParseInputError(s.to_string());
        let (kind, value) = s.split_once(':').ok_or_else(error)?;
        match kind {
            "key" => Key::from_name(value).map(Input::Key),
            "button" => value.parse().ok().filter(|b| *b > 0).map(Input::Button),
            "wheel" => Cardinal::from_name(value).map(Input::Wheel),
            "stick" => Cardinal::from_name(value).map(Input::Stick),
            _ => None,
        }
        .ok_or_else(error)
    }
}

impl Serialize for Input {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Input {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_form_round_trips() {
        for text in ["key:f19", "key:w", "key:0x99", "button:4", "wheel:up", "wheel:right", "stick:left"] {
            let input: Input = text.parse().unwrap();
            assert_eq!(input.to_string(), text);
        }
        assert_eq!("key:F19".parse::<Input>(), Ok(Input::Key(Key::F19)));
        assert_eq!("key:option".parse::<Input>().unwrap().to_string(), "key:left_alt");
    }

    #[test]
    fn rejects_malformed_inputs() {
        for text in ["", "f19", "key:nope", "button:0", "button:x", "wheel:north", "pedal:1"] {
            assert!(text.parse::<Input>().is_err(), "{text}");
        }
    }

    #[test]
    fn serde_uses_the_text_form() {
        assert_eq!(serde_json::to_string(&Input::Button(4)).unwrap(), "\"button:4\"");
        assert_eq!(serde_json::from_str::<Input>("\"stick:up\"").unwrap(), Input::Stick(Cardinal::Up));
        assert!(serde_json::from_str::<Input>("\"stick:north\"").is_err());
    }
}
