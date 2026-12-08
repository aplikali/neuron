//! Neuron's own layer on the Dygma Defy, the last of its ten. In it, every key sends a key no other
//! one sends (`neuron_devices::defy::neuron_layer`), so that Neuron tells them all apart and can
//! give each one an action: the Defy's four Shift keys, and the keys the keyboard handled itself
//! (layer keys, superkeys). Neuron writes it only when the user asks, moves the keyboard to it while
//! it runs (`layer.moveTo`, which writes nothing), and back to the layer it used before when it
//! quits.
//!
//! On the Defy, the layer in effect is the one activated last, and a key is looked up on the layers
//! below only where it is transparent: Neuron's layer has no transparent key, so nothing below it
//! shows through, and holds no layer key, so the keyboard stays on it. Its keys stand for the layer
//! keys of the default layer instead: Neuron asks the keyboard to engage their layers (`command`),
//! on top of its own, so that their transparent keys still tell the others apart.

use std::collections::HashMap;
use std::time::Duration;

use neuron_core::{DeviceId, DeviceModel, LayerMode, Signal};
use neuron_devices::defy::{
    self, KEYS_PER_LAYER, Keymap, LAYERS, NO_KEY, TRANSPARENT, is_key, layer_key, neuron_layer,
};

use crate::config::{Config, OnboardProfile};
use crate::defy::{FocusPort, find_port};
use crate::onboard::{OnboardStatus, SetupItem, ids};

/// Neuron's layer, numbered from 1 as the keyboard's software does: the last one.
const SLOT: u8 = LAYERS as u8;
const LAST: usize = LAYERS - 1;

/// What Neuron reads of the keyboard's layers.
pub(crate) struct Layers {
    /// The keyboard (`35ef:0012`).
    pub device: DeviceId,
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
    pub(crate) fn read(port: &mut FocusPort, device: &str) -> Result<Layers, String> {
        custom_layers(port)?;
        let keymap = Keymap::parse(&ask(port, "keymap.custom")?).ok_or("unreadable keymap")?.layers;
        if keymap.len() != LAYERS {
            return Err(format!("the keyboard has {} layers, not {LAYERS}", keymap.len()));
        }
        let (default, active) = state(port)?;
        Ok(Layers { device: DeviceId::new(device), keymap, default, active })
    }

    /// The layer in effect: the only active one. With several, the firmware does not say which one
    /// was activated last, which is the one in effect. Neuron's layer is never it then: Neuron
    /// engages the others on top of it. Else the highest is a guess.
    pub(crate) fn in_effect(&self, kept: Option<&OnboardProfile>) -> usize {
        in_effect(&self.active, self.default, self.holds_neuron_layer(kept))
    }

    /// The default layer as the keyboard plays it: a key transparent there is layer 0's.
    fn base(&self) -> Vec<u16> {
        let (default, first) = (&self.keymap[self.default], &self.keymap[0]);
        default.iter().zip(first).map(|(&key, &below)| if key == TRANSPARENT { below } else { key }).collect()
    }

    /// Neuron's layer for the keyboard's default layer, and the inputs it adds.
    fn neuron(&self) -> Result<(Vec<u16>, DeviceModel), String> {
        let (layer, inputs) = neuron_layer(&self.base(), &self.device)?;
        Ok((layer, DeviceModel { name: "Dygma Defy".into(), inputs }))
    }

    /// Whether the last layer is Neuron's: exactly the one Neuron wrote there, or the one it would
    /// write now. A layer changed since with the keyboard's software is not Neuron's to change, use
    /// or delete.
    fn holds_neuron_layer(&self, kept: Option<&OnboardProfile>) -> bool {
        let last = &self.keymap[LAST];
        kept.and_then(|kept| kept.layer.as_ref()) == Some(last) || self.neuron().is_ok_and(|(layer, _)| *last == layer)
    }

    /// The keys to draw and route by: those of Neuron's layer once it is on the keyboard, else
    /// those of the default layer.
    pub(crate) fn keys(&self, kept: Option<&OnboardProfile>) -> Vec<u16> {
        if self.holds_neuron_layer(kept) { self.keymap[LAST].clone() } else { self.base() }
    }

    /// The keyboard's layers as the device page shows them, with the keys Neuron's layer changes:
    /// what each one does in the layer in effect, and what it does on the default layer. A key is
    /// ready once the keyboard uses Neuron's layer for its default layer, and Neuron's record says
    /// what it stands for there.
    pub(crate) fn status(&self, kept: Option<&OnboardProfile>) -> Option<OnboardStatus> {
        let (layer, model) = self.neuron().ok()?;
        let kept = kept.filter(|kept| kept.slot == SLOT);
        let in_effect = self.in_effect(kept);
        let base = self.base();
        let ready = in_effect == LAST
            && self.keymap[LAST] == layer
            && kept.and_then(|kept| kept.model.as_ref()) == Some(&model);
        let items = (model.inputs.into_iter())
            .filter_map(|input| {
                let Some(Signal::Key(key)) = input.signal else { return None };
                let position = layer.iter().position(|&code| code == key.0)?;
                Some(SetupItem {
                    input: input.id,
                    ready,
                    current: describe(self.keymap[in_effect][position]),
                    role: Some(describe(base[position])),
                    sends: input.signal,
                })
            })
            .collect();
        let held = (0..LAYERS).filter(|&n| !empty(&self.keymap[n])).map(|n| n as u8 + 1).collect();
        let owned = kept.is_some() && self.holds_neuron_layer(kept);
        Some(OnboardStatus { slots: SLOT, profiles: held, active: in_effect as u8 + 1, owned, items })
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

/// The layer in effect among the `active` ones: the highest, or the highest above Neuron's layer
/// when the last layer is Neuron's (`neuron`).
fn in_effect(active: &[usize], default: usize, neuron: bool) -> usize {
    let above = active.iter().copied().filter(|&n| !neuron || n != LAST).max();
    above.or(active.iter().copied().max()).unwrap_or(default)
}

/// Whether a layer holds nothing: every key transparent.
fn empty(layer: &[u16]) -> bool {
    (0..KEYS_PER_LAYER).filter(|&p| is_key(p)).all(|p| layer[p] == TRANSPARENT)
}

/// What a key does, as the device page names it (`Action::describe` for the Razer mice). Layers
/// are numbered from 1, as the keyboard's software does.
fn describe(code: u16) -> String {
    match (code, defy::signal(code), layer_key(code)) {
        (_, Some(signal), _) => signal.to_string(),
        (TRANSPARENT, ..) => "transparent".into(),
        (NO_KEY, ..) => "disabled".into(),
        (.., Some((layer, LayerMode::Toggle))) => format!("layer_lock:{layer}"),
        (.., Some((layer, LayerMode::MoveTo))) => format!("layer_move:{layer}"),
        (.., Some((layer, _))) => format!("layer_shift:{layer}"),
        _ => "keyboard".into(),
    }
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
    let layers = Layers::read(&mut port, device)?;
    if layers.default == LAST {
        return Err(format!("the keyboard starts on layer {SLOT}, which Neuron needs"));
    }
    let (layer, model) = layers.neuron()?;
    let kept = config.load_onboard_profile(device).map_err(text)?.filter(|kept| kept.slot == SLOT);
    if !replace && !empty(&layers.keymap[LAST]) && !layers.holds_neuron_layer(kept.as_ref()) {
        // Changed since Neuron wrote it: forgotten, so that the device page asks before replacing.
        if kept.is_some() {
            config.save_onboard_profile(device, None).map_err(text)?;
        }
        return Err(format!("layer {SLOT} holds keys that are not Neuron's"));
    }
    if layers.keymap[LAST] != layer {
        write_last(&mut port, &layers.keymap, &layer)?;
    }
    // Recorded once complete: after a failure, the next attempt starts over. On Neuron's layer
    // already, the layer to go back to stays the one recorded.
    let previous = if layers.active.contains(&LAST) {
        kept.as_ref().and_then(|kept| kept.previous).unwrap_or(layers.default as u8 + 1)
    } else {
        layers.in_effect(None) as u8 + 1
    };
    let kept = OnboardProfile { slot: SLOT, previous: Some(previous), model: Some(model), layer: Some(layer) };
    config.save_onboard_profile(device, Some(kept)).map_err(text)?;
    move_to(&mut port, LAST)
}

/// Moves the keyboard to Neuron's layer, remembering the layer it used. A layer that is no longer
/// Neuron's is forgotten instead. Returns whether the keyboard is on Neuron's layer.
pub(crate) fn enter(device: &str, config: &Config) -> Result<bool, String> {
    let Some(mut kept) = config.load_onboard_profile(device).map_err(text)? else { return Ok(false) };
    let mut port = open(device)?;
    let layers = Layers::read(&mut port, device)?;
    if !layers.holds_neuron_layer(Some(&kept)) {
        return config.save_onboard_profile(device, None).map(|_| false).map_err(text);
    }
    if layers.active.contains(&LAST) {
        return Ok(true);
    }
    kept.previous = Some(layers.in_effect(None) as u8 + 1);
    kept.layer = Some(layers.keymap[LAST].clone());
    config.save_onboard_profile(device, Some(kept)).map_err(text)?;
    move_to(&mut port, LAST).map(|_| true)
}

/// Moves the keyboard back to the layer it used before Neuron's, unless the user picked another one
/// since.
pub(crate) fn leave(device: &str, config: &Config) -> Result<(), String> {
    let Some(kept) = config.load_onboard_profile(device).map_err(text)? else { return Ok(()) };
    leave_on(&mut open(device)?, &kept)
}

fn leave_on(port: &mut FocusPort, kept: &OnboardProfile) -> Result<(), String> {
    // Also with layers engaged on top of Neuron's.
    let (default, active) = state(port)?;
    if !active.contains(&LAST) {
        return Ok(());
    }
    let previous = kept.previous.map(|n| usize::from(n).saturating_sub(1));
    let back = previous.filter(|&n| n != LAST).unwrap_or(if default == LAST { 0 } else { default });
    move_to(port, back)
}

/// Empties Neuron's layer, after moving the keyboard back to the layer it used before. The
/// keyboard's default layer is never emptied: it would start on nothing.
pub(crate) fn remove(device: &str, config: &Config) -> Result<(), String> {
    let Some(kept) = config.load_onboard_profile(device).map_err(text)? else { return Ok(()) };
    let mut port = open(device)?;
    let layers = Layers::read(&mut port, device)?;
    if !layers.holds_neuron_layer(Some(&kept)) {
        config.save_onboard_profile(device, None).map_err(text)?;
        return Err(format!("layer {SLOT} holds keys that are not Neuron's: it stays"));
    }
    if layers.default == LAST {
        return Err(format!("the keyboard starts on layer {SLOT}: it stays"));
    }
    leave_on(&mut port, &kept)?;
    write_last(&mut port, &layers.keymap, &[TRANSPARENT; KEYS_PER_LAYER])?;
    config.save_onboard_profile(device, None).map_err(text)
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
/// the release of an input holding the layer. While the keyboard is on Neuron's layer (`neuron`:
/// the last layer is Neuron's), that layer stays under the layer moved to: the keys the latter
/// leaves transparent keep telling themselves apart. Nothing is written to the keyboard's memory.
pub(crate) fn command(
    device: &str,
    holds: &mut LayerHolds,
    neuron: bool,
    layer: u8,
    mode: LayerMode,
    release: bool,
) -> Result<(), String> {
    if !(1..=SLOT).contains(&layer) {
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
            let mut port = open(device)?;
            let under = neuron && n != LAST && state(&mut port)?.1.contains(&LAST);
            switch(&mut port, "layer.moveTo", if under { LAST } else { n })?;
            holds.disown(device, None);
            if under {
                switch(&mut port, "layer.activate", n)?;
            }
        }
        (LayerMode::OneShot, _) => return Err("a keyboard layer is held, toggled or moved to".into()),
        _ => {}
    }
    Ok(())
}

/// The layer the keyboard `device` uses, numbered from 1, for a keyboard switched when routing
/// starts (`config::Switching`). `neuron`: its last layer is Neuron's, so not the one in effect
/// under another one.
pub(crate) fn active_layer(device: &str, neuron: bool) -> Result<u8, String> {
    let mut port = open(device)?;
    custom_layers(&mut port)?;
    let (default, active) = state(&mut port)?;
    Ok(in_effect(&active, default, neuron) as u8 + 1)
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
/// used, or `None` when it used another one than `from`. `neuron` as for `active_layer`. Nothing
/// is written to its memory.
pub(crate) fn use_layer(device: &str, neuron: bool, layer: u8, from: Option<u8>) -> Result<Option<u8>, String> {
    if !(1..=SLOT).contains(&layer) {
        return Err(format!("the keyboard has no layer {layer}"));
    }
    let mut port = open(device)?;
    custom_layers(&mut port)?;
    let (default, active) = state(&mut port)?;
    let current = in_effect(&active, default, neuron) as u8 + 1;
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

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layer_in_effect_is_the_only_active_one() {
        assert_eq!(in_effect(&[9], 0, true), 9);
        assert_eq!(in_effect(&[], 0, false), 0);
        assert_eq!(in_effect(&[0, 2], 0, false), 2);
        // Layer 3 engaged on top of Neuron's layer, or of a layer 10 that is not Neuron's.
        assert_eq!(in_effect(&[2, 9], 0, true), 2);
        assert_eq!(in_effect(&[2, 9], 0, false), 9);
    }

    /// A keyboard whose layer 0 sends a key of its own on each key but its third, which sends the
    /// second one's (B), and whose default layer, layer 1, only sends Home on its first key.
    fn layers() -> Layers {
        let mut keymap = vec![vec![TRANSPARENT; KEYS_PER_LAYER]; LAYERS];
        let keys = (0..KEYS_PER_LAYER).filter(|&p| is_key(p));
        keymap[0] = vec![NO_KEY; KEYS_PER_LAYER];
        for (n, p) in keys.enumerate() {
            keymap[0][p] = 0x04 + n as u16;
        }
        keymap[0][2] = keymap[0][1];
        keymap[1][0] = 0x4A;
        Layers { device: "35ef:0012".into(), keymap, default: 1, active: vec![1] }
    }

    #[test]
    fn a_key_transparent_on_the_default_layer_stands_for_layer_0_s() {
        let layers = layers();
        assert_eq!(layers.base()[..3], [0x4A, 0x05, 0x05]);
        let (layer, model) = layers.neuron().unwrap();
        assert_eq!(layer[..3], [0x4A, 0x05, 0x68]);
        let input = &model.inputs[..];
        assert_eq!(input.len(), 1, "{model:?}");
        let role = Some(neuron_core::Action::keys(&[neuron_core::Key(0x05)]));
        assert_eq!((&input[0].id, &input[0].role), (&"pos_2".into(), &role));
    }

    #[test]
    fn the_last_layer_is_neuron_s_only_as_neuron_wrote_it() {
        let mut layers = layers();
        let (layer, model) = layers.neuron().unwrap();
        let kept = OnboardProfile { slot: SLOT, previous: Some(2), model: Some(model), layer: Some(layer.clone()) };
        assert!(!layers.holds_neuron_layer(Some(&kept)), "still transparent");
        layers.keymap[LAST] = layer.clone();
        assert!(layers.holds_neuron_layer(None), "the layer Neuron would write");
        // The default layer changed since: the layer written is still Neuron's.
        layers.keymap[1][0] = 0x4B;
        assert!(layers.holds_neuron_layer(Some(&kept)));
        assert!(!layers.holds_neuron_layer(None));
        // One key changed with the keyboard's software, spare keys left as they were: not Neuron's.
        layers.keymap[LAST][0] = 0x4C;
        assert!(!layers.holds_neuron_layer(Some(&kept)));
    }

    #[test]
    fn keys_are_named_as_the_device_page_shows_them() {
        assert_eq!(describe(11), "key:h");
        assert_eq!(describe(TRANSPARENT), "transparent");
        assert_eq!(describe(NO_KEY), "disabled");
        assert_eq!(describe(17452), "layer_shift:3");
        assert_eq!(describe(17409), "layer_lock:2");
        assert_eq!(describe(17501), "layer_move:10");
        assert_eq!(describe(53983), "keyboard");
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
