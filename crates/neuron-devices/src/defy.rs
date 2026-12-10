//! Dygma Defy "Focus" protocol, spoken over the keyboard's CDC serial port (115200 baud).
//!
//! A request is a command name followed by optional space-separated arguments and a newline.
//! The reply is the value (possibly multi-line) followed by a line holding a single `.`.
//! Never send `upgrade.*` commands: they flash firmware.

use neuron_core::{Key, LayerMode, MediaKey, Signal};
use serde::{Deserialize, Serialize};

pub const VENDOR_ID: u16 = 0x35EF;
/// The Defy's product ids while it runs its firmware: wired, and wireless (over its cable too).
/// Other Dygma keyboards, such as the Raise 2 (0x0021), hold as many positions laid out otherwise.
pub const DEFY_PRODUCT_IDS: [u16; 2] = [0x0010, 0x0012];
/// Positions per layer on the Defy (keymap.custom holds `LAYERS × KEYS_PER_LAYER` values).
pub const KEYS_PER_LAYER: usize = 80;
/// Layers of the Defy's keymap when `keymap.onlyCustom` is on.
pub const LAYERS: usize = 10;
/// Kaleidoscope's transparent key: the layers below decide.
pub const TRANSPARENT: u16 = 0xFFFF;
/// Kaleidoscope's empty key.
pub const NO_KEY: u16 = 0;

/// Whether a position of the 5 × 16 matrix (row × 16 + column) is one of the Defy's 70 keys: four
/// rows of seven keys per half, the inner key of the bottom row left out, and eight thumb keys per
/// half on the fifth row.
pub fn is_key(position: usize) -> bool {
    let (row, column) = (position / 16, position % 16);
    match row {
        0..=2 => !(7..=8).contains(&column),
        3 => !(6..=9).contains(&column),
        4 => true,
        _ => false,
    }
}

/// Kaleidoscope's layer keys, by what they do to layer `n` (from 0): `LockLayer(n)` toggles it,
/// `ShiftToLayer(n)` engages it while held, `MoveToLayer(n)` leaves it alone on.
const LAYER_KEYS: [(u16, LayerMode); 3] =
    [(17408, LayerMode::Toggle), (17450, LayerMode::Hold), (17492, LayerMode::MoveTo)];

/// Kaleidoscope's flags for the modifiers a key holds along with it, in its high byte, and the
/// modifier each one holds.
const HELD_MODIFIERS: [(u16, Key); 5] = [
    (0x0100, Key(0xE0)), // Control
    (0x0200, Key(0xE2)), // Option
    (0x0400, Key(0xE6)), // right Option (AltGr)
    (0x0800, Key::LEFT_SHIFT),
    (0x1000, Key(0xE3)), // Command
];

/// The layer key `code` is, as the layer it acts on, numbered from 1, and how.
pub fn layer_key(code: u16) -> Option<(u8, LayerMode)> {
    let (start, mode) = LAYER_KEYS.iter().find(|(start, _)| (*start..*start + LAYERS as u16).contains(&code))?;
    Some(((code - start) as u8 + 1, *mode))
}

/// Bazecor's codes for the media keys Neuron knows (`mediacontrols.tsx`): Kaleidoscope's consumer
/// keys, their usage in the low byte.
const MEDIA_KEYS: [(MediaKey, u16); 8] = [
    (MediaKey::PlayPause, 22733),
    (MediaKey::PreviousTrack, 22710),
    (MediaKey::NextTrack, 22709),
    (MediaKey::Mute, 19682),
    (MediaKey::VolumeDown, 23786),
    (MediaKey::VolumeUp, 23785),
    (MediaKey::BrightnessDown, 23664),
    (MediaKey::BrightnessUp, 23663),
];

fn media_key(code: u16) -> Option<MediaKey> {
    MEDIA_KEYS.iter().find(|(_, media)| *media == code).map(|(media, _)| *media)
}

/// The keys `code` presses: a plain key, or a key with the modifiers it holds, modifiers first.
fn keys(code: u16) -> Option<Vec<Key>> {
    let (flags, key) = (code & 0xFF00, code & 0x00FF);
    let held = HELD_MODIFIERS.iter().filter(|(flag, _)| flags & flag != 0);
    if signal(key).is_none() || flags != held.clone().fold(0, |all, (flag, _)| all | flag) {
        return None;
    }
    Some(held.map(|(_, modifier)| *modifier).chain([Key(key)]).collect())
}

/// What a key of the keymap does, as the keymap editor shows and changes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum KeymapKey {
    /// A key, with the modifiers it holds along with it first (Shift + 1).
    Keys { keys: Vec<Key> },
    /// One of the keyboard's layers, numbered from 1: held, toggled or moved to.
    Layer { layer: u8, mode: LayerMode },
    /// A media key.
    Media { media: MediaKey },
    /// The layers below decide.
    Transparent,
    /// Nothing.
    Disabled,
    /// One of the superkeys the keyboard holds (`superkeys`), numbered from 1 as Bazecor does.
    Superkey { number: u8 },
    /// One of the macros the keyboard holds (`macros`), numbered from 1 as Bazecor does.
    Macro { number: u8 },
    /// Something else the keyboard does, kept as it is.
    Special { code: u16, kind: SpecialKind },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpecialKind {
    /// A key that does one thing tapped and another held (Bazecor's dual-function keys).
    DualUse,
    /// A modifier or a layer for the next key only.
    OneShot,
    /// An effect of the keyboard's lights.
    Led,
    /// Mouse keys, media keys Neuron does not know, and other keys.
    Other,
}

/// Bazecor's codes for the keys the editor keeps as they are, by kind: the first and the last.
const SPECIAL: [(u16, u16, SpecialKind); 3] =
    [(49153, 49168, SpecialKind::OneShot), (49169, 53266, SpecialKind::DualUse), (17152, 17159, SpecialKind::Led)];

/// Bazecor's first codes for the keyboard's superkeys and macros, and how many it holds of each:
/// superkey or macro `n` (from 1) is `first + n - 1`.
const SUPERKEYS: u16 = 53980;
const MACROS: u16 = 53852;
const STORED: u16 = 128;

/// The number, from 1, of the superkey or macro `code` is, among those starting at `first`.
fn stored(code: u16, first: u16) -> Option<u8> {
    (first..first + STORED).contains(&code).then(|| (code - first + 1) as u8)
}

/// The code of superkey or macro `number`, among those starting at `first`.
fn stored_code(first: u16, number: u8, what: &str) -> Result<u16, String> {
    match u16::from(number) {
        n @ 1..=STORED => Ok(first + n - 1),
        _ => Err(format!("the keyboard has no {what} {number}")),
    }
}

impl KeymapKey {
    pub fn from_code(code: u16) -> KeymapKey {
        if code == TRANSPARENT {
            return KeymapKey::Transparent;
        }
        if code == NO_KEY {
            return KeymapKey::Disabled;
        }
        if let Some((layer, mode)) = layer_key(code) {
            return KeymapKey::Layer { layer, mode };
        }
        if let Some(keys) = keys(code) {
            return KeymapKey::Keys { keys };
        }
        if let Some(media) = media_key(code) {
            return KeymapKey::Media { media };
        }
        if let Some(number) = stored(code, SUPERKEYS) {
            return KeymapKey::Superkey { number };
        }
        if let Some(number) = stored(code, MACROS) {
            return KeymapKey::Macro { number };
        }
        let special = SPECIAL.iter().find(|(first, last, _)| (*first..=*last).contains(&code));
        KeymapKey::Special { code, kind: special.map_or(SpecialKind::Other, |(.., kind)| *kind) }
    }

    /// The keyboard's code for the key. Fails for what the keyboard cannot hold: a key it has no
    /// code for, a modifier it cannot hold along with a key (the right Control, Shift or
    /// Command), or a one-shot layer.
    pub fn code(&self) -> Result<u16, String> {
        match self {
            KeymapKey::Keys { keys } => {
                let (key, held) = keys.split_last().ok_or("no key")?;
                if signal(key.usage()).is_none() {
                    return Err(format!("the keyboard has no code for {key}"));
                }
                held.iter().try_fold(key.usage(), |code, modifier| {
                    let (flag, _) = HELD_MODIFIERS
                        .iter()
                        .find(|(_, held)| held == modifier)
                        .ok_or_else(|| format!("the keyboard cannot hold {modifier} along with a key"))?;
                    Ok(code | flag)
                })
            }
            KeymapKey::Layer { layer, mode } => {
                let (start, _) = LAYER_KEYS
                    .iter()
                    .find(|(_, held)| held == mode)
                    .ok_or("a keyboard layer is held, toggled or moved to")?;
                match *layer {
                    1..=10 => Ok(start + u16::from(*layer) - 1),
                    _ => Err(format!("the keyboard has no layer {layer}")),
                }
            }
            KeymapKey::Media { media } => MEDIA_KEYS
                .iter()
                .find(|(known, _)| known == media)
                .map(|(_, code)| *code)
                .ok_or("an unknown media key".into()),
            KeymapKey::Superkey { number } => stored_code(SUPERKEYS, *number, "superkey"),
            KeymapKey::Macro { number } => stored_code(MACROS, *number, "macro"),
            KeymapKey::Transparent => Ok(TRANSPARENT),
            KeymapKey::Disabled => Ok(NO_KEY),
            KeymapKey::Special { code, .. } => Ok(*code),
        }
    }
}

/// What a superkey does, by gesture, in Bazecor's order: pressed, held, pressed then held,
/// pressed twice, pressed twice then held. `None` where it does nothing.
pub type Superkey = [Option<KeymapKey>; 5];

/// `superkeys.map`: each superkey's gestures, ended by 0, the list ended by a second 0. Bazecor
/// writes 1 for a gesture that does nothing; memory never written reads 65535.
pub fn superkeys(body: &str) -> Vec<Superkey> {
    const NOTHING: u16 = 1;
    let (mut superkeys, mut gestures) = (Vec::new(), Vec::new());
    for code in numbers(body) {
        if code == 0 {
            if gestures.is_empty() {
                break;
            }
            let gesture =
                |n: usize| gestures.get(n).filter(|&&code| code != NOTHING).map(|&code| KeymapKey::from_code(code));
            superkeys.push(std::array::from_fn(gesture));
            gestures.clear();
        } else if gestures.len() == 5 {
            // A superkey has five gestures at most: memory never written.
            break;
        } else {
            gestures.push(code);
        }
    }
    superkeys
}

/// The macros the firmware can play: it keeps where the first 63 start (`map_[63]` in
/// Kaleidoscope-Dygma's `DynamicMacros.h`), and `macros.trigger` and macro keys read that table
/// without checking the number, so a later macro plays from memory past it.
pub const PLAYABLE_MACROS: usize = 63;

/// `macros.map`: what each macro types, in order: the keys it taps or presses, each with the
/// modifiers it holds down at that point (its pauses left out). Read step by step as the firmware
/// reads it (`DynamicMacros.cpp`), since the firmware plays them: a step is a type byte and its
/// arguments, a macro ends with 0, the list with a second 0. A 0 first is the end of a first
/// macro left empty, which keeps the others' numbers. The firmware skips a type byte it does not
/// know (255 in memory never written) without counting it as a step, and stops playing a macro
/// there. Only the macros it can play are listed.
pub fn macros(body: &str) -> Vec<Vec<KeymapKey>> {
    /// The next `N` bytes; none past the end of the memory.
    fn take<const N: usize>(bytes: &mut impl Iterator<Item = u16>) -> Option<[u16; N]> {
        let mut args = [0; N];
        for arg in &mut args {
            *arg = bytes.next()?;
        }
        Some(args)
    }
    /// The keys of a sequence, which ends with 0: flags and a key code each, or key codes alone.
    fn sequence(bytes: &mut impl Iterator<Item = u16>, flags: bool) -> Option<Vec<u16>> {
        let mut codes = Vec::new();
        loop {
            let code = if flags { take(bytes).map(|[flags, code]| flags << 8 | code)? } else { take::<1>(bytes)?[0] };
            if code == 0 {
                return Some(codes);
            }
            codes.push(code);
        }
    }
    enum Step {
        Press,
        Release,
        Tap,
    }

    let mut bytes = numbers(body).into_iter();
    let (mut macros, mut typed, mut held) = (Vec::new(), Vec::new(), Vec::<Key>::new());
    // Whether the last step the firmware knows ended a macro, and whether playing this macro stops
    // before its end.
    let (mut ended, mut stopped) = (false, false);
    while let Some(step) = bytes.next() {
        if step == 0 {
            if ended {
                break;
            }
            macros.push(std::mem::take(&mut typed));
            held.clear();
            (ended, stopped) = (true, false);
            continue;
        }
        // The keys the step presses, releases or taps: its arguments are flags and a key code (two
        // bytes), a key code (one byte), or a sequence. A pause takes two bytes: Bazecor writes
        // four for a random pause (type 1), which the firmware reads as a pause of two.
        let codes = match step {
            1 | 2 => take::<2>(&mut bytes).map(|_| vec![]),
            3..=5 => take(&mut bytes).map(|[flags, code]| vec![flags << 8 | code]),
            6..=8 => take::<1>(&mut bytes).map(|[code]| vec![code]),
            9..=11 => Some(vec![]),
            12 | 13 => sequence(&mut bytes, step == 12),
            _ => {
                stopped = true;
                continue;
            }
        };
        let Some(codes) = codes else { break };
        let step = match step {
            3 | 6 => Step::Press,
            4 | 7 => Step::Release,
            _ => Step::Tap,
        };
        ended = false;
        if stopped {
            continue;
        }
        for code in codes {
            let modifier = (0xE0..=0xE7).contains(&code).then_some(Key(code));
            match step {
                Step::Press if modifier.is_some() => held.extend(modifier),
                Step::Release => held.retain(|key| Some(*key) != modifier),
                Step::Press | Step::Tap => typed.push(match KeymapKey::from_code(code) {
                    KeymapKey::Keys { keys } => {
                        let mut all: Vec<Key> = held.iter().filter(|key| !keys.contains(key)).copied().collect();
                        all.extend(keys);
                        KeymapKey::Keys { keys: all }
                    }
                    other => other,
                }),
            }
        }
    }
    macros.truncate(PLAYABLE_MACROS);
    macros
}

/// Encodes one request line. Refuses firmware-flashing commands.
pub fn request(command: &str, args: &[&str]) -> Result<String, ForbiddenCommand> {
    if command.starts_with("upgrade.") {
        return Err(ForbiddenCommand(command.to_string()));
    }
    let mut line = command.to_string();
    for arg in args {
        line.push(' ');
        line.push_str(arg);
    }
    line.push('\n');
    Ok(line)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForbiddenCommand(pub String);

/// Returns the reply body once the terminating `.` line has arrived, `None` while incomplete.
pub fn complete_reply(buffer: &str) -> Option<String> {
    let text = buffer.replace('\r', "");
    let text = text.strip_suffix('\n').unwrap_or(&text);
    // The terminator is a "." alone on its line (a value such as "1." must not end the reply).
    let body = if text == "." { "" } else { text.strip_suffix("\n.")? };
    Some(body.trim_end().to_string())
}

pub fn numbers(body: &str) -> Vec<u16> {
    body.split_whitespace().filter_map(|n| n.parse().ok()).collect()
}

/// `keymap.custom`: one Kaleidoscope key code per position, layer after layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keymap {
    pub layers: Vec<Vec<u16>>,
}

impl Keymap {
    pub fn parse(body: &str) -> Option<Keymap> {
        let codes = numbers(body);
        if codes.is_empty() || !codes.len().is_multiple_of(KEYS_PER_LAYER) {
            return None;
        }
        Some(Keymap { layers: codes.chunks(KEYS_PER_LAYER).map(<[u16]>::to_vec).collect() })
    }

    /// Positions holding `code` on `layer` (e.g. where F17/F18 are on the base layer).
    pub fn positions_of(&self, layer: usize, code: u16) -> Vec<usize> {
        self.layers
            .get(layer)
            .map_or(vec![], |keys| keys.iter().enumerate().filter(|(_, c)| **c == code).map(|(i, _)| i).collect())
    }
}

/// What the key at a position sends to the computer, for a Kaleidoscope key code: plain keyboard
/// keys (HID usages A to right GUI) arrive as themselves. Every other code is handled by the
/// keyboard and has no signal of its own: no key (0), transparent (0xFFFF), keys with modifier
/// flags, layer keys, one-shots, dual-use keys, superkeys, macros, media and mouse keys.
pub fn signal(code: u16) -> Option<Signal> {
    (0x04..=0xE7).contains(&code).then_some(Signal::Key(Key(code)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Codes from the user's Defy (v2.6.0), layer 0.
    #[test]
    fn plain_keys_are_signals_and_the_rest_stays_on_the_keyboard() {
        assert_eq!(signal(11), Some(Signal::Key(Key::from_name("h").unwrap())));
        assert_eq!(signal(108), Some(Signal::Key(Key::F17)));
        assert_eq!(signal(225), Some(Signal::Key(Key::LEFT_SHIFT)));
        for code in [0, 65535, 2078, 17452, 17454, 53983] {
            assert_eq!(signal(code), None, "{code}");
        }
    }

    /// The default layer of the user's Defy (2026-12-08): four left Shift keys, two Enter, two
    /// left Option, two left Command, two layer keys and a thumb key that sends nothing.
    const BASE: &str = "41 30 31 32 33 34 45 0 0 46 35 36 37 38 39 42 43 20 26 8 21 23 51 0 0 52 28 24 12 18 \
        19 76 225 4 22 7 9 10 108 0 0 109 11 13 14 15 82 40 225 29 27 6 25 5 0 0 0 0 17 16 56 80 81 79 225 224 226 \
        227 225 226 0 227 17454 17452 53 40 44 54 55 49";

    #[test]
    fn the_defy_has_seventy_keys() {
        assert_eq!((0..KEYS_PER_LAYER).filter(|&position| is_key(position)).count(), 70);
        let base = numbers(BASE);
        // Every position that is no key sends nothing, and the keys all hold something but one.
        assert!((0..KEYS_PER_LAYER).filter(|&p| !is_key(p)).all(|p| base[p] == NO_KEY));
        assert_eq!((0..KEYS_PER_LAYER).filter(|&p| is_key(p) && base[p] == NO_KEY).collect::<Vec<_>>(), vec![70]);
    }

    #[test]
    fn keymap_keys_read_and_write_the_keyboard_s_codes() {
        // The user's default layer, and the special keys of the factory layout (Bazecor's
        // Defy-wired-backup.json): superkey 1, Ctrl / Backspace, Alt / Enter, one-shot layer 2,
        // macro 1, next LED effect, and a media key.
        let codes = numbers(BASE).into_iter().chain([53980, 49211, 49721, 49162, 53852, 17152, 19682]);
        for code in codes {
            assert_eq!(KeymapKey::from_code(code).code(), Ok(code), "{code}");
        }
        let keys = |keys: &[Key]| KeymapKey::Keys { keys: keys.to_vec() };
        // Shift + 1 and Control + Option + Delete, modifiers first.
        assert_eq!(KeymapKey::from_code(2078), keys(&[Key::LEFT_SHIFT, Key(0x1E)]));
        assert_eq!(KeymapKey::from_code(0x0300 | 0x4C), keys(&[Key(0xE0), Key(0xE2), Key(0x4C)]));
        assert_eq!(KeymapKey::from_code(17454), KeymapKey::Layer { layer: 5, mode: LayerMode::Hold });
        assert_eq!(
            (KeymapKey::from_code(0), KeymapKey::from_code(65535)),
            (KeymapKey::Disabled, KeymapKey::Transparent)
        );
        let special = |code, kind| KeymapKey::Special { code, kind };
        assert_eq!(KeymapKey::from_code(53980), KeymapKey::Superkey { number: 1 });
        assert_eq!(KeymapKey::from_code(54107), KeymapKey::Superkey { number: 128 });
        assert_eq!(KeymapKey::from_code(53853), KeymapKey::Macro { number: 2 });
        assert_eq!(KeymapKey::from_code(49211), special(49211, SpecialKind::DualUse));
        assert_eq!(KeymapKey::from_code(19682), KeymapKey::Media { media: MediaKey::Mute });
        // Eject, which Neuron does not know.
        assert_eq!(KeymapKey::from_code(22712), special(22712, SpecialKind::Other));
        // Control + Left, as a key holds it.
        assert_eq!(keys(&[Key(0xE0), Key::LEFT]).code(), Ok(0x0150));
        // What the keyboard cannot hold.
        assert!(keys(&[Key(0xE5), Key::LEFT]).code().is_err(), "right Shift along with a key");
        assert!(keys(&[]).code().is_err());
        assert!(KeymapKey::Layer { layer: 11, mode: LayerMode::Hold }.code().is_err());
        assert!(KeymapKey::Layer { layer: 2, mode: LayerMode::OneShot }.code().is_err());
        assert!(KeymapKey::Superkey { number: 0 }.code().is_err());
        assert!(KeymapKey::Macro { number: 129 }.code().is_err());
    }

    /// The superkeys of the user's Defy (v2.6.0), with what an earlier, longer map left after the
    /// end of the list.
    #[test]
    fn reads_the_superkeys_the_keyboard_holds() {
        let body = "4102 4121 6169 4123 1 0 47 1 1 2095 1 0 2093 1 1 53853 1 0 0 1 1 53852 53854 0 0 65535 65535";
        let keys = |keys: &[Key]| Some(KeymapKey::Keys { keys: keys.to_vec() });
        let (command, shift) = (Key(0xE3), Key::LEFT_SHIFT);
        assert_eq!(
            superkeys(body),
            vec![
                // Copy, paste, paste without formatting, cut.
                [
                    keys(&[command, Key(0x06)]),
                    keys(&[command, Key(0x19)]),
                    keys(&[shift, command, Key(0x19)]),
                    keys(&[command, Key(0x1B)]),
                    None
                ],
                // [ pressed, { pressed twice.
                [keys(&[Key(0x2F)]), None, None, keys(&[shift, Key(0x2F)]), None],
                // _ pressed, macro 2 pressed twice.
                [keys(&[shift, Key(0x2D)]), None, None, Some(KeymapKey::Macro { number: 2 }), None],
            ]
        );
        // Memory never written.
        assert!(superkeys(&["65535"; 512].join(" ")).is_empty());
    }

    /// The macros of the user's Defy (v2.6.0), with what an earlier, longer map left after the end
    /// of the list.
    #[test]
    fn reads_what_the_keyboard_s_macros_type() {
        let body = "8 13 6 225 8 21 7 225 8 30 0 8 45 6 225 8 55 7 225 2 0 200 5 16 6 0 \
            3 0 225 8 4 4 0 225 8 5 0 0 80 7 227 8 84 255 255";
        let keys = |keys: &[Key]| KeymapKey::Keys { keys: keys.to_vec() };
        let shift = Key::LEFT_SHIFT;
        assert_eq!(
            macros(body),
            vec![
                // j, Shift + r, 1.
                vec![keys(&[Key(0x0D)]), keys(&[shift, Key(0x15)]), keys(&[Key(0x1E)])],
                // -, >, a pause, then Command + c as one code.
                vec![keys(&[Key(0x2D)]), keys(&[shift, Key(0x37)]), keys(&[Key(0xE3), Key(0x06)])],
                // Shift pressed as a code, held over a, released before b.
                vec![keys(&[shift, Key(0x04)]), keys(&[Key(0x05)])],
            ]
        );
        assert!(macros(&["255"; 2048].join(" ")).is_empty());
        // A first macro left empty in Bazecor.
        assert_eq!(macros("0 8 4 0 0"), vec![vec![], vec![keys(&[Key(0x04)])]]);
    }

    /// Where the firmware sees the macros start and end, since `macros.trigger` plays from there.
    #[test]
    fn reads_the_macros_as_the_firmware_does() {
        let a = KeymapKey::Keys { keys: vec![Key(0x04)] };
        let b = KeymapKey::Keys { keys: vec![Key(0x05)] };
        // A random pause from Bazecor: the firmware reads two bytes, so the list ends before b.
        assert_eq!(macros("8 4 1 0 50 0 0 8 5 0 0"), vec![vec![a.clone()]]);
        // A type it does not know neither ends the list's last macro nor counts as a step, and
        // playing stops there.
        assert_eq!(macros("8 4 0 255 0 8 5 0 0"), vec![vec![a.clone()]]);
        assert_eq!(macros("8 4 20 8 5 0 0"), vec![vec![a.clone()]]);
        // Sequences, with and without flags: a, Shift + b, then a, b.
        let shifted = KeymapKey::Keys { keys: vec![Key::LEFT_SHIFT, Key(0x05)] };
        assert_eq!(macros("12 0 4 8 5 0 0 0 13 4 5 0 0 0"), vec![vec![a.clone(), shifted], vec![a.clone(), b]]);
        // A macro the memory ends in does not count.
        assert_eq!(macros("8 4 0 8 5"), vec![vec![a.clone()]]);
        // 64 macros: the firmware can play 63.
        assert_eq!(macros(&format!("{}0", "8 4 0 ".repeat(64))).len(), PLAYABLE_MACROS);
    }

    #[test]
    fn builds_requests_and_blocks_firmware_commands() {
        assert_eq!(request("version", &[]).unwrap(), "version\n");
        assert_eq!(request("layer.moveTo", &["2"]).unwrap(), "layer.moveTo 2\n");
        assert!(request("upgrade.start", &[]).is_err());
    }

    /// Replies as captured from the user's Defy.
    #[test]
    fn detects_complete_replies() {
        assert_eq!(complete_reply("v2.3.0\r\n.\r\n").as_deref(), Some("v2.3.0"));
        assert_eq!(complete_reply("39 \r\n.\r\n").as_deref(), Some("39"));
        assert_eq!(complete_reply("keymap.custom\r\nversion\r\n\r\n.\r\n").as_deref(), Some("keymap.custom\nversion"));
        assert_eq!(complete_reply("v2.3.0\r\n"), None);
        assert_eq!(complete_reply("1."), None, "a value ending with a dot is not the terminator");
        assert_eq!(complete_reply(".\r\n").as_deref(), Some(""));
    }

    #[test]
    fn keymap_layers() {
        let mut body: Vec<String> = (0..KEYS_PER_LAYER as u16).map(|i| i.to_string()).collect();
        body[5] = "108".into(); // F17 (HID 0x6C) at position 5 of layer 0
        body.extend((0..KEYS_PER_LAYER).map(|_| "0".to_string()));
        let keymap = Keymap::parse(&body.join(" ")).unwrap();
        assert_eq!(keymap.layers.len(), 2);
        assert_eq!(keymap.positions_of(0, 108), vec![5]);
        assert_eq!(Keymap::parse("1 2 3"), None);
    }
}
