//! Onboard button mappings (class 0x02: read 0x8C, write 0x0C), as found on the Naga V3 Pro
//! firmware 1.01 and the Basilisk V3 Pro.
//!
//! A record is 10 bytes: `[profile, button, mode, action type, data size, data…]`. Writes take
//! effect immediately and persist; always read back to verify. Never write the left click.
//!
//! The mode byte is not the same in a read and in a write. A read asks for a layer in its third
//! argument (0 normal, 1 Hypershift), but the record it returns holds a property of the button
//! there, the same in both layers: 01 for the Basilisk's tilts, wheel and trigger, 00 for its top
//! buttons (read 2026-12-07). A write takes the layer there (0 normal, 1 Hypershift, as rz3
//! documents for the Basilisk V3 Pro 35K), so a record read is written back with a mode of 0.

use neuron_core::{Key, Signal};

pub const RECORD_LEN: usize = 10;

/// Naga V3 Pro button ids (confirmed on the user's mouse, 2026-11-28).
pub mod naga_v3_pro {
    pub const LEFT_CLICK: u8 = 0x01;
    pub const RIGHT_CLICK: u8 = 0x02;
    pub const WHEEL_CLICK: u8 = 0x03;
    pub const WHEEL_UP: u8 = 0x09;
    pub const WHEEL_DOWN: u8 = 0x0A;
    pub const DPI_UP: u8 = 0x0B;
    pub const DPI_DOWN: u8 = 0x0C;
    pub const PROFILE: u8 = 0x0E;
    pub const TILT_LEFT: u8 = 0x34;
    pub const TILT_RIGHT: u8 = 0x35;
    /// The ring-finger button, right of the right click. Factory: unassigned.
    pub const RING_FINGER: u8 = 0x39;
    /// Side buttons 1…12 are `SIDE_1 + n - 1`.
    pub const SIDE_1: u8 = 0x40;
    /// The button below the wheel. Factory: scroll-mode toggle.
    pub const BELOW_WHEEL: u8 = 0x6A;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Disabled,
    MouseButton(u8),
    /// `modifiers` is the HID modifier bitmask (0x01 ctrl, 0x02 shift, 0x04 alt, 0x08 gui…).
    Key {
        modifiers: u8,
        key: Key,
    },
    DpiUp,
    DpiDown,
    Profile(u8),
    /// Factory "unassigned" on some buttons.
    FirmwareDefault(u8),
    /// Repeating horizontal scroll: direction 0x68 left / 0x69 right, interval.
    TiltScroll {
        direction: u8,
        interval: u8,
    },
    ScrollModeToggle,
    /// A media key: its usage on the HID consumer page (0xE2 mute, 0xCD play/pause…).
    Media(u16),
    Unknown {
        kind: u8,
        data: Vec<u8>,
    },
}

impl Action {
    /// The action that makes a button send `signal`, if a button can send it.
    pub fn sending(signal: Signal) -> Option<Action> {
        match signal {
            Signal::Key(key) if key.usage() <= 0xFF && !key.is_modifier() => Some(Action::Key { modifiers: 0, key }),
            Signal::Button(button) => Some(Action::MouseButton(button)),
            _ => None,
        }
    }

    /// What a button with this action does, for the app: the signal it sends (`key:f18`,
    /// `button:4`), or what the device does itself (`scroll_left`, `scroll_mode`, `dpi_up`…).
    pub fn describe(&self) -> String {
        match self {
            Action::Key { modifiers: 0, key } => Signal::Key(*key).to_string(),
            Action::Key { .. } => "combination".into(),
            Action::MouseButton(button) => Signal::Button(*button).to_string(),
            Action::Disabled => "disabled".into(),
            Action::DpiUp => "dpi_up".into(),
            Action::DpiDown => "dpi_down".into(),
            Action::Profile(_) => "profile".into(),
            Action::FirmwareDefault(_) => "firmware".into(),
            Action::TiltScroll { direction: 0x68, .. } => "scroll_left".into(),
            Action::TiltScroll { direction: 0x69, .. } => "scroll_right".into(),
            Action::TiltScroll { .. } => "scroll".into(),
            Action::ScrollModeToggle => "scroll_mode".into(),
            Action::Media(usage) => match usage {
                0xE2 => "mute",
                0xCD => "play_pause",
                0xE9 => "volume_up",
                0xEA => "volume_down",
                0xB5 => "next_track",
                0xB6 => "previous_track",
                _ => "media",
            }
            .into(),
            Action::Unknown { .. } => "unknown".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ButtonRecord {
    pub profile: u8,
    pub button: u8,
    pub mode: u8,
    pub action: Action,
}

impl ButtonRecord {
    pub fn new(profile: u8, button: u8, action: Action) -> Self {
        Self { profile, button, mode: 0, action }
    }

    pub fn from_bytes(b: &[u8; RECORD_LEN]) -> Self {
        let data = &b[5..];
        let action = match b[3] {
            0x00 => Action::Disabled,
            0x01 => Action::MouseButton(data[0]),
            0x02 => Action::Key { modifiers: data[0], key: Key(u16::from(data[1])) },
            0x06 if data[0] == 0x01 => Action::DpiUp,
            0x06 if data[0] == 0x02 => Action::DpiDown,
            0x07 => Action::Profile(data[0]),
            0x0A => Action::Media(u16::from_be_bytes([data[0], data[1]])),
            0x0C => Action::FirmwareDefault(data[0]),
            0x0E => Action::TiltScroll { direction: data[0], interval: data[2] },
            0x12 => Action::ScrollModeToggle,
            kind => Action::Unknown { kind, data: data[..usize::from(b[4]).min(data.len())].to_vec() },
        };
        Self { profile: b[0], button: b[1], mode: b[2], action }
    }

    pub fn to_bytes(&self) -> [u8; RECORD_LEN] {
        let (kind, data): (u8, Vec<u8>) = match &self.action {
            Action::Disabled => (0x00, vec![]),
            Action::MouseButton(n) => (0x01, vec![*n]),
            Action::Key { modifiers, key } => (0x02, vec![*modifiers, key.usage() as u8]),
            Action::DpiUp => (0x06, vec![0x01]),
            Action::DpiDown => (0x06, vec![0x02]),
            Action::Profile(p) => (0x07, vec![*p]),
            Action::FirmwareDefault(x) => (0x0C, vec![*x]),
            Action::TiltScroll { direction, interval } => (0x0E, vec![*direction, 0x00, *interval]),
            Action::ScrollModeToggle => (0x12, vec![0x01]),
            Action::Media(usage) => (0x0A, usage.to_be_bytes().to_vec()),
            Action::Unknown { kind, data } => (*kind, data.clone()),
        };
        // The "size" byte is not always the payload length: the Naga stores 2 for keys and 1 for
        // every other action seen, including the 3-byte tilt payload and disabled buttons.
        let size = match &self.action {
            Action::Key { .. } | Action::Media(_) => 2,
            Action::Unknown { data, .. } => data.len().max(1) as u8,
            _ => 1,
        };
        let mut b = [0u8; RECORD_LEN];
        b[0] = self.profile;
        b[1] = self.button;
        b[2] = self.mode;
        b[3] = kind;
        b[4] = size;
        b[5..5 + data.len()].copy_from_slice(&data);
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(s: &str) -> [u8; RECORD_LEN] {
        let v: Vec<u8> = s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect();
        v.try_into().unwrap()
    }

    /// Every record read from the user's mice round-trips byte for byte.
    #[test]
    fn factory_records_round_trip() {
        for raw in [
            "01 01 00 01 01 01 00 00 00 00",
            "01 0b 01 06 01 01 00 00 00 00",
            "01 0c 01 06 01 02 00 00 00 00",
            "01 0e 00 07 01 04 00 00 00 00",
            "01 34 00 0e 01 68 00 14 00 00",
            "01 39 01 0c 01 01 00 00 00 00",
            "01 40 00 02 02 00 1e 00 00 00",
            "01 6a 01 12 01 01 00 00 00 00",
            // The Basilisk's top buttons, set to media keys (mute, play/pause).
            "01 60 00 0a 02 00 e2 00 00 00",
            "01 6a 00 0a 02 00 cd 00 00 00",
        ] {
            let bytes = rec(raw);
            assert_eq!(ButtonRecord::from_bytes(&bytes).to_bytes(), bytes, "{raw}");
        }
    }

    #[test]
    fn decodes_known_actions() {
        assert_eq!(ButtonRecord::from_bytes(&rec("01 6a 01 12 01 01 00 00 00 00")).action, Action::ScrollModeToggle);
        let mute = ButtonRecord::from_bytes(&rec("01 60 00 0a 02 00 e2 00 00 00")).action;
        assert_eq!((mute.clone(), mute.describe()), (Action::Media(0xE2), "mute".to_string()));
        assert_eq!(
            ButtonRecord::from_bytes(&rec("01 40 00 02 02 00 1e 00 00 00")).action,
            Action::Key { modifiers: 0, key: Key::from_name("1").unwrap() }
        );
    }

    /// The exact records written to the user's Naga on 2026-11-28 (verified by read-back).
    #[test]
    fn neutral_key_records_match_what_was_written() {
        let below = ButtonRecord::new(1, naga_v3_pro::BELOW_WHEEL, Action::Key { modifiers: 0, key: Key::F18 });
        assert_eq!(below.to_bytes(), rec("01 6a 00 02 02 00 6d 00 00 00"));
        let ring = ButtonRecord::new(1, naga_v3_pro::RING_FINGER, Action::Key { modifiers: 0, key: Key::F19 });
        assert_eq!(ring.to_bytes(), rec("01 39 00 02 02 00 6e 00 00 00"));
    }

    #[test]
    fn actions_say_what_a_button_sends() {
        let f13 = Signal::Key(Key::from_name("f13").unwrap());
        let tilt = ButtonRecord::new(1, naga_v3_pro::TILT_LEFT, Action::sending(f13).unwrap());
        assert_eq!(tilt.to_bytes(), rec("01 34 00 02 02 00 68 00 00 00"));
        assert_eq!(tilt.action.describe(), "key:f13");
        assert_eq!(Action::sending(Signal::Button(4)), Some(Action::MouseButton(4)));
        assert_eq!(Action::sending(Signal::Key(Key::LEFT_ALT)), None);
        // The Basilisk's factory tilts, whose size byte differs from the Naga's.
        let basilisk = ButtonRecord::from_bytes(&rec("01 34 01 0e 03 68 00 14 00 00"));
        assert_eq!(basilisk.action.describe(), "scroll_left");
        assert_eq!(ButtonRecord::from_bytes(&rec("01 6a 01 12 01 01 00 00 00 00")).action.describe(), "scroll_mode");
    }
}
