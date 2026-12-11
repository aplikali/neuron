use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A keyboard key identified by its USB HID usage on the keyboard page (0x07).
///
/// Usages are positional: `Key::W` is the key in the W position of a US layout, which is Z on
/// AZERTY. That is what games expect, and it is what devices (Razer onboard mappings, the Defy)
/// speak natively, so profiles stay portable between macOS and Windows.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Key(pub u16);

/// Canonical name, HID usage. The first name listed for a usage is the canonical one.
#[rustfmt::skip]
const NAMES: &[(&str, u16)] = &[
    ("a", 0x04), ("b", 0x05), ("c", 0x06), ("d", 0x07), ("e", 0x08), ("f", 0x09), ("g", 0x0A),
    ("h", 0x0B), ("i", 0x0C), ("j", 0x0D), ("k", 0x0E), ("l", 0x0F), ("m", 0x10), ("n", 0x11),
    ("o", 0x12), ("p", 0x13), ("q", 0x14), ("r", 0x15), ("s", 0x16), ("t", 0x17), ("u", 0x18),
    ("v", 0x19), ("w", 0x1A), ("x", 0x1B), ("y", 0x1C), ("z", 0x1D),
    ("1", 0x1E), ("2", 0x1F), ("3", 0x20), ("4", 0x21), ("5", 0x22), ("6", 0x23), ("7", 0x24),
    ("8", 0x25), ("9", 0x26), ("0", 0x27),
    ("enter", 0x28), ("return", 0x28), ("escape", 0x29), ("esc", 0x29), ("backspace", 0x2A),
    ("tab", 0x2B), ("space", 0x2C), ("minus", 0x2D), ("equal", 0x2E), ("left_bracket", 0x2F),
    ("right_bracket", 0x30), ("backslash", 0x31), ("semicolon", 0x33), ("quote", 0x34),
    ("grave", 0x35), ("comma", 0x36), ("period", 0x37), ("slash", 0x38), ("caps_lock", 0x39),
    ("f1", 0x3A), ("f2", 0x3B), ("f3", 0x3C), ("f4", 0x3D), ("f5", 0x3E), ("f6", 0x3F),
    ("f7", 0x40), ("f8", 0x41), ("f9", 0x42), ("f10", 0x43), ("f11", 0x44), ("f12", 0x45),
    ("print_screen", 0x46), ("scroll_lock", 0x47), ("pause", 0x48), ("insert", 0x49),
    ("home", 0x4A), ("page_up", 0x4B), ("delete", 0x4C), ("end", 0x4D), ("page_down", 0x4E),
    ("right", 0x4F), ("left", 0x50), ("down", 0x51), ("up", 0x52), ("num_lock", 0x53),
    // The numeric keypad, named as Windows names it (Num 7).
    ("num_slash", 0x54), ("num_asterisk", 0x55), ("num_minus", 0x56), ("num_plus", 0x57),
    ("num_enter", 0x58), ("num_1", 0x59), ("num_2", 0x5A), ("num_3", 0x5B), ("num_4", 0x5C),
    ("num_5", 0x5D), ("num_6", 0x5E), ("num_7", 0x5F), ("num_8", 0x60), ("num_9", 0x61),
    ("num_0", 0x62), ("num_period", 0x63), ("num_equal", 0x67),
    ("intl_backslash", 0x64),
    ("f13", 0x68), ("f14", 0x69), ("f15", 0x6A), ("f16", 0x6B), ("f17", 0x6C), ("f18", 0x6D),
    ("f19", 0x6E), ("f20", 0x6F), ("f21", 0x70), ("f22", 0x71), ("f23", 0x72), ("f24", 0x73),
    ("left_control", 0xE0), ("control", 0xE0), ("ctrl", 0xE0),
    ("left_shift", 0xE1), ("shift", 0xE1),
    ("left_alt", 0xE2), ("alt", 0xE2), ("option", 0xE2),
    ("left_gui", 0xE3), ("command", 0xE3), ("cmd", 0xE3), ("win", 0xE3),
    ("right_control", 0xE4), ("right_shift", 0xE5), ("right_alt", 0xE6), ("right_gui", 0xE7),
];

impl Key {
    pub const A: Key = Key(0x04);
    pub const D: Key = Key(0x07);
    pub const E: Key = Key(0x08);
    pub const Q: Key = Key(0x14);
    pub const S: Key = Key(0x16);
    pub const W: Key = Key(0x1A);
    pub const SPACE: Key = Key(0x2C);
    pub const RIGHT: Key = Key(0x4F);
    pub const LEFT: Key = Key(0x50);
    pub const DOWN: Key = Key(0x51);
    pub const UP: Key = Key(0x52);
    pub const F17: Key = Key(0x6C);
    pub const F18: Key = Key(0x6D);
    pub const F19: Key = Key(0x6E);
    pub const F20: Key = Key(0x6F);
    pub const CAPS_LOCK: Key = Key(0x39);
    pub const LEFT_SHIFT: Key = Key(0xE1);
    pub const LEFT_ALT: Key = Key(0xE2);

    pub const fn usage(self) -> u16 {
        self.0
    }

    /// Canonical lowercase name (`"w"`, `"space"`, `"f18"`…), or `None` for an unnamed usage.
    pub fn name(self) -> Option<&'static str> {
        NAMES.iter().find(|(_, usage)| *usage == self.0).map(|(name, _)| *name)
    }

    /// Accepts any name or alias (case-insensitive), or a hex usage such as `"0x6d"`.
    pub fn from_name(name: &str) -> Option<Key> {
        let lower = name.trim().to_ascii_lowercase();
        if let Some(hex) = lower.strip_prefix("0x") {
            return u16::from_str_radix(hex, 16).ok().map(Key);
        }
        NAMES.iter().find(|(n, _)| *n == lower).map(|(_, usage)| Key(*usage))
    }

    pub fn is_modifier(self) -> bool {
        (0xE0..=0xE7).contains(&self.0)
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.name() {
            Some(name) if name.len() == 1 => write!(f, "{}", name.to_ascii_uppercase()),
            Some(name) => write!(f, "{name}"),
            None => write!(f, "0x{:02x}", self.0),
        }
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Key({self})")
    }
}

/// Profiles store keys by name (`"w"`, `"f18"`), falling back to hex for unnamed usages.
impl Serialize for Key {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.name() {
            Some(name) => serializer.serialize_str(name),
            None => serializer.serialize_str(&format!("0x{:02x}", self.0)),
        }
    }
}

impl<'de> Deserialize<'de> for Key {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Key::from_name(&name).ok_or_else(|| serde::de::Error::custom(format!("unknown key '{name}'")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_aliases() {
        assert_eq!(Key::from_name("W"), Some(Key::W));
        assert_eq!(Key::from_name("option"), Some(Key::LEFT_ALT));
        assert_eq!(Key::from_name("0x6D"), Some(Key::F18));
        assert_eq!(Key::from_name("nope"), None);
        assert_eq!(Key::LEFT_ALT.name(), Some("left_alt"));
        assert_eq!(Key::W.to_string(), "W");
        assert_eq!(Key::SPACE.to_string(), "space");
        assert_eq!(Key(0x99).to_string(), "0x99");
        // The keypad's 7, saved by its usage before it had a name.
        assert_eq!(Key::from_name("0x5f").and_then(Key::name), Some("num_7"));
    }

    #[test]
    fn every_name_round_trips_to_its_canonical_name() {
        for (name, usage) in NAMES {
            let key = Key::from_name(name).unwrap();
            assert_eq!(key.usage(), *usage, "{name}");
            assert_eq!(Key::from_name(key.name().unwrap()), Some(key));
        }
    }

    #[test]
    fn serde_uses_names() {
        assert_eq!(serde_json::to_string(&Key::F18).unwrap(), "\"f18\"");
        assert_eq!(serde_json::from_str::<Key>("\"space\"").unwrap(), Key::SPACE);
        assert_eq!(serde_json::to_string(&Key(0x99)).unwrap(), "\"0x99\"");
        assert!(serde_json::from_str::<Key>("\"nope\"").is_err());
    }
}
