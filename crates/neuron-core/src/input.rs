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

/// Profile binding key. Studio stores the emitted signal (`key:f13`, `button:4`).
/// Legacy profiles may also contain physical model IDs such as `ring_click`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct InputId(pub String);

impl From<&str> for InputId {
    fn from(id: &str) -> InputId {
        InputId(id.to_string())
    }
}

/// The canonical profile key for an emitted signal.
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

/// An optional stick binding. Wheel directions stay cardinal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Diagonal {
    UpLeft,
    UpRight,
    DownLeft,
    DownRight,
}

impl Diagonal {
    pub const ALL: [Self; 4] = [Self::UpLeft, Self::UpRight, Self::DownLeft, Self::DownRight];

    pub fn axes(self) -> [Cardinal; 2] {
        use Cardinal::*;
        match self {
            Self::UpLeft => [Up, Left],
            Self::UpRight => [Up, Right],
            Self::DownLeft => [Down, Left],
            Self::DownRight => [Down, Right],
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::UpLeft => "up_left",
            Self::UpRight => "up_right",
            Self::DownLeft => "down_left",
            Self::DownRight => "down_right",
        }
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
    StickDiagonal(Diagonal),
    /// Thumbstick press, when reported by the controller.
    StickClick,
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
            Signal::StickClick => f.write_str("stick:click"),
            Signal::Stick(c) => write!(f, "stick:{}", c.name()),
            Signal::StickDiagonal(d) => write!(f, "stick:{}", d.name()),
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
            "stick" if value == "click" => Some(Signal::StickClick),
            "stick" => Cardinal::from_name(value)
                .map(Signal::Stick)
                .or_else(|| Diagonal::ALL.into_iter().find(|d| d.name() == value).map(Signal::StickDiagonal)),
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
        for d in Diagonal::ALL {
            let signal = Signal::StickDiagonal(d);
            assert_eq!(signal.to_string().parse(), Ok(signal));
        }
        assert!("wheel:up_right".parse::<Signal>().is_err());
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
    }

    #[test]
    fn inputs_of_devices_without_a_model_are_named_after_their_signal() {
        assert_eq!(InputId::from(Signal::Key(Key::A)), InputId::from("key:a"));
        assert_eq!(InputId::from(Signal::Button(4)), InputId::from("button:4"));
    }
}
