//! Neuron's own layer on the Dygma Defy, the last of its ten. In it, every key sends a key no other
//! one sends (`neuron_devices::defy::neuron_layer`), so that Neuron tells them all apart and can
//! give each one an action: the Defy's four Shift keys, and the keys the keyboard handled itself
//! (layer keys, superkeys). Neuron writes it only when the user asks, moves the keyboard to it while
//! it runs (`layer.moveTo`, which writes nothing), and back to the layer it used before when it
//! quits.
//!
//! On the Defy, the layer in effect is the one activated last, and a key is looked up on the layers
//! below only where it is transparent: Neuron's layer has no transparent key, so nothing below it
//! shows through, and holds no layer key, so the keyboard stays on it.

use std::time::Duration;

use neuron_core::{DeviceModel, Signal};
use neuron_devices::defy::{self, KEYS_PER_LAYER, Keymap, LAYERS, NO_KEY, TRANSPARENT, is_key, neuron_layer};

use crate::config::{Config, OnboardProfile};
use crate::defy::{FocusPort, find_port};
use crate::onboard::{OnboardStatus, SetupItem, ids};

/// Neuron's layer, numbered from 1 as the keyboard's software does: the last one.
const SLOT: u8 = LAYERS as u8;
const LAST: usize = LAYERS - 1;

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
    /// Reads the keyboard's layers. Neuron's layer needs the keyboard's own ten layers only
    /// (`keymap.onlyCustom`), whose numbers are those of its software.
    pub(crate) fn read(port: &mut FocusPort) -> Result<Layers, String> {
        if ask(port, "keymap.onlyCustom")?.trim() != "1" {
            return Err("the keyboard also uses its built-in layers (keymap.onlyCustom)".into());
        }
        let keymap = Keymap::parse(&ask(port, "keymap.custom")?).ok_or("unreadable keymap")?.layers;
        if keymap.len() != LAYERS {
            return Err(format!("the keyboard has {} layers, not {LAYERS}", keymap.len()));
        }
        let (default, active) = state(port)?;
        Ok(Layers { keymap, default, active })
    }

    /// The layer in effect: the only active one. With several, the firmware does not say which one
    /// was activated last, which is the one in effect: the highest is a guess.
    pub(crate) fn in_effect(&self) -> usize {
        in_effect(&self.active, self.default)
    }

    /// Neuron's layer for the keyboard's default layer, and the inputs it adds.
    fn neuron(&self) -> Result<(Vec<u16>, DeviceModel), String> {
        let (layer, inputs) = neuron_layer(&self.keymap[self.default])?;
        Ok((layer, DeviceModel { name: "Dygma Defy".into(), inputs }))
    }

    /// The keys to draw and route by: those of Neuron's layer once it is on the keyboard, else
    /// those of the default layer.
    pub(crate) fn keys(&self) -> &[u16] {
        match self.neuron() {
            Ok((layer, _)) if self.keymap[LAST] == layer => &self.keymap[LAST],
            _ => &self.keymap[self.default],
        }
    }

    /// The keyboard's layers as the device page shows them, with the keys Neuron's layer changes:
    /// what each one does in the layer in effect, and what it does on the default layer.
    pub(crate) fn status(&self) -> Option<OnboardStatus> {
        let (layer, model) = self.neuron().ok()?;
        let in_effect = self.in_effect();
        let ready = in_effect == LAST && self.keymap[LAST] == layer;
        let items = (model.inputs.into_iter())
            .filter_map(|input| {
                let Some(Signal::Key(key)) = input.signal else { return None };
                let position = layer.iter().position(|&code| code == key.0)?;
                Some(SetupItem {
                    input: input.id,
                    ready,
                    current: describe(self.keymap[in_effect][position]),
                    role: Some(describe(self.keymap[self.default][position])),
                })
            })
            .collect();
        let held = (0..LAYERS).filter(|&n| !empty(&self.keymap[n])).map(|n| n as u8 + 1).collect();
        Some(OnboardStatus { slots: SLOT, profiles: held, active: self.in_effect() as u8 + 1, owned: false, items })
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

fn in_effect(active: &[usize], default: usize) -> usize {
    active.iter().copied().max().unwrap_or(default)
}

/// Whether a layer holds nothing: every key transparent.
fn empty(layer: &[u16]) -> bool {
    (0..KEYS_PER_LAYER).filter(|&p| is_key(p)).all(|p| layer[p] == TRANSPARENT)
}

/// Kaleidoscope's keys that engage a layer while held, from layer 0 on.
const LAYER_SHIFTS: std::ops::Range<u16> = 17450..17460;

/// What a key does, as the device page names it (`Action::describe` for the Razer mice).
fn describe(code: u16) -> String {
    match (code, defy::signal(code)) {
        (_, Some(signal)) => signal.to_string(),
        (TRANSPARENT, _) => "transparent".into(),
        (NO_KEY, _) => "disabled".into(),
        // Numbered from 1, as the keyboard's software does.
        _ if LAYER_SHIFTS.contains(&code) => format!("layer_shift:{}", code - LAYER_SHIFTS.start + 1),
        _ => "keyboard".into(),
    }
}

/// Whether the last layer still looks like Neuron's: no key shows the layers below, and the keys
/// Neuron gave a spare key still send theirs. A layer made there since with the keyboard's software
/// is not Neuron's to change, use or delete.
fn holds_neuron_layer(layer: &[u16], kept: &OnboardProfile) -> bool {
    let spares = kept.model.iter().flat_map(|model| &model.inputs).filter_map(|input| match input.signal {
        Some(Signal::Key(key)) => Some(key.0),
        _ => None,
    });
    !(0..KEYS_PER_LAYER).any(|p| is_key(p) && layer[p] == TRANSPARENT) && { spares }.all(|spare| layer.contains(&spare))
}

/// Whether `device` is a Dygma keyboard, whose layer Neuron keeps here.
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

/// Writes `layer` as the last one, the others as they are, and checks the keyboard kept it all.
fn write_last(port: &mut FocusPort, keymap: &[Vec<u16>], layer: &[u16]) -> Result<(), String> {
    let mut codes: Vec<u16> = keymap[..LAST].concat();
    codes.extend_from_slice(layer);
    let args: Vec<String> = codes.iter().map(u16::to_string).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    port.request_within("keymap.custom", &args, Duration::from_secs(10)).map_err(|e| format!("keymap.custom: {e}"))?;
    let written = Keymap::parse(&ask(port, "keymap.custom")?).ok_or("unreadable keymap")?.layers;
    if written.concat() != codes {
        return Err("the keyboard did not keep its layers as written".into());
    }
    Ok(())
}

/// Writes Neuron's layer in the keyboard's last layer, or brings it up to date, and moves the
/// keyboard to it. A layer there that is not Neuron's is replaced only with `replace`.
pub(crate) fn prepare(device: &str, config: &Config, replace: bool) -> Result<(), String> {
    let mut port = open(device)?;
    let layers = Layers::read(&mut port)?;
    if layers.default == LAST {
        return Err(format!("the keyboard starts on layer {SLOT}, which Neuron needs"));
    }
    let (layer, model) = layers.neuron()?;
    let recorded = config.load_onboard_profile(device).map_err(text)?.is_some_and(|kept| kept.slot == SLOT);
    if !recorded && !replace && !empty(&layers.keymap[LAST]) {
        return Err(format!("layer {SLOT} is not Neuron's"));
    }
    if layers.keymap[LAST] != layer {
        write_last(&mut port, &layers.keymap, &layer)?;
    }
    // Recorded once complete: after a failure, the next attempt starts over.
    let current = layers.in_effect();
    let previous = if current == LAST { layers.default } else { current };
    let kept = OnboardProfile { slot: SLOT, previous: Some(previous as u8 + 1), model: Some(model) };
    config.save_onboard_profile(device, Some(kept)).map_err(text)?;
    move_to(&mut port, LAST)
}

/// Moves the keyboard to Neuron's layer, remembering the layer it used. A layer that no longer
/// looks like Neuron's is forgotten instead.
pub(crate) fn enter(device: &str, config: &Config) -> Result<(), String> {
    let Some(mut kept) = config.load_onboard_profile(device).map_err(text)? else { return Ok(()) };
    let mut port = open(device)?;
    let layers = Layers::read(&mut port)?;
    if !holds_neuron_layer(&layers.keymap[LAST], &kept) {
        return config.save_onboard_profile(device, None).map_err(text);
    }
    if layers.active == [LAST] {
        return Ok(());
    }
    kept.previous = Some(layers.in_effect() as u8 + 1);
    config.save_onboard_profile(device, Some(kept)).map_err(text)?;
    move_to(&mut port, LAST)
}

/// Moves the keyboard back to the layer it used before Neuron's, unless the user picked another one
/// since.
pub(crate) fn leave(device: &str, config: &Config) -> Result<(), String> {
    let Some(kept) = config.load_onboard_profile(device).map_err(text)? else { return Ok(()) };
    let mut port = open(device)?;
    let (default, active) = state(&mut port)?;
    if in_effect(&active, default) != LAST {
        return Ok(());
    }
    let previous = kept.previous.map(|n| usize::from(n).saturating_sub(1));
    let back = previous.filter(|&n| n != LAST).unwrap_or(if default == LAST { 0 } else { default });
    move_to(&mut port, back)
}

/// Empties Neuron's layer, after moving the keyboard back to the layer it used before.
pub(crate) fn remove(device: &str, config: &Config) -> Result<(), String> {
    let Some(kept) = config.load_onboard_profile(device).map_err(text)? else { return Ok(()) };
    leave(device, config)?;
    let mut port = open(device)?;
    let layers = Layers::read(&mut port)?;
    if !holds_neuron_layer(&layers.keymap[LAST], &kept) {
        config.save_onboard_profile(device, None).map_err(text)?;
        return Err(format!("layer {SLOT} is no longer Neuron's: it stays"));
    }
    if layers.in_effect() == LAST {
        return Err("the keyboard still uses Neuron's layer".into());
    }
    write_last(&mut port, &layers.keymap, &[TRANSPARENT; KEYS_PER_LAYER])?;
    config.save_onboard_profile(device, None).map_err(text)
}

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layer_in_effect_is_the_only_active_one() {
        assert_eq!(in_effect(&[9], 0), 9);
        assert_eq!(in_effect(&[], 0), 0);
        assert_eq!(in_effect(&[0, 2], 0), 2);
    }

    #[test]
    fn keys_are_named_as_the_device_page_shows_them() {
        assert_eq!(describe(11), "key:h");
        assert_eq!(describe(TRANSPARENT), "transparent");
        assert_eq!(describe(NO_KEY), "disabled");
        assert_eq!(describe(17452), "layer_shift:3");
        assert_eq!(describe(53983), "keyboard");
    }
}
