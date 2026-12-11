//! Onboard button mappings (class 0x02: read 0x8C, write 0x0C), as found on the Naga V3 Pro
//! firmware 1.01 and the Basilisk V3 Pro.
//!
//! A record is 10 bytes: `[profile, button, mode, action type, data size, data…]`. Writes take
//! effect immediately and persist; always read back to verify. The left click is written only when
//! the user saves that change in the device page, which warns that the mouse would no longer click.
//!
//! The mode byte is not the same in a read and in a write. A read asks for a layer in its third
//! argument (0 normal, 1 Hypershift), but the record it returns holds a property of the button
//! there, the same in both layers: 01 for the Basilisk's tilts, wheel and trigger, 00 for its top
//! buttons (read 2026-12-07). A write takes the layer there (0 normal, 1 Hypershift, as rz3
//! documents for the Basilisk V3 Pro 35K), so a record read is written back with a mode of 0.

use neuron_core::{Cardinal, Key, MediaKey, Signal};
use serde::{Deserialize, Serialize};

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
    /// The ring-finger button, right of the right click. Factory: Hypershift.
    pub const RING_FINGER: u8 = 0x39;
    /// Side buttons 1…12 are `SIDE_1 + n - 1`.
    pub const SIDE_1: u8 = 0x40;
    /// The button below the wheel. Factory: scroll-mode toggle.
    pub const BELOW_WHEEL: u8 = 0x6A;
}

/// What a button does, as the device holds it (rz3's PROTOCOL.md, section 7, and records read on
/// the user's mice).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    Disabled,
    /// One of the mouse's buttons, by the device's number: 1 left, 2 right, 3 middle, 4 back,
    /// 5 forward, 9 and 10 the wheel up and down, 0x68 and 0x69 the wheel left and right.
    MouseButton {
        button: u8,
    },
    /// A key, with the HID modifiers held along with it: 0x01 left Control, 0x02 left Shift,
    /// 0x04 left Option, 0x08 left Command, and 0x10 to 0x80 the right ones.
    Key {
        modifiers: u8,
        key: Key,
    },
    Media {
        media: MediaKey,
    },
    /// A DPI stage: 1 the next one, 2 the previous one, 6 the next one, back to the first after
    /// the last (the Basilisk's DPI button).
    Dpi {
        step: u8,
    },
    /// This DPI while the button is held (the Basilisk's sensitivity clutch).
    DpiClutch {
        x: u16,
        y: u16,
    },
    /// Another profile: 3 the previous one, 4 the next one.
    Profile {
        step: u8,
    },
    /// The device's Hypershift layer while the button is held (Synapse's Hypershift): type 0x0C on a
    /// mouse, 0x11 on a keypad, which `encode` leaves to the keypad's writes.
    Hypershift,
    /// A sideways scroll repeated while held: 0x68 left, 0x69 right (the factory wheel tilts).
    SideScroll {
        direction: u8,
        interval: u8,
    },
    /// Switches the wheel between notched and free scrolling.
    ScrollMode,
    /// What Neuron does not know: kept as it is.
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
            Signal::Button(button) => Some(Action::MouseButton { button }),
            _ => None,
        }
    }

    /// The signal a button with this action sends, by which Neuron can tell the button: a key
    /// alone, a modifier alone, a mouse button or a wheel notch. None for a combination, which
    /// sends several, and for what the device does itself.
    pub fn signal(&self) -> Option<Signal> {
        match self {
            Action::Key { modifiers: 0, key } if key.usage() != 0 => Some(Signal::Key(*key)),
            Action::Key { .. } => None,
            Action::MouseButton { button } => match *button {
                naga_v3_pro::WHEEL_UP => Some(Signal::Wheel(Cardinal::Up)),
                naga_v3_pro::WHEEL_DOWN => Some(Signal::Wheel(Cardinal::Down)),
                WHEEL_LEFT => Some(Signal::Wheel(Cardinal::Left)),
                WHEEL_RIGHT => Some(Signal::Wheel(Cardinal::Right)),
                button @ 1..=8 => Some(Signal::Button(button)),
                _ => None,
            },
            _ => None,
        }
    }

    /// Every signal a button with this action sends: its own, or each key of a combination.
    pub fn signals(&self) -> Vec<Signal> {
        match self {
            Action::Key { modifiers, key } => (0..8)
                .filter(|bit| modifiers & (1 << bit) != 0)
                .map(|bit| Key(0xE0 + bit))
                .chain((key.usage() != 0).then_some(*key))
                .map(Signal::Key)
                .collect(),
            action => action.signal().into_iter().collect(),
        }
    }

    /// What a button with this action does, for the app: the signal it sends (`key:f18`,
    /// `button:4`), or what the device does itself (`scroll_left`, `scroll_mode`, `dpi_up`…).
    pub fn describe(&self) -> String {
        match self {
            Action::Key { modifiers: 0, key } => Signal::Key(*key).to_string(),
            Action::Key { .. } => "combination".into(),
            Action::MouseButton { button } => Signal::Button(*button).to_string(),
            Action::Disabled => "disabled".into(),
            Action::Dpi { step: 1 } => "dpi_up".into(),
            Action::Dpi { step: 2 } => "dpi_down".into(),
            Action::Dpi { .. } => "dpi".into(),
            Action::DpiClutch { .. } => "dpi_clutch".into(),
            Action::Profile { .. } => "profile".into(),
            Action::Hypershift => "hypershift".into(),
            Action::SideScroll { direction: 0x68, .. } => "scroll_left".into(),
            Action::SideScroll { direction: 0x69, .. } => "scroll_right".into(),
            Action::SideScroll { .. } => "scroll".into(),
            Action::ScrollMode => "scroll_mode".into(),
            Action::Media { media } => {
                serde_json::to_value(media).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default()
            }
            Action::Unknown { .. } => "unknown".into(),
        }
    }

    /// The action type and the data the device stores for it.
    fn encode(&self) -> (u8, Vec<u8>) {
        match self {
            Action::Disabled => (0x00, vec![]),
            Action::MouseButton { button } => (0x01, vec![*button]),
            // A modifier alone is held, with no key, as the device holds its own Shift keys.
            Action::Key { modifiers, key } if key.is_modifier() => (0x02, vec![modifiers | modifier_bit(*key), 0]),
            Action::Key { modifiers, key } => (0x02, vec![*modifiers, key.usage() as u8]),
            Action::Dpi { step } => (0x06, vec![*step]),
            Action::DpiClutch { x, y } => {
                let ([x1, x2], [y1, y2]) = (x.to_be_bytes(), y.to_be_bytes());
                (0x06, vec![0x05, x1, x2, y1, y2])
            }
            Action::Profile { step } => (0x07, vec![*step]),
            Action::Media { media } => (0x0A, media.usage().to_be_bytes().to_vec()),
            Action::Hypershift => (0x0C, vec![0x01]),
            Action::SideScroll { direction, interval } => (0x0E, vec![*direction, 0x00, *interval]),
            Action::ScrollMode => (0x12, vec![0x01]),
            Action::Unknown { kind, data } => (*kind, data.clone()),
        }
    }

    /// The action as the device holds it once written: a chord of modifiers alone reads back with
    /// its lowest modifier as the key.
    pub fn as_held(&self) -> Action {
        ButtonRecord::new(0, 0, self.clone()).action_as_held()
    }

    /// Whether the device can hold this action: a key it can send, a DPI it can set.
    pub fn check(&self) -> Result<(), String> {
        match self {
            Action::Key { key, .. } if key.usage() > 0xFF => Err(format!("a button cannot send {key}")),
            Action::DpiClutch { x, y } if !(100..=30_000).contains(x) || !(100..=30_000).contains(y) => {
                Err(format!("a DPI of {x} × {y}"))
            }
            Action::Unknown { data, .. } if data.len() > RECORD_LEN - 5 => Err("an action too long".into()),
            _ => Ok(()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ButtonRecord {
    pub profile: u8,
    pub button: u8,
    /// In a write, the layer: 0 normal, 1 Hypershift. In a read, a property of the button, the
    /// same on both layers (see the module's documentation).
    pub mode: u8,
    pub action: Action,
}

impl ButtonRecord {
    pub fn new(profile: u8, button: u8, action: Action) -> Self {
        Self { profile, button, mode: 0, action }
    }

    /// The record that sets `button` of `profile` on a layer, `hypershift` or the normal one.
    pub fn on_layer(profile: u8, button: u8, hypershift: bool, action: Action) -> Self {
        Self { profile, button, mode: u8::from(hypershift), action }
    }

    pub fn from_bytes(b: &[u8; RECORD_LEN]) -> Self {
        let data = &b[5..];
        let action = match b[3] {
            0x00 => Action::Disabled,
            0x01 => Action::MouseButton { button: data[0] },
            // Modifiers with no key: the lowest one is the key, held with the others.
            0x02 if data[1] == 0 && data[0] != 0 => {
                let key = Key(0xE0 + data[0].trailing_zeros() as u16);
                Action::Key { modifiers: data[0] & !modifier_bit(key), key }
            }
            0x02 => Action::Key { modifiers: data[0], key: Key(u16::from(data[1])) },
            0x06 if data[0] == 0x05 => Action::DpiClutch {
                x: u16::from_be_bytes([data[1], data[2]]),
                y: u16::from_be_bytes([data[3], data[4]]),
            },
            0x06 => Action::Dpi { step: data[0] },
            0x07 => Action::Profile { step: data[0] },
            0x0A => match MEDIA.iter().find(|media| media.usage() == u16::from_be_bytes([data[0], data[1]])) {
                Some(&media) => Action::Media { media },
                None => Action::Unknown { kind: 0x0A, data: data[..2].to_vec() },
            },
            // A mouse's, and a keypad's (the Tartarus V2 Pro's thumb button, 2026-12-10).
            0x0C | 0x11 if b[4] == 1 && data[0] == 0x01 => Action::Hypershift,
            0x0E => Action::SideScroll { direction: data[0], interval: data[2] },
            0x12 => Action::ScrollMode,
            kind => Action::Unknown { kind, data: data[..usize::from(b[4]).clamp(1, data.len())].to_vec() },
        };
        Self { profile: b[0], button: b[1], mode: b[2], action }
    }

    fn action_as_held(&self) -> Action {
        ButtonRecord::from_bytes(&self.to_bytes()).action
    }

    pub fn to_bytes(&self) -> [u8; RECORD_LEN] {
        let (kind, data) = self.action.encode();
        // The size byte the device returns is not always the payload's: the Naga's tilts and the
        // Basilisk's clutch read 1 for 3 and 5 bytes. Written, it is the payload's, as rz3 writes
        // it; the device keeps the action either way.
        let size = match &self.action {
            Action::Disabled => 1,
            _ => data.len().max(1) as u8,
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

/// A mouse button's numbers for the wheel's sideways notches, as for its direction in
/// `Action::SideScroll`: a Basilisk V3 Pro's Hypershift layer scrolls sideways with its wheel.
const WHEEL_LEFT: u8 = 0x68;
const WHEEL_RIGHT: u8 = 0x69;

/// The bit of the modifier `key` (0xE0 to 0xE7) in a record's modifiers.
fn modifier_bit(key: Key) -> u8 {
    1 << (key.usage() - 0xE0)
}

/// The media keys a button can send.
const MEDIA: [MediaKey; 8] = [
    MediaKey::PlayPause,
    MediaKey::PreviousTrack,
    MediaKey::NextTrack,
    MediaKey::Mute,
    MediaKey::VolumeDown,
    MediaKey::VolumeUp,
    MediaKey::BrightnessDown,
    MediaKey::BrightnessUp,
];

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(s: &str) -> [u8; RECORD_LEN] {
        let v: Vec<u8> = s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect();
        v.try_into().unwrap()
    }

    /// Every record read from the user's mice keeps its action written back.
    #[test]
    fn factory_records_round_trip() {
        for raw in [
            // The Basilisk's Hypershift layer, set with Synapse (2026-12-10): Ctrl+↑ on the wheel
            // click, the wheel scrolling sideways, the DPI button cycling stages, a clutch at 400.
            "01 03 01 02 02 01 52 00 00 00",
            "01 09 01 01 01 68 00 00 00 00",
            "01 60 00 06 01 06 00 00 00 00",
            "05 0f 00 06 01 05 01 90 01 90",
            "01 0f 01 0c 01 01 00 00 00 00",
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
            let read = ButtonRecord::from_bytes(&rec(raw));
            assert_eq!(ButtonRecord::from_bytes(&read.to_bytes()), read, "{raw}");
            assert!(!matches!(read.action, Action::Unknown { .. }), "{raw}");
        }
    }

    #[test]
    fn decodes_what_synapse_sets() {
        let action = |raw: &str| ButtonRecord::from_bytes(&rec(raw)).action;
        assert_eq!(action("01 0f 01 0c 01 01 00 00 00 00"), Action::Hypershift);
        // The Tartarus V2 Pro's thumb button.
        assert_eq!(action("01 3b 00 11 01 01 00 00 00 00"), Action::Hypershift);
        assert_eq!(action("05 0f 00 06 01 05 01 90 01 90"), Action::DpiClutch { x: 400, y: 400 });
        assert_eq!(action("01 60 00 06 01 06 00 00 00 00"), Action::Dpi { step: 6 });
        assert_eq!(action("01 0e 00 07 01 04 00 00 00 00"), Action::Profile { step: 4 });
        assert_eq!(action("01 09 01 01 01 68 00 00 00 00"), Action::MouseButton { button: 0x68 });
        let up = Key::from_name("up").unwrap();
        assert_eq!(action("01 03 01 02 02 01 52 00 00 00"), Action::Key { modifiers: 0x01, key: up });
        // Written on the Hypershift layer, with the payload's size.
        let clutch = ButtonRecord::on_layer(5, 0x0F, true, Action::DpiClutch { x: 400, y: 400 });
        assert_eq!(clutch.to_bytes(), rec("05 0f 01 06 05 05 01 90 01 90"));
        assert_eq!(serde_json::to_string(&Action::Hypershift).unwrap(), r#"{"type":"hypershift"}"#);
        let json = serde_json::to_string(&Action::Key { modifiers: 1, key: up }).unwrap();
        assert_eq!(json, r#"{"type":"key","modifiers":1,"key":"up"}"#);
    }

    /// The Tartarus V2 Pro's Shift and Control keys (key 19 and 24), read 2026-12-10: modifiers,
    /// and no key.
    #[test]
    fn a_lone_modifier_is_that_modifier_key() {
        let action = |raw: &str| ButtonRecord::from_bytes(&rec(raw)).action;
        let key = |name: &str| Key::from_name(name).unwrap();
        let shift = Action::Key { modifiers: 0, key: key("left_shift") };
        assert_eq!(action("01 2c 00 02 02 02 00 00 00 00"), shift);
        assert_eq!(action("01 3a 00 02 02 01 00 00 00 00"), Action::Key { modifiers: 0, key: key("left_control") });
        // Several: the lowest is the key, held with the others.
        let both = Action::Key { modifiers: 0x02, key: key("left_control") };
        assert_eq!(action("01 3a 00 02 02 03 00 00 00 00"), both);
        assert_eq!(
            ButtonRecord::on_layer(1, 0x3A, false, both.clone()).to_bytes(),
            rec("01 3a 00 02 02 03 00 00 00 00")
        );
        assert_eq!(ButtonRecord::on_layer(1, 0x2C, false, shift).to_bytes(), rec("01 2c 00 02 02 02 00 00 00 00"));
        // Shift picked with Control held reads back as Control with Shift held.
        let picked = Action::Key { modifiers: 0x01, key: key("left_shift") };
        assert_eq!(picked.as_held(), both);
        // Not Hypershift: a longer action of the same type.
        assert_eq!(action("01 3b 00 11 02 01 75 00 00 00"), Action::Unknown { kind: 0x11, data: vec![0x01, 0x75] });
    }

    #[test]
    fn decodes_known_actions() {
        assert_eq!(ButtonRecord::from_bytes(&rec("01 6a 01 12 01 01 00 00 00 00")).action, Action::ScrollMode);
        let mute = ButtonRecord::from_bytes(&rec("01 60 00 0a 02 00 e2 00 00 00")).action;
        assert_eq!((mute.clone(), mute.describe()), (Action::Media { media: MediaKey::Mute }, "mute".to_string()));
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
        assert_eq!(Action::sending(Signal::Button(4)), Some(Action::MouseButton { button: 4 }));
        assert_eq!(Action::sending(Signal::Key(Key::LEFT_ALT)), None);
        // The Basilisk's factory tilts, whose size byte differs from the Naga's.
        let basilisk = ButtonRecord::from_bytes(&rec("01 34 01 0e 03 68 00 14 00 00"));
        assert_eq!(basilisk.action.describe(), "scroll_left");
        assert_eq!(ButtonRecord::from_bytes(&rec("01 6a 01 12 01 01 00 00 00 00")).action.describe(), "scroll_mode");
    }

    #[test]
    fn a_button_is_told_by_the_one_signal_it_sends() {
        let signal = |record| ButtonRecord::from_bytes(&rec(record)).action.signal();
        // The Basilisk's scroll mode button set to Q, and its back button.
        assert_eq!(signal("02 6a 00 02 02 00 14 00 00 00"), Some(Signal::Key(Key::from_name("q").unwrap())));
        assert_eq!(signal("02 04 00 01 01 04 00 00 00 00"), Some(Signal::Button(4)));
        // Its wheel, whose notches the device numbers 9 and 10.
        assert_eq!(signal("02 09 00 01 01 09 00 00 00 00"), Some(Signal::Wheel(Cardinal::Up)));
        assert_eq!(signal("02 0a 00 01 01 0a 00 00 00 00"), Some(Signal::Wheel(Cardinal::Down)));
        // A keypad's thumb key set to Left Alt alone, a modifier with no key.
        assert_eq!(signal("01 1f 00 02 02 04 00 00 00 00"), Some(Signal::Key(Key::LEFT_ALT)));
        // Under the Basilisk's Hypershift, its wheel scrolls sideways a notch at a time.
        assert_eq!(signal("02 09 01 01 01 68 00 00 00 00"), Some(Signal::Wheel(Cardinal::Left)));
        assert_eq!(signal("02 0a 01 01 01 69 00 00 00 00"), Some(Signal::Wheel(Cardinal::Right)));
        // Ctrl+↑, mute, a sideways scroll: nothing Neuron can tell the button by.
        assert_eq!(signal("02 03 01 02 02 01 52 00 00 00"), None);
        let ctrl_up = ButtonRecord::from_bytes(&rec("02 03 01 02 02 01 52 00 00 00")).action;
        assert_eq!(ctrl_up.signals(), [Signal::Key(Key(0xE0)), Signal::Key(Key::from_name("up").unwrap())]);
        assert_eq!(signal("01 60 00 0a 02 00 e2 00 00 00"), None);
        assert_eq!(signal("01 34 01 0e 03 68 00 14 00 00"), None);
    }
}
