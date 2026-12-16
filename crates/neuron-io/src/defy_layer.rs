//! The Dygma Defy's own layers: read and written by the keymap editor, switched when routing starts
//! and stops (`config::Switching`), and engaged by `layer` commands. Only the editor's save writes
//! to the keyboard's memory: the layer commands (`layer.moveTo`, `layer.activate`) do not.
//!
//! On the Defy, the layer in effect is the one activated last, and a key is looked up on the layers
//! below only where it is transparent.

use std::collections::HashMap;
use std::time::Duration;

use neuron_core::LayerMode;
use neuron_devices::defy::{self, Keymap, KeymapKey, LAYERS, Superkey, TRANSPARENT, is_key};
use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::defy::{Endpoint, FocusPort, find_port};
use crate::onboard::{OnboardStatus, ids};
use crate::service::RemoteEdge;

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
        self.through(&[self.default])
    }

    /// Layer `n` as the keyboard plays it on top of the layers on now, for the profile editor to
    /// draw: as it plays the layer it is on, and a layer a key engages from there. A key
    /// transparent there is the key of the layers on below, the highest first (their order is a
    /// guess, as for `in_effect`).
    pub(crate) fn played(&self, n: usize) -> Vec<u16> {
        let below = self.active.iter().rev().copied().filter(|&layer| layer != n);
        self.through(&std::iter::once(n).chain(below).collect::<Vec<_>>())
    }

    /// Each key as the `layers` play it, the first on top: a key transparent on all of them is
    /// layer 0's, where the firmware falls back (`Layer_::updateActiveLayers`).
    fn through(&self, layers: &[usize]) -> Vec<u16> {
        (0..self.keymap[0].len())
            .map(|p| layers.iter().chain([&0]).map(|&layer| self.keymap[layer][p]).find(|&key| key != TRANSPARENT))
            .map(|key| key.unwrap_or(TRANSPARENT))
            .collect()
    }

    /// The layers as the device page picks from them: all of them, numbered from 1. One that holds
    /// nothing plays layer 0's keys: the firmware falls back to layer 0 for a key transparent on
    /// every active layer.
    pub(crate) fn status(&self) -> OnboardStatus {
        OnboardStatus {
            slots: LAYERS as u8,
            profiles: (1..=LAYERS as u8).collect(),
            active: self.in_effect() as u8 + 1,
            items: Vec::new(),
            buttons: Vec::new(),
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

/// Whether `device` is a Dygma keyboard.
pub fn is_dygma(device: &str) -> bool {
    ids(device).is_ok_and(|(vendor, _)| vendor == defy::VENDOR_ID)
}

/// Whether `device` is a Dygma Defy, whose positions the keymap editor draws and writes.
pub(crate) fn is_defy(device: &str) -> bool {
    ids(device).is_ok_and(|(vendor, product)| vendor == defy::VENDOR_ID && defy::DEFY_PRODUCT_IDS.contains(&product))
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

/// A key the user changed in the keymap editor: its layer (from 1) and position, the key read
/// there, and the key to write.
#[derive(Clone, Debug, Deserialize)]
pub struct KeyChange {
    pub layer: u8,
    pub position: usize,
    pub was: KeymapKey,
    pub key: KeymapKey,
}

/// Reads the keyboard's layers for the keymap editor, and the superkeys and macros its keys can
/// play.
pub(crate) fn keymap(device: &str) -> Result<KeymapStatus, String> {
    read_status(&mut open(device)?)
}

fn read_status(port: &mut FocusPort) -> Result<KeymapStatus, String> {
    let layers = Layers::read(port)?;
    Ok(KeymapStatus {
        layers: (layers.keymap.iter())
            .map(|layer| layer.iter().map(|&code| KeymapKey::from_code(code)).collect())
            .collect(),
        default: layers.default as u8 + 1,
        superkeys: defy::superkeys(&ask(port, "superkeys.map")?),
        macros: defy::macros(&ask(port, "macros.map")?),
    })
}

/// Writes the keys the user changed in the keymap editor, the others as the keyboard holds them,
/// and checks the keyboard kept them; returns the layers as it holds them then. The keymap as it
/// was goes to the configuration folder's backups first. A key that changed on the keyboard since
/// the editor read it, in Bazecor for instance, is not overwritten: nothing is written.
pub(crate) fn save_keys(device: &str, config: &Config, changes: &[KeyChange]) -> Result<KeymapStatus, String> {
    let mut port = open(device)?;
    let layers = Layers::read(&mut port)?;
    let keymap = changed(&layers.keymap, changes)?;
    if keymap != layers.keymap {
        let before: Vec<String> = layers.keymap.concat().iter().map(u16::to_string).collect();
        config.save_backup("defy-keymap", &format!("{}\n", before.join(" "))).map_err(|e| format!("backup: {e}"))?;
        write_keymap(&mut port, &keymap)?;
    }
    read_status(&mut port)
}

/// `keymap`, as the keyboard holds it now, with the user's `changes`.
fn changed(keymap: &[Vec<u16>], changes: &[KeyChange]) -> Result<Vec<Vec<u16>>, String> {
    let mut keymap = keymap.to_vec();
    for change in changes {
        let n = usize::from(change.layer)
            .checked_sub(1)
            .filter(|&n| n < keymap.len())
            .ok_or_else(|| format!("the keyboard has no layer {}", change.layer))?;
        if !is_key(change.position) {
            return Err(format!("position {} is no key of the keyboard", change.position));
        }
        let (now, code) = (keymap[n][change.position], change.key.code()?);
        // Holding the new key already is a save tried again.
        if now != code && KeymapKey::from_code(now) != change.was {
            return Err(format!(
                "a key of layer {} changed on the keyboard since it was read: cancel to read it again",
                change.layer
            ));
        }
        keymap[n][change.position] = code;
    }
    Ok(keymap)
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
    remote: bool,
    // Keep the pin if a physical input outlasts the remote one.
    endpoint: Option<Endpoint>,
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
        // An unmatched physical release cannot consume the remote owner's count.
        if held.count == u32::from(held.remote) {
            return false;
        }
        held.count -= 1;
        let disengage = held.count == 0 && held.ours;
        if held.count == 0 && !held.ours {
            self.0.remove(&key);
        }
        disengage
    }

    /// `layer` (every layer, with `None`) is no longer Neuron's to disengage: Neuron did, or a
    /// toggle or a move changed it since. The inputs still holding it engage it again only if it
    /// is off when another one presses.
    pub(crate) fn disown(&mut self, device: &str, layer: Option<usize>) {
        self.0.retain(|(held_on, n), held| {
            if held_on == device && layer.is_none_or(|layer| layer == *n) {
                held.ours = false;
            }
            held.count > 0 || held.ours
        });
    }
}

/// Carries out a `layer` command (`DeviceCommand::Layer`) on the keyboard `device`, for a press or
/// the release of an input holding the layer; refused while the keyboard also uses its built-in
/// layers. Nothing is written to the keyboard's memory.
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
    // Opened to engage a layer, once the keyboard uses its own layers only: else the number names
    // another one.
    let engage = || {
        let mut port = open(device)?;
        custom_layers(&mut port)?;
        Ok::<_, String>(port)
    };
    match (mode, release) {
        (LayerMode::Hold, false) => {
            holds.press(device, n);
            let held = holds.0.get_mut(&(device.into(), n)).expect("just pressed");
            let (mut port, endpoint) = hold_port(device, Some(held), true)?;
            held.endpoint = endpoint;
            // Off, even while other inputs hold it: a toggle or a move turned it off since.
            if !state(&mut port)?.1.contains(&n) {
                switch(&mut port, "layer.activate", n)?;
                holds.engaged(device, n);
            }
        }
        (LayerMode::Hold, true) => {
            if holds.release(device, n) {
                disengage(device, holds, n, true)?;
            }
        }
        (LayerMode::Toggle, false) => {
            let mut port = engage()?;
            let command = if state(&mut port)?.1.contains(&n) { "layer.deactivate" } else { "layer.activate" };
            switch(&mut port, command, n)?;
            holds.disown(device, Some(n));
        }
        (LayerMode::MoveTo, false) => {
            switch(&mut engage()?, "layer.moveTo", n)?;
            holds.disown(device, None);
        }
        (LayerMode::OneShot, _) => return Err("a keyboard layer is held, toggled or moved to".into()),
        _ => {}
    }
    Ok(())
}

// A physical press can precede a remote one. Capture the endpoint before
// either kind of press can activate a layer and keep it through failed releases.
fn check_endpoint(held: Option<&Held>, endpoint: &Endpoint) -> Result<(), String> {
    if held.and_then(|h| h.endpoint.as_ref()).is_some_and(|pin| pin != endpoint) {
        return Err("Le Defy a changé de connexion.".into());
    }
    Ok(())
}

fn hold_port(device: &str, held: Option<&Held>, present: bool) -> Result<(FocusPort, Option<Endpoint>), String> {
    if !present {
        return Err("Defy indisponible.".into());
    }
    let (mut port, endpoint) = if is_defy(device) {
        let endpoint = Endpoint::unique(ids(device)?.1)?;
        check_endpoint(held, &endpoint)?;
        (endpoint.open()?, Some(endpoint))
    } else {
        (open(device)?, None)
    };
    custom_layers(&mut port)?;
    Ok((port, endpoint))
}

fn disengage(device: &str, holds: &mut LayerHolds, n: usize, present: bool) -> Result<(), String> {
    let Some(held) = holds.0.get(&(device.into(), n)) else { return Ok(()) };
    if held.count != 0 || !held.ours {
        return Ok(());
    }
    let (mut port, _) = hold_port(device, Some(held), present)?;
    switch(&mut port, "layer.deactivate", n)?;
    holds.disown(device, Some(n));
    Ok(())
}

pub(crate) fn remote_hold(
    device: &str,
    holds: &mut LayerHolds,
    layer: u8,
    edge: RemoteEdge,
    present: bool,
) -> Result<(), String> {
    if !(1..=LAYERS as u8).contains(&layer) {
        return Err(format!("the keyboard has no layer {layer}"));
    }
    let n = usize::from(layer) - 1;
    let key = (device.to_string(), n);
    match edge {
        RemoteEdge::Press => {
            let (mut port, endpoint) = hold_port(device, holds.0.get(&key), present)?;
            let active = state(&mut port)?.1.contains(&n);
            let held = holds.0.entry(key).or_default();
            held.count += 1;
            held.remote = true;
            held.endpoint = endpoint;
            if !active {
                // Arm cleanup before sending. Even a lost acknowledgement must
                // balance a possible activation on this exact keyboard.
                held.ours = true;
                switch(&mut port, "layer.activate", n)?;
            }
        }
        RemoteEdge::Release => {
            let Some(held) = holds.0.get_mut(&key).filter(|h| h.remote) else { return Ok(()) };
            held.remote = false;
            if holds.release(device, n) {
                disengage(device, holds, n, present)?;
            }
        }
        RemoteEdge::Retry => disengage(device, holds, n, present)?,
    }
    Ok(())
}

/// What each macro the keyboard `device` holds types, numbered from 1 in this order.
pub(crate) fn macros(device: &str) -> Result<Vec<Vec<KeymapKey>>, String> {
    Ok(defy::macros(&ask(&mut open(device)?, "macros.map")?))
}

/// Plays macro `number` (from 1) of the keyboard `device` (`DeviceCommand::Macro`): the keyboard
/// types it, and answers once it has. Its macros are read first, in about 50 ms: for a macro it
/// does not hold, the firmware plays from elsewhere in its memory, what earlier macros left there
/// included. Nothing is written to the keyboard's memory.
pub(crate) fn play_macro(device: &str, number: u8) -> Result<(), String> {
    let mut port = open(device)?;
    let held = defy::macros(&ask(&mut port, "macros.map")?).len();
    if !(1..=held).contains(&usize::from(number)) {
        return Err(format!("the keyboard has no macro {number}"));
    }
    // Bazecor's macro 1 is the firmware's macro 0.
    port.request_within("macros.trigger", &[&(number - 1).to_string()], Duration::from_secs(10))
        .map_err(|e| format!("macros.trigger: {e}"))?;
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
    use neuron_devices::defy::KEYS_PER_LAYER;

    #[test]
    fn a_physical_hold_does_not_transfer_to_another_defy_on_the_same_port() {
        let mut holds = LayerHolds::default();
        let id = "35ef:0012";
        let key = (id.to_string(), 1);
        holds.press(id, 1);
        holds.0.get_mut(&key).unwrap().endpoint = Some(Endpoint::test_port("A"));
        holds.engaged(id, 1);
        assert!(check_endpoint(holds.0.get(&key), &Endpoint::test_port("B")).is_err());
        assert!(holds.release(id, 1));
        assert!(disengage(id, &mut holds, 1, false).is_err());
        assert!(check_endpoint(holds.0.get(&key), &Endpoint::test_port("B")).is_err());
        assert!(check_endpoint(holds.0.get(&key), &Endpoint::test_port("A")).is_ok());
    }

    #[test]
    fn remote_cleanup_never_releases_another_input_or_uses_a_missing_port() {
        let mut holds = LayerHolds::default();
        let id = "35ef:0012";
        holds.press(id, 1);
        holds.engaged(id, 1);
        let key = (id.to_string(), 1);
        // A failed preflight has not counted a remote press.
        remote_hold(id, &mut holds, 2, RemoteEdge::Release, false).unwrap();
        assert_eq!(holds.0[&key].count, 1);
        holds.press(id, 1);
        holds.0.get_mut(&key).unwrap().remote = true;
        remote_hold(id, &mut holds, 2, RemoteEdge::Release, false).unwrap();
        remote_hold(id, &mut holds, 2, RemoteEdge::Retry, false).unwrap();
        assert_eq!(holds.0[&key].count, 1);
        let held = holds.0.get_mut(&key).unwrap();
        held.remote = true;
        held.endpoint = Some(Endpoint::test_port("A"));
        assert!(!holds.release(id, 1));
        assert_eq!(holds.0[&key].count, 1);
        for edge in [RemoteEdge::Release, RemoteEdge::Retry] {
            assert!(remote_hold(id, &mut holds, 2, edge, false).is_err());
            assert_eq!(holds.0[&key].count, 0);
        }
        holds.disown(id, None);
        remote_hold(id, &mut holds, 2, RemoteEdge::Retry, false).unwrap();
        assert!(holds.0.is_empty());
    }

    #[test]
    fn a_save_changes_only_the_keys_the_user_changed() {
        let a = |code| KeymapKey::from_code(code);
        let change = |position, was, key| KeyChange { layer: 2, position, was: a(was), key: a(key) };
        // Layer 2 holds A at 0 and B at 1; the editor read B as C before Bazecor changed it.
        let mut keymap = vec![vec![TRANSPARENT; KEYS_PER_LAYER]; LAYERS];
        keymap[1][..2].copy_from_slice(&[0x04, 0x05]);
        let saved = changed(&keymap, &[change(0, 0x04, 0x1D)]).unwrap();
        assert_eq!(saved[1][..2], [0x1D, 0x05], "B stays as Bazecor left it");
        assert!(changed(&keymap, &[change(1, 0x06, 0x1D)]).is_err(), "B changed since it was read");
        // A save tried again finds its key there already.
        assert_eq!(changed(&saved, &[change(0, 0x04, 0x1D)]).unwrap(), saved);
        // Layers and positions the keyboard does not have.
        assert!(changed(&keymap, &[KeyChange { layer: 11, ..change(0, 0x04, 0x1D) }]).is_err());
        assert!(changed(&keymap, &[change(7, 0, 0x1D)]).is_err(), "position 7 is no key");
        assert!(changed(&keymap, &[change(80, 0, 0x1D)]).is_err());
    }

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
        keymap[2][1] = 0x3A;
        let layers = Layers { keymap, default: 1, active: vec![1] };
        assert_eq!(layers.base()[..3], [0x4A, 0x05, 0x06]);
        // Layer 2 sends F1 on its second key, the default layer's Home and layer 0's C around it.
        assert_eq!(layers.played(2)[..3], [0x4A, 0x3A, 0x06]);
        // Moved to layer 2 alone, the keyboard plays layer 0's A through it, not the default's Home.
        let alone = Layers { keymap: layers.keymap.clone(), default: 1, active: vec![2] };
        assert_eq!(alone.played(2)[..3], [0x04, 0x3A, 0x06]);
        assert_eq!(alone.base()[..3], [0x4A, 0x05, 0x06], "the default layer as the keyboard starts on it");
        let status = layers.status();
        assert_eq!((status.profiles.len(), status.active), (LAYERS, 2), "empty layers too");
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
