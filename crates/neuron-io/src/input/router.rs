//! Decides what happens to each intercepted event: from the signal of a device to the input it
//! stands for, through the layer engine, to what the system must receive. Free of OS calls so it
//! can be tested; the modifier flags use the macOS `CGEventFlags` layout.
//!
//! Modifier flags need care: macOS stamps every event with the modifiers it believes are held, and
//! it learns them from the hardware even when Neuron drops a modifier press. So while Neuron keeps
//! a modifier from the system or holds one itself, the flags of every event that goes out are
//! rewritten from what really reached the system.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use neuron_core::{
    Cardinal, DeviceId, DeviceModel, InputId, Key, LayerEngine, LayerId, Modifiers, Output, Profile, ProfileId,
    Reaction, ScriptCall, Shortcuts, Signal,
};

// CGEventFlags (IOLLEvent.h): one generic bit per modifier family, plus one bit per physical key.
const CONTROL: u64 = 0x0004_0000;
const SHIFT: u64 = 0x0002_0000;
const ALTERNATE: u64 = 0x0008_0000;
const COMMAND: u64 = 0x0010_0000;
const GENERIC_BITS: u64 = CONTROL | SHIFT | ALTERNATE | COMMAND;
const DEVICE_BITS: u64 = 0x0000_207F;
const MODIFIER_BITS: u64 = GENERIC_BITS | DEVICE_BITS;
const CAPS_LOCK: u64 = 0x0001_0000;

/// The flag bits that say `key` is held: its family's generic bit and its own device bit.
pub(crate) fn modifier_bits(key: Key) -> u64 {
    match key.usage() {
        0xE0 => CONTROL | 0x0001,
        0xE1 => SHIFT | 0x0002,
        0xE2 => ALTERNATE | 0x0020,
        0xE3 => COMMAND | 0x0008,
        0xE4 => CONTROL | 0x2000,
        0xE5 => SHIFT | 0x0004,
        0xE6 => ALTERNATE | 0x0040,
        0xE7 => COMMAND | 0x0010,
        _ => 0,
    }
}

/// The modifier families whose generic bit is set in `flags`.
fn modifiers_of_flags(flags: u64) -> Modifiers {
    [(CONTROL, Modifiers::CTRL), (SHIFT, Modifiers::SHIFT), (ALTERNATE, Modifiers::ALT), (COMMAND, Modifiers::GUI)]
        .into_iter()
        .filter(|(bit, _)| flags & bit != 0)
        .fold(Modifiers::NONE, |set, (_, modifier)| set | modifier)
}

/// Every flag bit of the given modifier families, both sides.
fn family_bits(modifiers: Modifiers) -> u64 {
    [(Modifiers::CTRL, 0xE0), (Modifiers::SHIFT, 0xE1), (Modifiers::ALT, 0xE2), (Modifiers::GUI, 0xE3)]
        .into_iter()
        .filter(|(modifier, _)| modifiers.contains(*modifier))
        .fold(0, |bits, (_, left)| bits | modifier_bits(Key(left)) | modifier_bits(Key(left + 4)))
}

/// Whether a modifier change event for `key` is a press. Keyboards normally set the bit of each
/// physical modifier key; without those bits, a change on a key known to be up is a press.
fn modifier_pressed(key: Key, flags: u64, was_down: bool) -> bool {
    let bits = modifier_bits(key);
    if flags & bits & GENERIC_BITS == 0 {
        false
    } else if flags & DEVICE_BITS != 0 {
        flags & bits & DEVICE_BITS != 0
    } else {
        !was_down
    }
}

/// How an input moved in one event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stroke {
    Press,
    /// The system's auto-repeat of a held key.
    Repeat,
    Release,
    /// Pressed and released at once, as a wheel notch.
    Notch,
}

/// What to do with one event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// Let the event through, with these flags.
    Pass { flags: u64 },
    /// Drop the event and post these instead, in order, each with its flags.
    Replace(Vec<(Output, u64)>),
    /// Let the event through, then post these (a release shortcut).
    PassAndPost { flags: u64, outputs: Vec<(Output, u64)> },
}

/// One event and what Neuron did with it, for logs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trace {
    /// `None` for an event that names no known device, which Neuron leaves alone.
    pub device: Option<DeviceId>,
    pub signal: Signal,
    pub input: InputId,
    pub pressed: bool,
    /// `None` when the event went through unchanged.
    pub outputs: Option<Vec<Output>>,
    pub layer: Option<LayerId>,
    pub layer_changed: bool,
    /// The address of a device whose events Neuron sees for the first time (`units::address`,
    /// `1532:00ab@02144140`): it was just connected, or Neuron just started. Set by the input
    /// service.
    pub appeared: Option<DeviceId>,
}

/// HID Keypad Comma, outside the standard keyboard editor. Unlike F20, this
/// cannot also be assigned through the Air75 picker or a Neuron key binding.
pub(crate) const KEYPAD_COMMA: Key = Key(0x85);

pub(crate) struct Router {
    engine: LayerEngine,
    models: BTreeMap<DeviceId, DeviceModel>,
    /// The devices whose Caps Lock reaches Neuron as another key, indexed by device.
    stand_ins: BTreeMap<DeviceId, Key>,
    /// The devices whose stand-in is held down as Caps Lock: its release is Caps Lock's, even once
    /// the device's Caps Lock is its own again.
    held_stand_ins: BTreeMap<DeviceId, Key>,
    /// Modifier keys held down whose press reached the system, with how many devices hold each.
    passed: BTreeMap<Key, u32>,
    /// Modifier keys held down whose press Neuron kept from the system.
    consumed: BTreeMap<Key, u32>,
    /// Modifier keys Neuron holds down through its outputs.
    posted: BTreeSet<Key>,
    /// Modifier keys physically held, per device, to tell presses from releases.
    physical: BTreeSet<(Option<DeviceId>, Key)>,
    /// The input each held signal went to at its press: its repeats and its release go there too,
    /// whatever the device models say since (`set_models`).
    held: BTreeMap<(DeviceId, Signal), InputId>,
}

fn count(counts: &mut BTreeMap<Key, u32>, key: Key, pressed: bool) {
    let n = counts.entry(key).or_insert(0);
    *n = if pressed { *n + 1 } else { n.saturating_sub(1) };
    if *n == 0 {
        counts.remove(&key);
    }
}

impl Router {
    pub(crate) fn new(profile: Profile, models: impl IntoIterator<Item = (DeviceId, DeviceModel)>) -> Router {
        let mut router = Router {
            engine: LayerEngine::new(profile),
            models: BTreeMap::new(),
            stand_ins: BTreeMap::new(),
            held_stand_ins: BTreeMap::new(),
            passed: BTreeMap::new(),
            consumed: BTreeMap::new(),
            posted: BTreeSet::new(),
            physical: BTreeSet::new(),
            held: BTreeMap::new(),
        };
        router.set_models(models);
        router
    }

    /// The device models, which tell what sent each signal.
    pub(crate) fn set_models(&mut self, models: impl IntoIterator<Item = (DeviceId, DeviceModel)>) {
        self.models = models.into_iter().collect();
    }

    /// The devices whose Caps Lock the profile gives an action, on any layer: Neuron must get it
    /// before macOS does.
    pub(crate) fn caps_lock_devices(&self) -> BTreeSet<DeviceId> {
        let caps_lock = Signal::Key(Key::CAPS_LOCK);
        (self.engine.profile().layers.iter())
            .flat_map(|layer| &layer.devices)
            .filter(|(device, bindings)| {
                bindings.contains_key(&InputId::from(caps_lock))
                    || self.models.get(*device).is_some_and(|m| bindings.contains_key(&m.input_for(caps_lock)))
            })
            .map(|(device, _)| device.clone())
            .collect()
    }

    /// The devices whose Caps Lock now reaches Neuron as another key, indexed by device.
    pub(crate) fn set_stand_ins(&mut self, devices: BTreeMap<DeviceId, Key>) {
        self.stand_ins = devices;
    }

    pub(crate) fn stand_ins(&self) -> &BTreeMap<DeviceId, Key> {
        &self.stand_ins
    }

    /// Switches profile. Returns the releases of everything Neuron held down.
    pub(crate) fn set_profile(&mut self, id: Option<ProfileId>, profile: Profile) -> Vec<(Output, u64)> {
        self.engine.set_profile_id(id);
        let outputs = self.engine.set_profile(profile);
        self.with_flags(&outputs, 0, Modifiers::NONE)
    }

    pub(crate) fn set_profile_id(&mut self, id: Option<ProfileId>) {
        self.engine.set_profile_id(id);
    }

    pub(crate) fn set_shortcuts(&mut self, shortcuts: Shortcuts) {
        self.engine.set_shortcuts(shortcuts);
    }

    /// The time of the next event, for double taps.
    pub(crate) fn set_time(&mut self, now: Duration) {
        self.engine.set_time(now);
    }

    /// Something Neuron does not route happened: no double tap spans it.
    pub(crate) fn interrupt(&mut self) {
        self.engine.interrupt();
    }

    /// Puts `layer` in effect, as a `move_to` action would.
    pub(crate) fn move_to(&mut self, layer: &LayerId) {
        self.engine.move_to(layer);
    }

    /// The layer in effect, and whether `move_to` picked it.
    pub(crate) fn current_layer(&self) -> Option<(LayerId, bool)> {
        Some((self.engine.current_layer_id()?.clone(), self.engine.layer_picked()))
    }

    /// Whether an input of `device` is down: its release is still to come.
    pub(crate) fn holds(&self, device: &DeviceId) -> bool {
        self.engine.holds(device)
            || self.held.keys().any(|(held_on, _)| held_on == device)
            || self.physical.iter().any(|(held_on, _)| held_on.as_ref() == Some(device))
            || self.held_stand_ins.contains_key(device)
    }

    /// Releases everything Neuron holds down and goes back to the base layer.
    pub(crate) fn reset(&mut self) -> Vec<(Output, u64)> {
        let outputs = self.engine.reset();
        self.with_flags(&outputs, 0, Modifiers::NONE)
    }

    /// A key event; `repeat` marks the system's auto-repeat of a held key.
    pub(crate) fn key(
        &mut self,
        device: Option<&DeviceId>,
        key: Key,
        pressed: bool,
        repeat: bool,
        flags: u64,
    ) -> (Verdict, Option<Trace>) {
        let stroke = match (pressed, repeat) {
            (false, _) => Stroke::Release,
            (true, false) => Stroke::Press,
            (true, true) => Stroke::Repeat,
        };
        let sources = match stroke {
            Stroke::Press => &self.stand_ins,
            _ => &self.held_stand_ins,
        };
        let Some(device) = device.filter(|device| sources.get(*device) == Some(&key)) else {
            if key == KEYPAD_COMMA {
                // A real JIS keypad comma on an unmanaged keyboard stays outside routing.
                return (Verdict::Pass { flags }, None);
            }
            return self.route(device, Signal::Key(key), stroke, flags);
        };
        if stroke == Stroke::Release {
            self.held_stand_ins.remove(device);
        } else if stroke == Stroke::Press {
            self.held_stand_ins.insert(device.clone(), key);
        }
        let device = Some(device);
        // The device's Caps Lock. Where the layer leaves it its own role, it locks capitals as
        // without Neuron; its stand-in never reaches apps.
        let (verdict, trace) = self.route(device, Signal::Key(Key::CAPS_LOCK), stroke, flags);
        let own = match stroke {
            Stroke::Press => vec![(Output::KeyDown(Key::CAPS_LOCK), flags)],
            Stroke::Release => vec![(Output::KeyUp(Key::CAPS_LOCK), flags)],
            Stroke::Repeat | Stroke::Notch => Vec::new(),
        };
        let verdict = match verdict {
            Verdict::Pass { .. } => Verdict::Replace(own),
            Verdict::PassAndPost { outputs, .. } => Verdict::Replace([outputs, own].concat()),
            verdict => verdict,
        };
        (verdict, trace)
    }

    pub(crate) fn button(
        &mut self,
        device: Option<&DeviceId>,
        button: u8,
        pressed: bool,
        flags: u64,
    ) -> (Verdict, Option<Trace>) {
        self.route(device, Signal::Button(button), if pressed { Stroke::Press } else { Stroke::Release }, flags)
    }

    pub(crate) fn stick(&mut self, device: &DeviceId, signal: Signal, pressed: bool) -> (Verdict, Option<Trace>) {
        self.route(Some(device), signal, if pressed { Stroke::Press } else { Stroke::Release }, 0)
    }

    pub(crate) fn binds_diagonal(
        &self,
        device: &DeviceId,
        diagonal: neuron_core::Diagonal,
        release_click: bool,
    ) -> bool {
        // A dedicated diagonal replaces every motion input on this stick.
        // The same report can also release a click that held a layer.
        let layer = self.engine.layer_without(|id, input| {
            id == device
                && self.held.iter().any(|((d, signal), held)| {
                    d == device
                        && held == input
                        && (matches!(signal, Signal::Stick(_) | Signal::StickDiagonal(_))
                            || (release_click && *signal == Signal::StickClick))
                })
        });
        let signal = Signal::StickDiagonal(diagonal);
        let input = self.input_at(device, signal, layer);
        let binding = self.engine.profile().lookup(layer, device, &input).map(|(_, action)| action);
        !neuron_core::Action::combines_directions(binding)
    }

    /// One wheel notch, vertical or horizontal.
    pub(crate) fn wheel(
        &mut self,
        device: Option<&DeviceId>,
        direction: Cardinal,
        flags: u64,
    ) -> (Verdict, Option<Trace>) {
        self.route(device, Signal::Wheel(direction), Stroke::Notch, flags)
    }

    fn input_for(&self, device: &DeviceId, signal: Signal) -> InputId {
        self.input_at(device, signal, self.engine.current_layer())
    }

    fn input_at(&self, device: &DeviceId, signal: Signal, layer: usize) -> InputId {
        let legacy = self
            .models
            .get(device)
            .and_then(|model| model.inputs.iter().find(|i| i.signal == Some(signal)).map(|i| &i.id));
        self.engine.profile().binding_input(layer, device, signal, legacy)
    }

    /// The input `signal` of `device` goes to for `stroke`: the one its press went to, for a repeat
    /// and a release.
    fn input_of_stroke(&mut self, device: &DeviceId, signal: Signal, stroke: Stroke) -> InputId {
        let held = (device.clone(), signal);
        match stroke {
            Stroke::Press => {
                let input = self.input_for(device, signal);
                self.held.insert(held, input.clone());
                input
            }
            Stroke::Repeat => self.held.get(&held).cloned().unwrap_or_else(|| self.input_for(device, signal)),
            Stroke::Release => self.held.remove(&held).unwrap_or_else(|| self.input_for(device, signal)),
            Stroke::Notch => self.input_for(device, signal),
        }
    }

    /// A modifier change event, which does not say whether the key went down or up.
    pub(crate) fn modifier(&mut self, device: Option<&DeviceId>, key: Key, flags: u64) -> (Verdict, Option<Trace>) {
        let held = (device.cloned(), key);
        let was_down = self.physical.contains(&held);
        let pressed = modifier_pressed(key, flags, was_down);
        if pressed == was_down {
            // No change for this key (a change of the other side's key, or a missed event).
            return (Verdict::Pass { flags: self.flags(flags) }, None);
        }
        if pressed {
            self.physical.insert(held);
        } else {
            self.physical.remove(&held);
        }
        self.route(device, Signal::Key(key), if pressed { Stroke::Press } else { Stroke::Release }, flags)
    }

    fn route(
        &mut self,
        device: Option<&DeviceId>,
        signal: Signal,
        stroke: Stroke,
        flags: u64,
    ) -> (Verdict, Option<Trace>) {
        let pressed = stroke != Stroke::Release;
        let modifier = match signal {
            Signal::Key(key) if key.is_modifier() => Some(key),
            _ => None,
        };
        // Events from no known device (posted by other software) are not Neuron's business, but a
        // press still breaks a double tap.
        let Some(device) = device else {
            if let Some(key) = modifier {
                count(&mut self.passed, key, pressed);
            }
            if pressed {
                self.engine.interrupt();
            }
            let trace = Trace {
                device: None,
                signal,
                input: InputId::from(signal),
                pressed,
                outputs: None,
                layer: self.engine.current_layer_id().cloned(),
                layer_changed: false,
                appeared: None,
            };
            return (Verdict::Pass { flags }, Some(trace));
        };
        let input = self.input_of_stroke(device, signal, stroke);
        // A key held since before routing started: the app got its press, so it gets its repeats
        // as well, and its release then goes through as for any press Neuron did not see.
        let key = match signal {
            Signal::Key(key) => Some(key),
            _ => None,
        };
        // Shortcuts look at the modifiers the app would see before this press.
        let in_effect = modifiers_of_flags(self.flags(flags)).without(key.map_or(Modifiers::NONE, Modifiers::of_key));
        let before = self.engine.current_layer();
        let reactions = match stroke {
            Stroke::Repeat if !self.engine.is_pressed(device, &input) => {
                vec![Reaction { pass_through: true, ..Reaction::default() }]
            }
            Stroke::Press | Stroke::Repeat => vec![self.engine.press_key(device, &input, key, in_effect)],
            Stroke::Release => vec![self.engine.release_key(device, &input, key)],
            // Two reactions, each with the modifiers its own outputs must leave out.
            Stroke::Notch => vec![
                self.engine.press_key(device, &input, None, in_effect),
                self.engine.release_key(device, &input, None),
            ],
        };
        // The press decides whether the event goes through.
        let pass_through = reactions[0].pass_through;
        if let Some(key) = modifier {
            count(if pass_through { &mut self.passed } else { &mut self.consumed }, key, pressed);
        }
        let pass = self.flags(flags);
        let mut posted = Vec::new();
        for reaction in &reactions {
            posted.extend(self.with_flags(&reaction.outputs, flags, reaction.lift));
        }
        let verdict = if !pass_through {
            Verdict::Replace(posted)
        } else if posted.is_empty() {
            Verdict::Pass { flags: pass }
        } else {
            Verdict::PassAndPost { flags: pass, outputs: posted }
        };
        let layer_changed = self.engine.current_layer() != before;
        let outputs: Vec<Output> = reactions.into_iter().flat_map(|reaction| reaction.outputs).collect();
        let trace = Trace {
            device: Some(device.clone()),
            signal,
            input,
            pressed,
            outputs: (!pass_through || !outputs.is_empty()).then_some(outputs),
            layer: self.engine.current_layer_id().cloned(),
            layer_changed,
            appeared: None,
        };
        (verdict, Some(trace))
    }

    /// What a script produced, with flags. A script sends exactly its combinations: each event
    /// carries the modifiers of its own combination, whatever else is held. A modifier already held,
    /// by the user or by a layer, is not pressed and released again, which would let it go early.
    pub(crate) fn script_outputs(&mut self, outputs: Vec<Output>) -> Vec<(Output, u64)> {
        let mut combination = 0;
        let mut result = Vec::with_capacity(outputs.len());
        for output in outputs {
            let modifier = match &output {
                Output::KeyDown(key) if key.is_modifier() => {
                    combination |= modifier_bits(*key);
                    Some(*key)
                }
                Output::KeyUp(key) if key.is_modifier() => {
                    combination &= !modifier_bits(*key);
                    Some(*key)
                }
                _ => None,
            };
            // Held by the user, or by a layer output: leave it held.
            if !modifier.is_some_and(|key| self.passed.contains_key(&key) || self.posted.contains(&key)) {
                result.push((output, combination));
            }
        }
        result
    }

    /// The flags an event should carry, from those macOS gave it.
    fn flags(&self, flags: u64) -> u64 {
        if self.consumed.is_empty() && self.posted.is_empty() {
            return flags;
        }
        let held = self.passed.keys().chain(&self.posted);
        held.fold(flags & !MODIFIER_BITS, |flags, key| flags | modifier_bits(*key))
    }

    /// Each output with its flags. A shortcut's outputs leave out the shortcut's own modifiers
    /// (`lift`), which the user is holding: ⌥E set to F1 sends F1, not ⌥F1. Modifiers the outputs
    /// hold themselves stay: ⌘J set to ⌘W sends ⌘W.
    fn with_flags(&mut self, outputs: &[Output], flags: u64, lift: Modifiers) -> Vec<(Output, u64)> {
        outputs
            .iter()
            .map(|output| {
                match output {
                    Output::KeyDown(key) if key.is_modifier() => {
                        self.posted.insert(*key);
                    }
                    Output::KeyUp(key) if key.is_modifier() => {
                        self.posted.remove(key);
                    }
                    _ => {}
                }
                let own = self.posted.iter().fold(0, |bits, key| bits | modifier_bits(*key));
                let output = match output {
                    Output::Script(call) => {
                        Output::Script(ScriptCall { caps_lock: flags & CAPS_LOCK != 0, ..call.clone() })
                    }
                    output => output.clone(),
                };
                let bits = (self.flags(flags) & !family_bits(lift)) | own;
                // A notch holds no modifier of its own: the shortcut's are left out even when a
                // remapped key holds them, or ⇧J set to scroll down would scroll sideways.
                let bits = if matches!(output, Output::Scroll(_)) { bits & !family_bits(lift) } else { bits };
                (output, bits)
            })
            .collect()
    }
}

#[cfg(test)]
mod latency;

#[cfg(test)]
mod tests {
    use super::*;
    use neuron_core::{Action, Layer, LayerMode};

    const NAGA: &str = "1532:00e8";
    const DEFY: &str = "35ef:0012";

    fn key(name: &str) -> Key {
        Key::from_name(name).unwrap()
    }

    fn naga_model() -> DeviceModel {
        serde_json::from_str(
            r#"{ "name": "Naga", "inputs": [
                { "id": "ring_click", "label": "Ring", "signal": "key:f19" },
                { "id": "side_1", "label": "Side 1", "signal": "key:1" }
            ] }"#,
        )
        .unwrap()
    }

    /// Hypershift on the Naga's ring finger click, reaching the Defy (a device without a model).
    fn router() -> Router {
        let profile = Profile {
            name: "Test".into(),
            layers: vec![
                Layer::new("base", "Base")
                    .bind(NAGA, "ring_click", Action::layer(LayerMode::Hold, "hypershift"))
                    .bind(DEFY, "key:left_alt", Action::Disabled)
                    .bind(DEFY, "key:w", Action::keys(&[key("up")])),
                Layer::new("hypershift", "Hypershift")
                    .bind(NAGA, "side_1", Action::keys(&[key("left_shift"), key("a")]))
                    .bind(DEFY, "key:h", Action::keys(&[key("left")])),
            ],
        };
        Router::new(profile, [(NAGA.into(), naga_model())])
    }

    #[test]
    fn saving_basilisk_forward_as_a_replaces_both_events_on_the_active_unit() {
        let (_, model) = neuron_devices::models::builtin().into_iter().find(|(id, _)| id.0 == "1532:00ab").unwrap();
        let mouse = DeviceId::from("razer:TEST");
        let mut profile = Profile { name: "Hypershift".into(), layers: vec![Layer::new("base", "Base")] };
        let mut router = Router::new(profile.clone(), [(mouse.clone(), model)]);
        for down in [true, false] {
            assert_eq!(router.button(Some(&mouse), 5, down, 0).0, Verdict::Pass { flags: 0 });
        }
        let a = key("a");
        profile.layers[0] = Layer::new("base", "Base").bind(&mouse.0, "button:5", Action::keys(&[a]));
        router.set_profile(Some("hypershift".into()), profile);
        for (down, output) in [(true, Output::KeyDown(a)), (false, Output::KeyUp(a))] {
            let (verdict, trace) = router.button(Some(&mouse), 5, down, 0);
            assert_eq!(trace.unwrap().input, InputId::from("button:5"));
            assert_eq!(verdict, Verdict::Replace(vec![(output, 0)]));
        }
    }

    fn naga() -> Option<DeviceId> {
        Some(NAGA.into())
    }

    /// The Tartarus Pro's Caps Lock (key 11) set to Escape on Hypershift only, and the Defy's to
    /// nothing; the Naga's ring click holds Hypershift.
    #[test]
    fn caps_lock_reaches_neuron_where_the_profile_sets_it() {
        const TARTARUS: &str = "1532:0244";
        let model: DeviceModel = serde_json::from_str(
            r#"{ "name": "Tartarus", "inputs": [ { "id": "key_11", "label": "11", "signal": "key:caps_lock" } ] }"#,
        )
        .unwrap();
        let base = Layer::new("base", "Base")
            .bind(NAGA, "ring_click", Action::layer(LayerMode::Hold, "hypershift"))
            .bind(DEFY, "key:caps_lock", Action::Disabled);
        let escape = key("escape");
        let hypershift = Layer::new("hypershift", "Hypershift").bind(TARTARUS, "key_11", Action::keys(&[escape]));
        let profile = Profile { name: "Test".into(), layers: vec![base, hypershift] };
        let mut r = Router::new(profile, [(NAGA.into(), naga_model()), (TARTARUS.into(), model)]);
        let devices = r.caps_lock_devices();
        assert_eq!(devices, [DEFY.into(), TARTARUS.into()].into());
        r.set_stand_ins(devices.into_iter().map(|d| (d, Key::F20)).collect());
        let tartarus = Some(DeviceId::from(TARTARUS));
        // On the base layer, Caps Lock keeps its own role: Neuron locks capitals itself.
        let press = r.key(tartarus.as_ref(), Key::F20, true, false, 0).0;
        assert_eq!(press, Verdict::Replace(vec![(Output::KeyDown(Key::CAPS_LOCK), 0)]));
        assert_eq!(r.key(tartarus.as_ref(), Key::F20, true, true, 0).0, Verdict::Replace(vec![]));
        let release = r.key(tartarus.as_ref(), Key::F20, false, false, 0).0;
        assert_eq!(release, Verdict::Replace(vec![(Output::KeyUp(Key::CAPS_LOCK), 0)]));
        // On Hypershift, its action.
        r.key(naga().as_ref(), key("f19"), true, false, 0);
        let (verdict, trace) = r.key(tartarus.as_ref(), Key::F20, true, false, 0);
        assert_eq!(verdict, Verdict::Replace(vec![(Output::KeyDown(escape), 0)]));
        assert_eq!(trace.unwrap().input, InputId::from("key_11"));
        r.key(tartarus.as_ref(), Key::F20, false, false, 0);
        r.key(naga().as_ref(), key("f19"), false, false, 0);
        // Held while the profile changes, it is released as Caps Lock, and the next press is one.
        let devices = r.stand_ins().clone();
        r.key(tartarus.as_ref(), Key::F20, true, false, 0);
        r.set_stand_ins(BTreeMap::new());
        let release = r.key(tartarus.as_ref(), Key::F20, false, false, 0).0;
        assert_eq!(release, Verdict::Replace(vec![(Output::KeyUp(Key::CAPS_LOCK), 0)]));
        assert_eq!(r.key(tartarus.as_ref(), Key::F20, true, false, 0).0, Verdict::Pass { flags: 0 });
        r.key(tartarus.as_ref(), Key::F20, false, false, 0);
        r.set_stand_ins(devices);
        let press = r.key(tartarus.as_ref(), Key::F20, true, false, 0).0;
        assert_eq!(press, Verdict::Replace(vec![(Output::KeyDown(Key::CAPS_LOCK), 0)]));
        r.key(tartarus.as_ref(), Key::F20, false, false, 0);
        // The Defy's is taken; F20 from a device whose Caps Lock is its own goes through.
        assert_eq!(r.key(defy().as_ref(), Key::F20, true, false, 0).0, Verdict::Replace(vec![]));
        assert_eq!(r.key(naga().as_ref(), Key::F20, true, false, 0).0, Verdict::Pass { flags: 0 });
    }

    fn defy() -> Option<DeviceId> {
        Some(DEFY.into())
    }

    /// A mouse whose button below the wheel sends F18 in the model, set to Q on the device.
    fn below_wheel_model() -> (DeviceModel, DeviceModel) {
        let model: DeviceModel = serde_json::from_str(
            r#"{ "name": "Mouse", "inputs": [ { "id": "below_wheel", "label": "Below", "signal": "key:f18" } ] }"#,
        )
        .unwrap();
        let q = Signal::Key(key("q"));
        let set = model.as_set(&[(InputId::from("below_wheel"), Some(q).into())].into());
        (model, set)
    }

    #[test]
    fn a_release_goes_to_the_input_its_press_went_to() {
        let (model, set) = below_wheel_model();
        let z = key("z");
        let profile = Profile {
            name: "Test".into(),
            layers: vec![Layer::new("base", "Base").bind(NAGA, "below_wheel", Action::keys(&[z]))],
        };
        let mut r = Router::new(profile, [(NAGA.into(), set)]);
        let press = r.key(naga().as_ref(), key("q"), true, false, 0).0;
        assert_eq!(press, Verdict::Replace(vec![(Output::KeyDown(z), 0)]));
        // The device read again while Q is held: Q is no button of the model's now.
        r.set_models([(NAGA.into(), model)]);
        let repeat = r.key(naga().as_ref(), key("q"), true, true, 0).0;
        assert!(matches!(repeat, Verdict::Replace(_)), "repeats as the press did: {repeat:?}");
        let release = r.key(naga().as_ref(), key("q"), false, false, 0).0;
        assert_eq!(release, Verdict::Replace(vec![(Output::KeyUp(z), 0)]));
        assert_eq!(r.key(naga().as_ref(), key("q"), true, false, 0).0, Verdict::Pass { flags: 0 });
    }

    #[test]
    fn mac_keyboard_bindings_leave_identical_keys_on_other_sources_alone() {
        let id = crate::units::BUILT_IN_KEYBOARD;
        let base = Layer::new("base", "Base").bind(id, "key:w", Action::keys(&[Key::UP]));
        let mut router = Router::new(Profile { name: "Test".into(), layers: vec![base] }, []);
        let mac = DeviceId::from(id);
        for (down, output) in [(true, Output::KeyDown(Key::UP)), (false, Output::KeyUp(Key::UP))] {
            for source in [None, Some(&DeviceId::from(DEFY)), Some(&DeviceId::from("0000:0000"))] {
                assert_eq!(router.key(source, Key::W, down, false, 0).0, Verdict::Pass { flags: 0 });
            }
            assert_eq!(router.key(Some(&mac), Key::W, down, false, 0).0, Verdict::Replace(vec![(output, 0)]));
        }
    }

    #[test]
    fn external_keyboard_respects_a_mouse_layer_and_its_own_model() {
        let id = crate::units::address_of(0x1234, 0xabcd, Some(72));
        let other = DeviceId::from("1234:abce");
        let keyboard = DeviceId::new(id);
        let profile = Profile {
            name: "Test".into(),
            layers: vec![
                Layer::new("base", "Base").bind(NAGA, "ring_click", Action::layer(LayerMode::Hold, "nav")),
                Layer::new("nav", "Navigation").bind("1234:abcd", "key:num_7", Action::keys(&[Key::UP])),
            ],
        };
        let mut r = Router::new(profile, [(NAGA.into(), naga_model())]);
        let num = key("num_7");
        let mouse = naga();
        r.key(mouse.as_ref(), key("f19"), true, false, 0);
        assert_eq!(r.key(Some(&other), num, true, false, 0).0, Verdict::Pass { flags: 0 });
        assert_eq!(
            r.key(Some(&keyboard), num, true, false, 0).0,
            Verdict::Replace(vec![(Output::KeyDown(Key::UP), 0)])
        );
        r.key(mouse.as_ref(), key("f19"), false, false, 0);
        assert_eq!(r.key(Some(&keyboard), num, false, false, 0).0, Verdict::Replace(vec![(Output::KeyUp(Key::UP), 0)]));
        assert_eq!(r.key(Some(&other), num, false, false, 0).0, Verdict::Pass { flags: 0 });
    }

    #[test]
    fn explicit_signal_wins_over_a_legacy_id() {
        let (_, set) = below_wheel_model();
        let (x, z) = (key("x"), key("z"));
        let base = Layer::new("base", "Base").bind(NAGA, "key:q", Action::keys(&[x]));
        let profile = Profile { name: "Test".into(), layers: vec![base.clone()] };
        let mut r = Router::new(profile, [(NAGA.into(), set.clone())]);
        let press = r.key(naga().as_ref(), key("q"), true, false, 0).0;
        assert_eq!(press, Verdict::Replace(vec![(Output::KeyDown(x), 0)]));
        r.key(naga().as_ref(), key("q"), false, false, 0);
        let profile = Profile { name: "Test".into(), layers: vec![base.bind(NAGA, "below_wheel", Action::keys(&[z]))] };
        let mut r = Router::new(profile, [(NAGA.into(), set)]);
        let press = r.key(naga().as_ref(), key("q"), true, false, 0).0;
        assert_eq!(press, Verdict::Replace(vec![(Output::KeyDown(x), 0)]));
    }

    #[test]
    fn different_native_signals_and_a_shared_hold_are_device_scoped() {
        let (f13, f14) = (key("f13"), key("f14"));
        let profile = Profile {
            name: "Gaming".into(),
            layers: vec![
                Layer::new("base", "Base")
                    .bind(NAGA, "key:f13", Action::keys(&[key("r")]))
                    .bind(NAGA, "key:f14", Action::keys(&[key("m")]))
                    .bind(NAGA, "key:f19", Action::layer(LayerMode::Hold, "shift"))
                    .bind(DEFY, "key:f13", Action::Disabled),
                Layer::new("shift", "Shift").bind(DEFY, "key:w", Action::keys(&[Key::UP])),
            ],
        };
        let mut r = Router::new(profile, [(NAGA.into(), naga_model())]);
        for (signal, out) in [(f13, key("r")), (f14, key("m"))] {
            assert_eq!(
                r.key(naga().as_ref(), signal, true, false, 0).0,
                Verdict::Replace(vec![(Output::KeyDown(out), 0)])
            );
            assert_eq!(
                r.key(naga().as_ref(), signal, false, false, 0).0,
                Verdict::Replace(vec![(Output::KeyUp(out), 0)])
            );
        }
        assert_eq!(r.key(defy().as_ref(), f13, true, false, 0).0, Verdict::Replace(vec![]));
        r.key(defy().as_ref(), f13, false, false, 0);
        r.key(naga().as_ref(), key("f19"), true, false, 0);
        assert_eq!(
            r.key(defy().as_ref(), key("w"), true, false, 0).0,
            Verdict::Replace(vec![(Output::KeyDown(Key::UP), 0)])
        );
        r.key(naga().as_ref(), key("f19"), false, false, 0);
        assert_eq!(
            r.key(defy().as_ref(), key("w"), false, false, 0).0,
            Verdict::Replace(vec![(Output::KeyUp(Key::UP), 0)])
        );
        assert_eq!(r.key(defy().as_ref(), key("w"), true, false, 0).0, Verdict::Pass { flags: 0 });
    }

    #[test]
    fn unbound_inputs_pass_through_unchanged() {
        let mut r = router();
        let (verdict, trace) = r.key(defy().as_ref(), key("j"), true, false, CAPS_LOCK);
        assert_eq!(verdict, Verdict::Pass { flags: CAPS_LOCK });
        assert_eq!(trace.unwrap().input, InputId::from("key:j"));
    }

    #[test]
    fn events_from_no_known_device_are_left_alone() {
        let mut r = router();
        let (verdict, trace) = r.key(None, key("f19"), true, false, SHIFT);
        assert_eq!(verdict, Verdict::Pass { flags: SHIFT });
        let trace = trace.unwrap();
        assert_eq!((trace.device, trace.outputs), (None, None));
    }

    #[test]
    fn a_hold_layer_on_one_device_remaps_another() {
        let mut r = router();
        let (verdict, trace) = r.key(naga().as_ref(), key("f19"), true, false, 0);
        assert_eq!(verdict, Verdict::Replace(vec![]));
        let trace = trace.unwrap();
        assert_eq!(trace.input, InputId::from("ring_click"));
        assert!(trace.layer_changed);
        assert_eq!(trace.layer, Some(LayerId::from("hypershift")));

        assert_eq!(
            r.key(defy().as_ref(), key("h"), true, false, 0).0,
            Verdict::Replace(vec![(Output::KeyDown(key("left")), 0)])
        );
        assert_eq!(
            r.key(defy().as_ref(), key("h"), false, false, 0).0,
            Verdict::Replace(vec![(Output::KeyUp(key("left")), 0)])
        );
        r.key(naga().as_ref(), key("f19"), false, false, 0);
        assert_eq!(r.key(defy().as_ref(), key("h"), true, false, 0).0, Verdict::Pass { flags: 0 });
    }

    #[test]
    fn posted_modifiers_are_in_the_flags_of_what_follows() {
        let mut r = router();
        r.key(naga().as_ref(), key("f19"), true, false, 0);
        let shift = modifier_bits(key("left_shift"));
        let (verdict, _) = r.key(naga().as_ref(), key("1"), true, false, CAPS_LOCK);
        assert_eq!(
            verdict,
            Verdict::Replace(vec![
                (Output::KeyDown(key("left_shift")), CAPS_LOCK | shift),
                (Output::KeyDown(key("a")), CAPS_LOCK | shift),
            ])
        );
        // A key typed meanwhile on another device is shifted too.
        assert_eq!(r.key(defy().as_ref(), key("j"), true, false, 0).0, Verdict::Pass { flags: shift });
        let (verdict, _) = r.key(naga().as_ref(), key("1"), false, false, 0);
        assert_eq!(
            verdict,
            Verdict::Replace(vec![(Output::KeyUp(key("a")), shift), (Output::KeyUp(key("left_shift")), 0)])
        );
    }

    #[test]
    fn a_modifier_kept_from_the_system_leaves_the_flags() {
        let mut r = router();
        let alt = modifier_bits(key("left_alt"));
        let (verdict, _) = r.modifier(defy().as_ref(), key("left_alt"), alt);
        assert_eq!(verdict, Verdict::Replace(vec![]));
        // macOS still believes ⌥ is held; the letter must not get it.
        assert_eq!(
            r.key(defy().as_ref(), key("e"), true, false, alt | CAPS_LOCK).0,
            Verdict::Pass { flags: CAPS_LOCK }
        );
        assert_eq!(r.modifier(defy().as_ref(), key("left_alt"), 0).0, Verdict::Replace(vec![]));
        assert_eq!(r.key(defy().as_ref(), key("e"), true, false, alt).0, Verdict::Pass { flags: alt });
    }

    #[test]
    fn modifiers_passed_through_from_any_device_stay_in_the_flags() {
        let mut r = router();
        let shift = modifier_bits(key("left_shift"));
        assert_eq!(r.modifier(None, key("left_shift"), shift).0, Verdict::Pass { flags: shift });
        r.key(naga().as_ref(), key("f19"), true, false, shift);
        let (verdict, _) = r.key(naga().as_ref(), key("1"), true, false, shift);
        assert_eq!(
            verdict,
            Verdict::Replace(vec![(Output::KeyDown(key("left_shift")), shift), (Output::KeyDown(key("a")), shift)])
        );
    }

    #[test]
    fn tells_modifier_presses_from_releases() {
        let left = key("left_shift");
        let right = key("right_shift");
        let both = modifier_bits(left) | modifier_bits(right);
        assert!(modifier_pressed(left, modifier_bits(left), false));
        assert!(!modifier_pressed(left, modifier_bits(right), true)); // left released, right still held
        assert!(modifier_pressed(right, both, false));
        assert!(!modifier_pressed(left, 0, true));
        // Without device bits, a change flips the key.
        assert!(modifier_pressed(left, SHIFT, false));
        assert!(!modifier_pressed(left, SHIFT, true));
    }

    #[test]
    fn a_change_of_the_other_modifier_key_is_not_a_transition() {
        let mut r = router();
        let left = modifier_bits(key("left_shift"));
        r.modifier(defy().as_ref(), key("left_shift"), left);
        let (verdict, trace) = r.modifier(defy().as_ref(), key("left_shift"), left);
        assert_eq!(verdict, Verdict::Pass { flags: left });
        assert!(trace.is_none());
    }

    #[test]
    fn a_key_held_since_before_routing_started_goes_through() {
        let mut r = router();
        // W went down before Neuron started: its repeats and release reach the app untouched.
        assert_eq!(r.key(defy().as_ref(), key("w"), true, true, 0).0, Verdict::Pass { flags: 0 });
        assert_eq!(r.key(defy().as_ref(), key("w"), false, false, 0).0, Verdict::Pass { flags: 0 });
        // Pressed while routing, it repeats its action.
        assert_eq!(
            r.key(defy().as_ref(), key("w"), true, false, 0).0,
            Verdict::Replace(vec![(Output::KeyDown(key("up")), 0)])
        );
        assert_eq!(
            r.key(defy().as_ref(), key("w"), true, true, 0).0,
            Verdict::Replace(vec![(Output::KeyRepeat(key("up")), 0)])
        );
    }

    #[test]
    fn a_wheel_notch_goes_through_or_is_replaced_whole() {
        let model = serde_json::from_str(
            r#"{ "name": "Naga", "inputs": [ { "id": "wheel_up", "label": "Up", "signal": "wheel:up" } ] }"#,
        )
        .unwrap();
        let profile = Profile {
            name: "Wheel".into(),
            layers: vec![Layer::new("base", "Base").bind(
                NAGA,
                "wheel_up",
                Action::keys(&[key("left_gui"), key("equal")]),
            )],
        };
        let mut r = Router::new(profile, [(NAGA.into(), model)]);
        let cmd = modifier_bits(key("left_gui"));
        let (verdict, trace) = r.wheel(naga().as_ref(), Cardinal::Up, CAPS_LOCK);
        assert_eq!(
            verdict,
            Verdict::Replace(vec![
                (Output::KeyDown(key("left_gui")), CAPS_LOCK | cmd),
                (Output::KeyDown(key("equal")), CAPS_LOCK | cmd),
                (Output::KeyUp(key("equal")), CAPS_LOCK | cmd),
                (Output::KeyUp(key("left_gui")), CAPS_LOCK),
            ])
        );
        assert_eq!(trace.unwrap().input, InputId::from("wheel_up"));
        assert_eq!(r.wheel(naga().as_ref(), Cardinal::Down, 0).0, Verdict::Pass { flags: 0 });
        assert_eq!(r.wheel(None, Cardinal::Up, 0).0, Verdict::Pass { flags: 0 });
    }

    #[test]
    fn a_scroll_shortcut_leaves_out_its_modifiers_even_from_a_remapped_key() {
        let mut r = router();
        r.set_shortcuts(
            serde_json::from_str(
                r#"{ "shortcuts": [
                    { "modifiers": ["shift"], "key": "j", "action": { "type": "scroll", "direction": "down" } }
                ] }"#,
            )
            .unwrap(),
        );
        // Hypershift's side 1 holds ⇧ (and A): ⇧J scrolls down, without ⇧, which would scroll sideways.
        r.key(naga().as_ref(), key("f19"), true, false, 0);
        r.key(naga().as_ref(), key("1"), true, false, 0);
        let (verdict, _) = r.key(defy().as_ref(), key("j"), true, false, 0);
        assert_eq!(verdict, Verdict::Replace(vec![(Output::Scroll(Cardinal::Down), 0)]));
    }

    #[test]
    fn a_wheel_notch_meets_shortcuts_and_layers_as_a_key_would() {
        let model = serde_json::from_str(
            r#"{ "name": "Naga", "inputs": [
                { "id": "wheel_up", "label": "Up", "signal": "wheel:up" },
                { "id": "wheel_down", "label": "Down", "signal": "wheel:down" }
            ] }"#,
        )
        .unwrap();
        let profile = Profile {
            name: "Wheel".into(),
            layers: vec![
                Layer::new("base", "Base").bind(NAGA, "wheel_down", Action::keys(&[key("e")])).bind(
                    NAGA,
                    "wheel_up",
                    Action::layer(LayerMode::Toggle, "zoom"),
                ),
                Layer::new("zoom", "Zoom").bind(NAGA, "wheel_down", Action::layer(LayerMode::Hold, "base")),
            ],
        };
        let mut r = Router::new(profile, [(NAGA.into(), model)]);
        r.set_shortcuts(
            serde_json::from_str(
                r#"{ "shortcuts": [
                    { "modifiers": ["alt"], "key": "e", "action": { "type": "keys", "keys": ["f1"] } },
                    { "key": "e", "on": "release", "action": { "type": "keys", "keys": ["x"] } }
                ] }"#,
            )
            .unwrap(),
        );
        let alt = modifier_bits(key("left_alt"));
        r.modifier(mac().as_ref(), key("left_alt"), alt);
        // ⌥ held: the notch is ⌥E, whose shortcut sends F1 without ⌥; the release shortcut's X
        // keeps ⌥.
        let (verdict, trace) = r.wheel(naga().as_ref(), Cardinal::Down, alt);
        assert_eq!(
            verdict,
            Verdict::Replace(vec![
                (Output::KeyDown(key("f1")), 0),
                (Output::KeyUp(key("f1")), alt),
                (Output::KeyDown(key("x")), alt),
                (Output::KeyUp(key("x")), alt),
            ])
        );
        assert!(!trace.unwrap().layer_changed);
        r.modifier(mac().as_ref(), key("left_alt"), 0);

        // A toggle changes the layer; a hold layer is engaged and let go at once.
        let (_, trace) = r.wheel(naga().as_ref(), Cardinal::Up, 0);
        assert!(trace.unwrap().layer_changed);
        assert_eq!(r.current_layer(), Some((LayerId::from("zoom"), false)));
        let (verdict, trace) = r.wheel(naga().as_ref(), Cardinal::Down, 0);
        assert_eq!(verdict, Verdict::Replace(vec![]));
        assert!(!trace.unwrap().layer_changed);
    }

    #[test]
    fn switching_profiles_releases_what_neuron_holds() {
        let mut r = router();
        r.key(naga().as_ref(), key("f19"), true, false, 0);
        r.key(naga().as_ref(), key("1"), true, false, 0);
        let released = r.set_profile(None, Profile { name: "Empty".into(), layers: vec![Layer::new("base", "Base")] });
        assert_eq!(released, vec![(Output::KeyUp(key("left_shift")), 0), (Output::KeyUp(key("a")), 0)]);
        // The keys still held are ignored until released, then everything passes again.
        assert_eq!(r.key(naga().as_ref(), key("1"), false, false, 0).0, Verdict::Replace(vec![]));
        assert_eq!(r.key(naga().as_ref(), key("1"), true, false, 0).0, Verdict::Pass { flags: 0 });
    }

    fn mac() -> Option<DeviceId> {
        Some("05ac:0342".into())
    }

    /// ⌥Y sends F1, and releasing ⌥ types "!".
    fn with_shortcuts() -> Router {
        let mut r = router();
        r.set_shortcuts(
            serde_json::from_str(
                r#"{ "shortcuts": [
                    { "modifiers": ["alt"], "key": "y", "action": { "type": "keys", "keys": ["f1"] } },
                    { "modifiers": ["gui"], "key": "j", "action": { "type": "keys", "keys": ["left_gui", "w"] } },
                    { "key": "alt", "on": "release", "action": { "type": "text", "text": "!" } }
                ] }"#,
            )
            .unwrap(),
        );
        r
    }

    #[test]
    fn a_shortcut_sends_its_keys_without_its_own_modifiers() {
        let mut r = with_shortcuts();
        let alt = modifier_bits(key("left_alt"));
        assert_eq!(r.modifier(mac().as_ref(), key("left_alt"), alt).0, Verdict::Pass { flags: alt });
        let (verdict, _) = r.key(mac().as_ref(), key("y"), true, false, alt | CAPS_LOCK);
        assert_eq!(verdict, Verdict::Replace(vec![(Output::KeyDown(key("f1")), CAPS_LOCK)]));
        let (verdict, _) = r.key(mac().as_ref(), key("y"), false, false, alt);
        assert_eq!(verdict, Verdict::Replace(vec![(Output::KeyUp(key("f1")), 0)]));
        // Without ⌥, Y goes through.
        assert_eq!(r.key(mac().as_ref(), key("y"), true, false, 0).0, Verdict::Pass { flags: 0 });
    }

    #[test]
    fn a_shortcut_keeps_the_modifiers_its_keys_send() {
        let mut r = with_shortcuts();
        let cmd = modifier_bits(key("left_gui"));
        r.modifier(mac().as_ref(), key("left_gui"), cmd);
        let (verdict, _) = r.key(mac().as_ref(), key("j"), true, false, cmd);
        assert_eq!(
            verdict,
            Verdict::Replace(vec![(Output::KeyDown(key("left_gui")), cmd), (Output::KeyDown(key("w")), cmd)])
        );
    }

    #[test]
    fn a_release_shortcut_lets_the_release_through_then_posts() {
        let mut r = with_shortcuts();
        let alt = modifier_bits(key("left_alt"));
        r.modifier(mac().as_ref(), key("left_alt"), alt);
        let (verdict, trace) = r.modifier(mac().as_ref(), key("left_alt"), 0);
        assert_eq!(verdict, Verdict::PassAndPost { flags: 0, outputs: vec![(Output::Text("!".into()), 0)] });
        assert_eq!(trace.unwrap().outputs, Some(vec![Output::Text("!".into())]));
    }

    #[test]
    fn a_script_learns_whether_caps_lock_is_on() {
        let mut r = router();
        r.set_shortcuts(
            serde_json::from_str(
                r#"{ "shortcuts": [ { "key": "f13", "action": { "type": "script", "code": "x()" } } ] }"#,
            )
            .unwrap(),
        );
        let (verdict, _) = r.key(mac().as_ref(), key("f13"), true, false, CAPS_LOCK);
        let Verdict::Replace(outputs) = verdict else { panic!("{verdict:?}") };
        let [(Output::Script(call), _)] = outputs.as_slice() else { panic!("{outputs:?}") };
        assert!(call.caps_lock);
        assert_eq!(call.combo.as_deref(), Some("f13"));
    }

    #[test]
    fn a_script_never_releases_a_modifier_the_user_holds() {
        let mut r = router();
        let cmd = modifier_bits(key("left_gui"));
        r.modifier(mac().as_ref(), key("left_gui"), cmd);
        let pressed = r.script_outputs(vec![
            Output::KeyDown(key("left_gui")),
            Output::KeyDown(key("c")),
            Output::KeyUp(key("c")),
            Output::KeyUp(key("left_gui")),
        ]);
        assert_eq!(pressed, vec![(Output::KeyDown(key("c")), cmd), (Output::KeyUp(key("c")), cmd)]);
    }
}
