//! Dygma Defy "Focus" protocol, spoken over the keyboard's CDC serial port (115200 baud).
//!
//! A request is a command name followed by optional space-separated arguments and a newline.
//! The reply is the value (possibly multi-line) followed by a line holding a single `.`.
//! Never send `upgrade.*` commands: they flash firmware.

use std::collections::BTreeSet;

use neuron_core::{Action, DeviceCommand, DeviceId, InputDef, InputId, Key, LayerMode, Signal};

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

/// Neuron's layer for the keyboard `device` whose default layer is `base`: every key sends a key no
/// other one sends, so that Neuron tells them all apart. A key that sends a key of its own on `base`
/// keeps it. The others, keys that send the same key as an earlier one and keys the keyboard
/// handles itself (layer keys, superkeys, macros, nothing), get a spare key: the right Shift,
/// Control, Option or Command for a second left one, else one from `SPARE_KEYS`.
///
/// Returns the layer, and for each key that changed, an input of the keyboard's model, named after
/// its position (`pos_64`), so that it stays the same key when the default layer changes and the
/// spare keys move: with what it did on `base` as its role, when Neuron can do it (`role`).
pub fn neuron_layer(base: &[u16], device: &DeviceId) -> Result<(Vec<u16>, Vec<InputDef>), String> {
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
        let code = base[position];
        // The right one of a modifier sent twice from the left: still that modifier without Neuron.
        let right = Some(code).filter(|code| (0xE0..=0xE3).contains(code)).map(|code| code + 4);
        let spare = match right.filter(|right| !sent.contains(right)) {
            Some(right) => right,
            None => spares.find(|spare| !sent.contains(spare)).ok_or("not enough spare keys")?,
        };
        sent.insert(spare);
        layer[position] = spare;
        let label = match name(code) {
            Some(name) => format!("{name} (position {position})"),
            None => format!("Position {position}"),
        };
        let signal = Signal::Key(Key(spare));
        let id = InputId(format!("pos_{position}"));
        inputs.push(InputDef { id, label, signal: Some(signal), onboard: None, role: role(code, device) });
    }
    Ok((layer, inputs))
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

/// What the key `code` of the keyboard `device` does, as an action Neuron can carry out: a key, a
/// key with the modifiers it holds, or a layer key, which Neuron asks the keyboard to carry out.
/// `None` for the codes Neuron cannot stand in for: superkeys, macros, media and mouse keys, keys
/// that do something else when tapped, nothing.
pub fn role(code: u16, device: &DeviceId) -> Option<Action> {
    if let Some((layer, mode)) = layer_key(code) {
        let command = DeviceCommand::Layer { layer, mode };
        return Some(Action::Device { device: device.clone(), command });
    }
    keys(code).map(|keys| Action::Keys { keys })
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

/// The key `code`, in the words of a model's labels, when it is a key or a layer key.
fn name(code: u16) -> Option<String> {
    if let Some((layer, mode)) = layer_key(code) {
        let how = match mode {
            LayerMode::Toggle => "lock",
            LayerMode::MoveTo => "move",
            _ => "shift",
        };
        return Some(format!("layer {layer} {how}"));
    }
    let names: Option<Vec<&str>> = keys(code)?.into_iter().map(Key::name).collect();
    names.map(|names| names.join("+"))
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
        let defy = DeviceId::from("35ef:0012");
        let (layer, inputs) = neuron_layer(&base, &defy).unwrap();
        let keys: Vec<u16> = (0..KEYS_PER_LAYER).filter(|&p| is_key(p)).map(|p| layer[p]).collect();
        assert_eq!(keys.iter().collect::<BTreeSet<_>>().len(), 70, "{keys:?}");
        assert!(keys.iter().all(|&code| signal(code).is_some()));
        assert!((0..KEYS_PER_LAYER).filter(|&p| !is_key(p)).all(|p| layer[p] == NO_KEY));
        // Keys that sent a key of their own keep it: the first left Shift, H, F17.
        assert_eq!((layer[32], layer[42], layer[38]), (225, 11, 108));
        let changed: Vec<(usize, u16, Option<Action>)> = (0..KEYS_PER_LAYER)
            .filter(|&p| is_key(p) && layer[p] != base[p])
            .map(|p| (p, layer[p], inputs.iter().find(|i| i.signal == signal(layer[p])).unwrap().role.clone()))
            .collect();
        let key = |code| Some(Action::keys(&[Key(code)]));
        let (shift, enter, option, command) = (key(225), key(40), key(226), key(227));
        let hold = |layer| {
            let command = DeviceCommand::Layer { layer, mode: LayerMode::Hold };
            Some(Action::Device { device: defy.clone(), command })
        };
        assert_eq!(
            changed,
            vec![
                (48, 229, shift.clone()),  // right Shift
                (64, 0x68, shift.clone()), // F13
                (68, 0x69, shift),         // F14
                (69, 230, option),         // right Option
                (70, 0x6A, None),          // F15: sent nothing
                (71, 231, command),        // right Command
                (72, 0x6B, hold(5)),       // F16: layer 5 while held
                (73, 0x6E, hold(3)),       // F19, F17 and F18 being taken
                (75, 0x6F, enter),         // F20
            ]
        );
        assert_eq!(inputs.len(), changed.len());
        assert_eq!((&inputs[0].id, inputs[0].label.as_str()), (&"pos_48".into(), "left_shift (position 48)"));
        assert_eq!(inputs[6].label, "layer 5 shift (position 72)");
    }

    #[test]
    fn what_the_keyboard_s_keys_do_as_actions() {
        let defy = DeviceId::from("35ef:0012");
        let layer =
            |layer, mode| Some(Action::Device { device: defy.clone(), command: DeviceCommand::Layer { layer, mode } });
        assert_eq!(role(11, &defy), Some(Action::keys(&[Key(11)])));
        // Shift + 1 and Control + Option + Delete, modifiers first.
        assert_eq!(role(2078, &defy), Some(Action::keys(&[Key::LEFT_SHIFT, Key(0x1E)])));
        assert_eq!(role(0x0300 | 0x4C, &defy), Some(Action::keys(&[Key(0xE0), Key(0xE2), Key(0x4C)])));
        assert_eq!(role(17408, &defy), layer(1, LayerMode::Toggle));
        assert_eq!(role(17452, &defy), layer(3, LayerMode::Hold));
        assert_eq!(role(17501, &defy), layer(10, LayerMode::MoveTo));
        // Nothing, transparent, a superkey, a media key, the next layer.
        for code in [0, 65535, 53983, 19682, 17450 + 33] {
            assert_eq!(role(code, &defy), None, "{code}");
        }
        assert_eq!(name(2078).as_deref(), Some("left_shift+1"));
        assert_eq!(name(17454).as_deref(), Some("layer 5 shift"));
        assert_eq!(name(53983), None);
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
