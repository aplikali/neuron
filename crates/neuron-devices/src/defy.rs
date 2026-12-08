//! Dygma Defy "Focus" protocol, spoken over the keyboard's CDC serial port (115200 baud).
//!
//! A request is a command name followed by optional space-separated arguments and a newline.
//! The reply is the value (possibly multi-line) followed by a line holding a single `.`.
//! Never send `upgrade.*` commands: they flash firmware.

use std::collections::BTreeSet;

use neuron_core::{InputDef, InputId, Key, Signal};

pub const VENDOR_ID: u16 = 0x35EF;
pub const PRODUCT_ID_DEFY_WIRED: u16 = 0x0012;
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

/// Keys that can stand in for another one in Neuron's layer: macOS sees them, and keyboards
/// rarely send them. F13 to F20, then the keypad's.
const SPARE_KEYS: [u16; 25] = [
    0x68, 0x69, 0x6A, 0x6B, 0x6C, 0x6D, 0x6E, 0x6F, // F13-F20
    0x54, 0x55, 0x56, 0x57, 0x58, // keypad / * - + enter
    0x59, 0x5A, 0x5B, 0x5C, 0x5D, 0x5E, 0x5F, 0x60, 0x61, 0x62, 0x63, // keypad 1-9 0 .
    0x67, // keypad =
];

/// Neuron's layer for a keyboard whose default layer is `base`: every key sends a key no other one
/// sends, so that Neuron tells them all apart. A key that sends a key of its own on `base` keeps
/// it. The others, keys that send the same key as an earlier one and keys the keyboard handles
/// itself (layer keys, superkeys, macros, nothing), get a spare key: the right Shift, Control,
/// Option or Command for a second left one, else one from `SPARE_KEYS`.
///
/// Returns the layer, and for each key that changed, an input of the keyboard's model, named after
/// its position (`pos_64`), so that it stays the same key when the default layer changes and the
/// spare keys move: with the key it stands for as its role, if it sent one on `base`.
pub fn neuron_layer(base: &[u16]) -> Result<(Vec<u16>, Vec<InputDef>), String> {
    if base.len() != KEYS_PER_LAYER {
        return Err(format!("a layer has {KEYS_PER_LAYER} positions, not {}", base.len()));
    }
    let mut layer = vec![NO_KEY; KEYS_PER_LAYER];
    let mut sent = BTreeSet::new();
    let keys = (0..KEYS_PER_LAYER).filter(|&position| is_key(position));
    for position in keys.clone() {
        if signal(base[position]).is_some() && sent.insert(base[position]) {
            layer[position] = base[position];
        }
    }
    let mut spares = SPARE_KEYS.iter().copied();
    let mut inputs = Vec::new();
    let rest: Vec<usize> = keys.filter(|&position| layer[position] == NO_KEY).collect();
    for position in rest {
        let role = signal(base[position]).map(|_| Key(base[position]));
        // The right one of a modifier sent twice from the left: still that modifier without Neuron.
        let right = role.filter(|key| (0xE0..=0xE3).contains(&key.0)).map(|key| key.0 + 4);
        let spare = match right.filter(|right| !sent.contains(right)) {
            Some(right) => right,
            None => spares.find(|spare| !sent.contains(spare)).ok_or("not enough spare keys")?,
        };
        sent.insert(spare);
        layer[position] = spare;
        let label = match role.and_then(Key::name) {
            Some(name) => format!("{name} (position {position})"),
            None => format!("Position {position}"),
        };
        let signal = Signal::Key(Key(spare));
        let id = InputId(format!("pos_{position}"));
        inputs.push(InputDef { id, label, signal: Some(signal), onboard: None, role });
    }
    Ok((layer, inputs))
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
    fn neuron_s_layer_gives_every_key_a_key_of_its_own() {
        let base = numbers(BASE);
        let (layer, inputs) = neuron_layer(&base).unwrap();
        let keys: Vec<u16> = (0..KEYS_PER_LAYER).filter(|&p| is_key(p)).map(|p| layer[p]).collect();
        assert_eq!(keys.iter().collect::<BTreeSet<_>>().len(), 70, "{keys:?}");
        assert!(keys.iter().all(|&code| signal(code).is_some()));
        assert!((0..KEYS_PER_LAYER).filter(|&p| !is_key(p)).all(|p| layer[p] == NO_KEY));
        // Keys that sent a key of their own keep it: the first left Shift, H, F17.
        assert_eq!((layer[32], layer[42], layer[38]), (225, 11, 108));
        let changed: Vec<(usize, u16, Option<Key>)> = (0..KEYS_PER_LAYER)
            .filter(|&p| is_key(p) && layer[p] != base[p])
            .map(|p| (p, layer[p], inputs.iter().find(|i| i.signal == signal(layer[p])).unwrap().role))
            .collect();
        let (shift, enter, option, command) = (Some(Key(225)), Some(Key(40)), Some(Key(226)), Some(Key(227)));
        assert_eq!(
            changed,
            vec![
                (48, 229, shift),   // right Shift
                (64, 0x68, shift),  // F13
                (68, 0x69, shift),  // F14
                (69, 230, option),  // right Option
                (70, 0x6A, None),   // F15: sent nothing
                (71, 231, command), // right Command
                (72, 0x6B, None),   // F16: a layer key
                (73, 0x6E, None),   // F19, F17 and F18 being taken
                (75, 0x6F, enter),  // F20
            ]
        );
        assert_eq!(inputs.len(), changed.len());
        assert_eq!(inputs[0].id, "pos_48".into());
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
