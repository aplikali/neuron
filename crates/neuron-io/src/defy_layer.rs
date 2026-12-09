//! The Dygma Defy's own layers: read and written by the keymap editor, switched when routing starts
//! and stops (`config::Switching`), and engaged by `layer` commands. Only the editor's save writes
//! to the keyboard's memory: the layer commands (`layer.moveTo`, `layer.activate`) do not.
//!
//! On the Defy, the layer in effect is the one activated last, and a key is looked up on the layers
//! below only where it is transparent.

use std::collections::HashMap;
use std::time::Duration;

use neuron_core::LayerMode;
use neuron_devices::defy::{self, KEYS_PER_LAYER, Keymap, KeymapKey, LAYERS, Superkey, TRANSPARENT, is_key};
use serde::Serialize;

use crate::config::Config;
use crate::defy::{FocusPort, find_port};
use crate::onboard::{OnboardStatus, ids};

/// What Neuron reads of the keyboard's layers.
pub(crate) struct Layers {
    /// Every layer's keys.
    pub keymap: Vec<Vec<u16>>,
    /// The layer the keyboard starts on.
    pub default: usize,
    /// The active layers.
    pub active: Vec<usize>,
}

impl Layers {
    /// Reads the keyboard's layers: its own ten only (`keymap.onlyCustom`), whose numbers are
    /// those of its software.
    pub(crate) fn read(port: &mut FocusPort) -> Result<Layers, String> {
        custom_layers(port)?;
        let keymap = Keymap::parse(&ask(port, "keymap.custom")?).ok_or("unreadable keymap")?.layers;
        if keymap.len() != LAYERS {
            return Err(format!("the keyboard has {} layers, not {LAYERS}", keymap.len()));
        }
        let (default, active) = state(port)?;
        Ok(Layers { keymap, default, active })
    }

    /// The layer in effect (`in_effect`).
    pub(crate) fn in_effect(&self) -> usize {
        in_effect(&self.active, self.default)
    }

    /// The default layer as the keyboard plays it, the keys to draw and route by: a key
    /// transparent there is layer 0's.
    pub(crate) fn base(&self) -> Vec<u16> {
        let (default, first) = (&self.keymap[self.default], &self.keymap[0]);
        default.iter().zip(first).map(|(&key, &below)| if key == TRANSPARENT { below } else { key }).collect()
    }

    /// The layers as the device page's switching card picks from them: those that hold keys, and
    /// the one in effect. Numbered from 1.
    pub(crate) fn status(&self) -> OnboardStatus {
        let held = (0..LAYERS).filter(|&n| !empty(&self.keymap[n])).map(|n| n as u8 + 1).collect();
        OnboardStatus {
            slots: LAYERS as u8,
            profiles: held,
            active: self.in_effect() as u8 + 1,
            owned: false,
            items: Vec::new(),
        }
    }
}

/// The layer the keyboard starts on and the active layers.
fn state(port: &mut FocusPort) -> Result<(usize, Vec<usize>), String> {
    let default = ask(port, "settings.defaultLayer")?.trim().parse::<usize>().ok().filter(|&n| n < LAYERS).unwrap_or(0);
    let active = defy::numbers(&ask(port, "layer.state")?)
        .iter()
        .enumerate()
        .filter(|&(n, &on)| on == 1 && n < LAYERS)
        .map(|(n, _)| n)
        .collect();
    Ok((default, active))
}

/// The layer in effect among the `active` ones: the only one. With several, the firmware does not
/// say which one was activated last, which is the one in effect: the highest is a guess.
fn in_effect(active: &[usize], default: usize) -> usize {
    active.iter().copied().max().unwrap_or(default)
}

/// Whether a layer holds nothing: every key transparent.
fn empty(layer: &[u16]) -> bool {
    (0..KEYS_PER_LAYER).filter(|&p| is_key(p)).all(|p| layer[p] == TRANSPARENT)
}

/// Whether `device` is a Dygma keyboard.
pub(crate) fn handles(device: &str) -> bool {
    ids(device).is_ok_and(|(vendor, _)| vendor == defy::VENDOR_ID)
}

fn open(device: &str) -> Result<FocusPort, String> {
    let (_, product) = ids(device)?;
    let path = find_port(product).ok_or("the keyboard's serial port is missing")?;
    FocusPort::open(&path).map_err(|e| e.to_string())
}

fn ask(port: &mut FocusPort, command: &str) -> Result<String, String> {
    port.request(command, &[]).map_err(|e| format!("{command}: {e}"))
}

/// Puts `layer` in effect, alone, and checks it is.
fn move_to(port: &mut FocusPort, layer: usize) -> Result<(), String> {
    port.request("layer.moveTo", &[&layer.to_string()]).map_err(|e| format!("layer.moveTo: {e}"))?;
    if state(port)?.1 != [layer] {
        return Err(format!("the keyboard did not move to layer {}", layer + 1));
    }
    Ok(())
}

/// Writes every layer, and checks the keyboard kept them all.
fn write_keymap(port: &mut FocusPort, keymap: &[Vec<u16>]) -> Result<(), String> {
    let codes = keymap.concat();
    let args: Vec<String> = codes.iter().map(u16::to_string).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    port.request_within("keymap.custom", &args, Duration::from_secs(10)).map_err(|e| format!("keymap.custom: {e}"))?;
    let written = Keymap::parse(&ask(port, "keymap.custom")?).ok_or("unreadable keymap")?.layers;
    if written.concat() != codes {
        return Err("the keyboard did not keep its layers as written".into());
    }
    Ok(())
}

/// The keyboard's layers as the keymap editor shows them.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeymapStatus {
    /// Each layer's keys, by position (`row × 16 + column`; the positions that are no key too).
    pub layers: Vec<Vec<KeymapKey>>,
    /// The layer the keyboard starts on, numbered from 1.
    pub default: u8,
    /// The superkeys the keyboard holds, numbered from 1 in this order.
    pub superkeys: Vec<Superkey>,
    /// What each macro the keyboard holds types, numbered from 1 in this order.
    pub macros: Vec<Vec<KeymapKey>>,
}

/// Reads the keyboard's layers for the keymap editor, and the superkeys and macros its keys can
/// play.
pub(crate) fn keymap(device: &str) -> Result<KeymapStatus, String> {
    let mut port = open(device)?;
    let layers = Layers::read(&mut port)?;
    Ok(KeymapStatus {
        layers: (layers.keymap.iter())
            .map(|layer| layer.iter().map(|&code| KeymapKey::from_code(code)).collect())
            .collect(),
        default: layers.default as u8 + 1,
        superkeys: defy::superkeys(&ask(&mut port, "superkeys.map")?),
        macros: defy::macros(&ask(&mut port, "macros.map")?),
    })
}

/// Writes the layers the user changed in the keymap editor, `(layer from 1, its keys by
/// position)`, the other layers as they are, and checks the keyboard kept them. The keymap as it
/// was goes to the configuration folder's backups first.
pub(crate) fn save_layers(device: &str, config: &Config, changes: &[(u8, Vec<KeymapKey>)]) -> Result<(), String> {
    let mut port = open(device)?;
    let layers = Layers::read(&mut port)?;
    let mut keymap = layers.keymap.clone();
    for (layer, keys) in changes {
        if !(1..=LAYERS as u8).contains(layer) {
            return Err(format!("the keyboard has no layer {layer}"));
        }
        if keys.len() != KEYS_PER_LAYER {
            return Err(format!("a layer has {KEYS_PER_LAYER} positions, not {}", keys.len()));
        }
        // The positions that are no key stay as they are.
        let n = usize::from(*layer) - 1;
        for position in (0..KEYS_PER_LAYER).filter(|&position| is_key(position)) {
            keymap[n][position] = keys[position].code()?;
        }
    }
    if keymap == layers.keymap {
        return Ok(());
    }
    let before: Vec<String> = layers.keymap.concat().iter().map(u16::to_string).collect();
    config.save_backup("defy-keymap", &format!("{}\n", before.join(" "))).map_err(|e| format!("backup: {e}"))?;
    write_keymap(&mut port, &keymap)
}

/// The layers inputs hold on the keyboards: how many inputs hold each one, and whether Neuron
/// engaged it for them, so that the last release lets go of it only then. One that was on before
/// stays on.
#[derive(Default)]
pub(crate) struct LayerHolds(HashMap<(String, usize), Held>);

#[derive(Default)]
struct Held {
    count: u32,
    ours: bool,
}

impl LayerHolds {
    /// An input holds `layer`. Counted before Neuron talks to the keyboard, so that a press and its
    /// release stay paired when the keyboard cannot be reached.
    fn press(&mut self, device: &str, layer: usize) {
        self.0.entry((device.to_string(), layer)).or_default().count += 1;
    }

    /// Neuron engaged `layer` for the inputs holding it.
    fn engaged(&mut self, device: &str, layer: usize) {
        if let Some(held) = self.0.get_mut(&(device.to_string(), layer)) {
            held.ours = true;
        }
    }

    /// An input lets go of `layer`. Returns whether to disengage it: Neuron engaged it, and no
    /// other input holds it. It stays Neuron's to disengage until `disown`, so that a release the
    /// keyboard missed is done again with the next one.
    fn release(&mut self, device: &str, layer: usize) -> bool {
        let key = (device.to_string(), layer);
        let Some(held) = self.0.get_mut(&key) else { return false };
        held.count = held.count.saturating_sub(1);
        let disengage = held.count == 0 && held.ours;
        if held.count == 0 && !held.ours {
            self.0.remove(&key);
        }
        disengage
    }

    /// `layer` (every layer, with `None`) is no longer Neuron's to disengage: Neuron did, or a
    /// toggle or a move changed it since. The inputs still holding it engage it again only if it
    /// is off when another one presses.
    fn disown(&mut self, device: &str, layer: Option<usize>) {
        self.0.retain(|(held_on, n), held| {
            if held_on == device && layer.is_none_or(|layer| layer == *n) {
                held.ours = false;
            }
            held.count > 0 || held.ours
        });
    }
}

/// Carries out a `layer` command (`DeviceCommand::Layer`) on the keyboard `device`, for a press or
/// the release of an input holding the layer. Nothing is written to the keyboard's memory.
pub(crate) fn command(
    device: &str,
    holds: &mut LayerHolds,
    layer: u8,
    mode: LayerMode,
    release: bool,
) -> Result<(), String> {
    if !(1..=LAYERS as u8).contains(&layer) {
        return Err(format!("the keyboard has no layer {layer}"));
    }
    let n = usize::from(layer) - 1;
    match (mode, release) {
        (LayerMode::Hold, false) => {
            holds.press(device, n);
            let mut port = open(device)?;
            // Off, even while other inputs hold it: a toggle or a move turned it off since.
            if !state(&mut port)?.1.contains(&n) {
                switch(&mut port, "layer.activate", n)?;
                holds.engaged(device, n);
            }
        }
        (LayerMode::Hold, true) => {
            if holds.release(device, n) {
                switch(&mut open(device)?, "layer.deactivate", n)?;
                holds.disown(device, Some(n));
            }
        }
        (LayerMode::Toggle, false) => {
            let mut port = open(device)?;
            let command = if state(&mut port)?.1.contains(&n) { "layer.deactivate" } else { "layer.activate" };
            switch(&mut port, command, n)?;
            holds.disown(device, Some(n));
        }
        (LayerMode::MoveTo, false) => {
            switch(&mut open(device)?, "layer.moveTo", n)?;
            holds.disown(device, None);
        }
        (LayerMode::OneShot, _) => return Err("a keyboard layer is held, toggled or moved to".into()),
        _ => {}
    }
    Ok(())
}

/// The layer the keyboard `device` uses, numbered from 1, for a keyboard switched when routing
/// starts (`config::Switching`).
pub(crate) fn active_layer(device: &str) -> Result<u8, String> {
    let mut port = open(device)?;
    custom_layers(&mut port)?;
    let (default, active) = state(&mut port)?;
    Ok(in_effect(&active, default) as u8 + 1)
}

/// Checks that the keyboard uses its own ten layers only, whose numbers are those the user picked
/// from: with its built-in layers, the numbers would name others.
fn custom_layers(port: &mut FocusPort) -> Result<(), String> {
    if ask(port, "keymap.onlyCustom")?.trim() != "1" {
        return Err("the keyboard also uses its built-in layers (keymap.onlyCustom)".into());
    }
    Ok(())
}

/// Moves the keyboard `device` to its layer `layer` alone, when routing starts or stops
/// (`config::Switching`), only while the layer in use is `from`, if given. Returns the layer it
/// used, or `None` when it used another one than `from`. Nothing is written to its memory.
pub(crate) fn use_layer(device: &str, layer: u8, from: Option<u8>) -> Result<Option<u8>, String> {
    if !(1..=LAYERS as u8).contains(&layer) {
        return Err(format!("the keyboard has no layer {layer}"));
    }
    let mut port = open(device)?;
    custom_layers(&mut port)?;
    let (default, active) = state(&mut port)?;
    let current = in_effect(&active, default) as u8 + 1;
    if from.is_some_and(|from| from != current) {
        return Ok(None);
    }
    let n = usize::from(layer) - 1;
    if active != [n] {
        move_to(&mut port, n)?;
    }
    Ok(Some(current))
}

/// Sends a layer command for layer `n`, which writes nothing to the keyboard's memory.
fn switch(port: &mut FocusPort, command: &str, n: usize) -> Result<(), String> {
    port.request(command, &[&n.to_string()]).map(drop).map_err(|e| format!("{command}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layer_in_effect_is_the_only_active_one() {
        assert_eq!(in_effect(&[9], 0), 9);
        assert_eq!(in_effect(&[], 1), 1);
        // Several: the highest, a guess.
        assert_eq!(in_effect(&[0, 2], 0), 2);
    }

    #[test]
    fn a_key_transparent_on_the_default_layer_stands_for_layer_0_s() {
        // Layer 0 sends A, B, C on its first keys; the default layer, layer 1, only Home on its
        // first key.
        let mut keymap = vec![vec![TRANSPARENT; KEYS_PER_LAYER]; LAYERS];
        keymap[0][..3].copy_from_slice(&[0x04, 0x05, 0x06]);
        keymap[1][0] = 0x4A;
        let layers = Layers { keymap, default: 1, active: vec![1] };
        assert_eq!(layers.base()[..3], [0x4A, 0x05, 0x06]);
        let status = layers.status();
        assert_eq!((status.profiles, status.active), (vec![1, 2], 2));
    }

    #[test]
    fn a_held_layer_goes_off_with_the_last_input_holding_it_if_neuron_put_it_on() {
        let mut holds = LayerHolds::default();
        holds.press("defy", 2);
        holds.engaged("defy", 2);
        holds.press("defy", 2);
        assert!(!holds.release("defy", 2), "another input holds it");
        assert!(holds.release("defy", 2));
        // The keyboard missed it: still Neuron's, done again with the next release.
        holds.press("defy", 2);
        assert!(holds.release("defy", 2));
        holds.disown("defy", Some(2));
        assert!(!holds.release("defy", 2), "a release without a press");
        // On before the press: it stays on.
        holds.press("defy", 4);
        assert!(!holds.release("defy", 4));
        // Moved or toggled while held: the release leaves it alone.
        holds.press("defy", 2);
        holds.engaged("defy", 2);
        holds.disown("defy", None);
        assert!(!holds.release("defy", 2));
        // A release the keyboard could not get, with the press counted: the next press starts over.
        holds.press("defy", 2);
        assert!(!holds.release("defy", 2));
        holds.press("defy", 2);
        holds.engaged("defy", 2);
        assert!(holds.release("defy", 2));
        // Moved while one input held it, then engaged again by another: the last release lets go.
        holds.disown("defy", Some(2));
        holds.press("defy", 2);
        holds.engaged("defy", 2);
        holds.disown("defy", None);
        holds.press("defy", 2);
        holds.engaged("defy", 2);
        assert!(!holds.release("defy", 2));
        assert!(holds.release("defy", 2));
        holds.disown("defy", Some(2));
        assert!(holds.0.is_empty());
    }
}
