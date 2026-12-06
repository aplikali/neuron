//! macOS virtual key codes and the HID usages they stand for.
//!
//! macOS key codes are positional, like HID usages, so the translation is a fixed table (codes from
//! `HIToolbox/Events.h`). On ISO keyboards macOS swaps the codes of the key left of 1 and of the key
//! right of the left shift (`kVK_ISO_Section` and `kVK_ANSI_Grave`); the table follows the ANSI
//! naming, so those two positions may come out swapped on such keyboards.

use neuron_core::Key;

/// (macOS key code, HID usage on the keyboard page).
#[rustfmt::skip]
const TABLE: &[(u16, u16)] = &[
    (0x00, 0x04), (0x0B, 0x05), (0x08, 0x06), (0x02, 0x07), (0x0E, 0x08), (0x03, 0x09), // A B C D E F
    (0x05, 0x0A), (0x04, 0x0B), (0x22, 0x0C), (0x26, 0x0D), (0x28, 0x0E), (0x25, 0x0F), // G H I J K L
    (0x2E, 0x10), (0x2D, 0x11), (0x1F, 0x12), (0x23, 0x13), (0x0C, 0x14), (0x0F, 0x15), // M N O P Q R
    (0x01, 0x16), (0x11, 0x17), (0x20, 0x18), (0x09, 0x19), (0x0D, 0x1A), (0x07, 0x1B), // S T U V W X
    (0x10, 0x1C), (0x06, 0x1D),                                                         // Y Z
    (0x12, 0x1E), (0x13, 0x1F), (0x14, 0x20), (0x15, 0x21), (0x17, 0x22), (0x16, 0x23), // 1 2 3 4 5 6
    (0x1A, 0x24), (0x1C, 0x25), (0x19, 0x26), (0x1D, 0x27),                             // 7 8 9 0
    (0x24, 0x28), (0x35, 0x29), (0x33, 0x2A), (0x30, 0x2B), (0x31, 0x2C),               // return esc backspace tab space
    (0x1B, 0x2D), (0x18, 0x2E), (0x21, 0x2F), (0x1E, 0x30), (0x2A, 0x31),               // - = [ ] backslash
    (0x29, 0x33), (0x27, 0x34), (0x32, 0x35), (0x2B, 0x36), (0x2F, 0x37), (0x2C, 0x38), // ; ' ` , . /
    (0x39, 0x39),                                                                       // caps lock
    (0x7A, 0x3A), (0x78, 0x3B), (0x63, 0x3C), (0x76, 0x3D), (0x60, 0x3E), (0x61, 0x3F), // F1-F6
    (0x62, 0x40), (0x64, 0x41), (0x65, 0x42), (0x6D, 0x43), (0x67, 0x44), (0x6F, 0x45), // F7-F12
    (0x72, 0x49), (0x73, 0x4A), (0x74, 0x4B), (0x75, 0x4C), (0x77, 0x4D), (0x79, 0x4E), // help(insert) home pgup del end pgdn
    (0x7C, 0x4F), (0x7B, 0x50), (0x7D, 0x51), (0x7E, 0x52),                             // right left down up
    (0x47, 0x53), (0x4B, 0x54), (0x43, 0x55), (0x4E, 0x56), (0x45, 0x57), (0x4C, 0x58), // keypad clear / * - + enter
    (0x53, 0x59), (0x54, 0x5A), (0x55, 0x5B), (0x56, 0x5C), (0x57, 0x5D), (0x58, 0x5E), // keypad 1-6
    (0x59, 0x5F), (0x5B, 0x60), (0x5C, 0x61), (0x52, 0x62), (0x41, 0x63),               // keypad 7 8 9 0 .
    (0x0A, 0x64), (0x6E, 0x65), (0x51, 0x67),                                           // ISO section, menu, keypad =
    (0x69, 0x68), (0x6B, 0x69), (0x71, 0x6A), (0x6A, 0x6B), (0x40, 0x6C), (0x4F, 0x6D), // F13-F18
    (0x50, 0x6E), (0x5A, 0x6F),                                                         // F19 F20
    (0x3B, 0xE0), (0x38, 0xE1), (0x3A, 0xE2), (0x37, 0xE3),                             // left ctrl shift option command
    (0x3E, 0xE4), (0x3C, 0xE5), (0x3D, 0xE6), (0x36, 0xE7),                             // right ctrl shift option command
];

/// Flags macOS puts on the events of some keys, as Apple keyboards send them: arrows and keypad keys
/// are keypad keys, and arrows, function and navigation keys carry the fn flag.
pub(crate) const NUMERIC_PAD: u64 = 0x0020_0000;
pub(crate) const SECONDARY_FN: u64 = 0x0080_0000;

pub(crate) fn key_flags(key: Key) -> u64 {
    match key.usage() {
        0x4F..=0x52 => NUMERIC_PAD | SECONDARY_FN,
        0x53..=0x63 | 0x67 => NUMERIC_PAD,
        0x3A..=0x45 | 0x49..=0x4E | 0x68..=0x6F => SECONDARY_FN,
        _ => 0,
    }
}

/// The key at the position of a macOS key code, if it has a HID usage (the fn key has none).
pub fn key_for_code(code: u16) -> Option<Key> {
    TABLE.iter().find(|(c, _)| *c == code).map(|(_, usage)| Key(*usage))
}

/// The macOS key code of a key, if macOS has one (it has none for F21-F24, print screen…).
pub fn code_for_key(key: Key) -> Option<u16> {
    TABLE.iter().find(|(_, usage)| *usage == key.usage()).map(|(c, _)| *c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn key(name: &str) -> Key {
        Key::from_name(name).unwrap()
    }

    #[test]
    fn codes_and_usages_are_one_to_one() {
        let codes: BTreeSet<_> = TABLE.iter().map(|(c, _)| c).collect();
        let usages: BTreeSet<_> = TABLE.iter().map(|(_, u)| u).collect();
        assert_eq!(codes.len(), TABLE.len());
        assert_eq!(usages.len(), TABLE.len());
        for &(code, usage) in TABLE {
            assert_eq!(code_for_key(Key(usage)), Some(code));
            assert_eq!(key_for_code(code), Some(Key(usage)));
        }
    }

    /// Codes seen on the maintainer's devices with `tools/probes/sendertap.swift`.
    #[test]
    fn codes_seen_on_real_devices() {
        assert_eq!(key_for_code(18), Some(key("1"))); // Naga side 1
        assert_eq!(key_for_code(24), Some(key("equal"))); // Naga side 12
        assert_eq!(key_for_code(79), Some(key("f18"))); // Naga button below the wheel
        assert_eq!(key_for_code(80), Some(key("f19"))); // Naga ring finger click
    }

    #[test]
    fn letters_modifiers_and_arrows() {
        assert_eq!(code_for_key(key("a")), Some(0x00));
        assert_eq!(code_for_key(key("w")), Some(0x0D));
        assert_eq!(code_for_key(key("left_shift")), Some(0x38));
        assert_eq!(code_for_key(key("right_gui")), Some(0x36));
        assert_eq!(code_for_key(key("left")), Some(0x7B));
        assert_eq!(key_for_code(0x3F), None); // fn
        assert_eq!(code_for_key(Key(0x70)), None); // F21
    }

    #[test]
    fn keys_that_carry_extra_flags() {
        assert_eq!(key_flags(key("left")), NUMERIC_PAD | SECONDARY_FN);
        assert_eq!(key_flags(key("f19")), SECONDARY_FN);
        assert_eq!(key_flags(key("page_down")), SECONDARY_FN);
        assert_eq!(key_flags(Key(0x59)), NUMERIC_PAD); // keypad 1
        assert_eq!(key_flags(key("a")), 0);
    }
}
