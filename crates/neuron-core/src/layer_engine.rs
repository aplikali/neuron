//! Runs a profile: turns presses and releases of device inputs into output events, according to
//! the layers engaged at the time of each press, then to the shortcuts. See `docs/layers.md` and
//! `docs/shortcuts-and-scripts.md`.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use crate::input::{Cardinal, DeviceId, InputId};
use crate::profile::{Action, DeviceCommand, LayerId, LayerMode, Profile};
use crate::script::{ScriptCall, combo_name};
use crate::shortcut::{Modifiers, ProfileId, Shortcuts, Trigger, same_key};
use crate::{Key, MediaKey};

/// An event to post in place of the original one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Output {
    KeyDown(Key),
    /// Auto-repeat of a key that is already down (post it as a repeated key down).
    KeyRepeat(Key),
    KeyUp(Key),
    MediaDown(MediaKey),
    /// Auto-repeat of a media key that is already down, as when a volume key is held.
    MediaRepeat(MediaKey),
    MediaUp(MediaKey),
    /// Mouse buttons use HID numbering (1 left, 2 right, 3 middle, 4 back, 5 forward).
    ButtonDown(u8),
    ButtonUp(u8),
    /// One notch of the mouse wheel, the way the hand would turn it. Nothing to hold or release.
    Scroll(Cardinal),
    /// Characters to type, whatever the keyboard layout, without modifiers.
    Text(String),
    /// A script to run, which may produce outputs of its own.
    Script(ScriptCall),
    /// Put this profile in use. The app does it once the event is handled: switching releases
    /// what the engine holds, which cannot happen in the middle of a press.
    Profile(ProfileId),
    /// Send this command to the device. The app does it, away from the event. A command that lasts
    /// while its input is held (`DeviceCommand::held`) ends with `DeviceRelease`.
    Device {
        device: DeviceId,
        command: DeviceCommand,
    },
    /// End the command the device got with `Device`: its input was released, or Neuron let go of
    /// it.
    DeviceRelease {
        device: DeviceId,
        command: DeviceCommand,
    },
}

/// What the platform layer must do with one input event.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reaction {
    /// Let the original event through unchanged. Outputs, if any, are posted after it.
    pub pass_through: bool,
    /// Events to post, in order. The original event is dropped unless `pass_through` is set.
    pub outputs: Vec<Output>,
    /// Modifiers the outputs must not carry: those of the shortcut that produced them, which the
    /// user is holding.
    pub lift: Modifiers,
    /// The layer in effect changed (show it in the HUD).
    pub layer_changed: bool,
}

/// Two taps of a key make a double tap when the second press comes less than this after the first
/// one, as for a double click, and is released less than this after it.
pub const DOUBLE_TAP: Duration = Duration::from_millis(400);

/// A key tapped alone, which a second tap may turn into a double tap.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Tap {
    key: Key,
    /// Both taps come from one device, so that a shortcut's `devices` hold for both.
    device: DeviceId,
    /// When the tap under way was pressed.
    at: Duration,
    /// The second tap is under way.
    second: bool,
    /// The key is down.
    down: bool,
}

/// What a press did, remembered so that its release undoes exactly that, whatever happened to
/// the layers in between. This is what keeps keys and layers from getting stuck.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Pressed {
    PassThrough,
    Nothing,
    Keys(Vec<Key>),
    Media(MediaKey),
    Button(u8),
    Scroll(Cardinal),
    Text(String),
    Script(ScriptCall),
    /// Holds a layer; the layer itself is in `LayerEngine::held`.
    Hold,
    /// Holds a command of this device (`DeviceCommand::held`).
    Device(DeviceId, DeviceCommand),
}

/// A press the engine is following until its release.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Held {
    pressed: Pressed,
    /// The key the system would see from this press, for release shortcuts.
    key: Option<Key>,
    /// The modifiers of the shortcut that handled the press, if one did.
    lift: Modifiers,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Target {
    Key(Key),
    Media(MediaKey),
    Button(u8),
}

impl Target {
    fn down(self) -> Output {
        match self {
            Target::Key(key) => Output::KeyDown(key),
            Target::Media(media) => Output::MediaDown(media),
            Target::Button(button) => Output::ButtonDown(button),
        }
    }

    fn up(self) -> Output {
        match self {
            Target::Key(key) => Output::KeyUp(key),
            Target::Media(media) => Output::MediaUp(media),
            Target::Button(button) => Output::ButtonUp(button),
        }
    }
}

type Source = (DeviceId, InputId);

/// The layer engine. Pure state machine: the platform layer feeds it every press and release of
/// the devices Neuron manages, and posts the outputs it returns.
///
/// The layer in effect is the highest engaged layer; the base layer (index 0) is always engaged.
/// An input it leaves transparent takes its action from the layers below it, in order (see
/// `Profile::lookup`). What a press resolves to is then matched against the shortcuts.
#[derive(Clone, Debug)]
pub struct LayerEngine {
    profile: Profile,
    profile_id: Option<ProfileId>,
    shortcuts: Shortcuts,
    pressed: BTreeMap<Source, Held>,
    /// Layers engaged by `Hold` inputs, keyed by the input holding them.
    held: BTreeMap<Source, usize>,
    toggled: BTreeSet<usize>,
    one_shot: Option<usize>,
    /// The toggled layer `move_to` picked, until it is no longer toggled.
    picked: Option<usize>,
    /// How many presses hold each output down: an output goes up when the last of them is released.
    down: BTreeMap<Target, u32>,
    /// The time of the event being handled, on any clock that only goes forward.
    now: Duration,
    /// The key tapped alone last, for double taps.
    tap: Option<Tap>,
}

impl LayerEngine {
    pub fn new(profile: Profile) -> LayerEngine {
        LayerEngine {
            profile,
            profile_id: None,
            shortcuts: Shortcuts::default(),
            pressed: BTreeMap::new(),
            held: BTreeMap::new(),
            toggled: BTreeSet::new(),
            one_shot: None,
            picked: None,
            down: BTreeMap::new(),
            now: Duration::ZERO,
            tap: None,
        }
    }

    /// The time of the next event, for double taps.
    pub fn set_time(&mut self, now: Duration) {
        self.now = now;
    }

    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    /// The id of the profile in use, which shortcuts limited to some profiles look at.
    pub fn set_profile_id(&mut self, id: Option<ProfileId>) {
        self.profile_id = id;
    }

    pub fn set_shortcuts(&mut self, shortcuts: Shortcuts) {
        self.shortcuts = shortcuts;
        // A tap made under other shortcuts (or none, while the editor records a key) counts for
        // nothing.
        self.tap = None;
    }

    /// Something happened that Neuron does not route, such as Caps Lock: no double tap spans it.
    pub fn interrupt(&mut self) {
        self.tap = None;
    }

    /// Time since the tap under way was pressed, if it is within `DOUBLE_TAP`. A clock that went
    /// back counts as too long.
    fn tap_in_time(&self, tap: &Tap) -> bool {
        self.now.checked_sub(tap.at).is_some_and(|elapsed| elapsed < DOUBLE_TAP)
    }

    /// Index of the layer in effect.
    pub fn current_layer(&self) -> usize {
        self.layer_without(|_, _| false)
    }

    /// Preview the layer after releasing a group of inputs, without firing any actions.
    pub fn layer_without(&self, releases: impl Fn(&DeviceId, &InputId) -> bool) -> usize {
        self.held
            .iter()
            .filter_map(|((device, input), layer)| (!releases(device, input)).then_some(layer))
            .chain(&self.toggled)
            .chain(&self.one_shot)
            .copied()
            .max()
            .unwrap_or(0)
    }

    pub fn current_layer_id(&self) -> Option<&LayerId> {
        self.profile.layers.get(self.current_layer()).map(|layer| &layer.id)
    }

    /// Whether the layer in effect is the one `move_to` picked, rather than one inputs engaged.
    pub fn layer_picked(&self) -> bool {
        self.picked.is_some_and(|picked| picked == self.current_layer())
    }

    /// Whether the engine saw `input` go down and not up yet.
    pub fn is_pressed(&self, device: &DeviceId, input: &InputId) -> bool {
        self.pressed.contains_key(&(device.clone(), input.clone()))
    }

    /// A press of an input that sends no key, or where shortcuts do not matter.
    pub fn press(&mut self, device: &DeviceId, input: &InputId) -> Reaction {
        self.press_key(device, input, None, Modifiers::NONE)
    }

    pub fn release(&mut self, device: &DeviceId, input: &InputId) -> Reaction {
        self.release_key(device, input, None)
    }

    /// A press of `input`. `key` is the key the system would see if the press went through, and
    /// `modifiers` those in effect just before it: shortcuts match what the layers make of them.
    pub fn press_key(
        &mut self,
        device: &DeviceId,
        input: &InputId,
        key: Option<Key>,
        modifiers: Modifiers,
    ) -> Reaction {
        let source = (device.clone(), input.clone());
        if let Some(held) = self.pressed.get(&source) {
            // A key held long enough to repeat is no tap.
            self.tap = None;
            return Reaction { lift: held.lift, ..Self::repeat(&held.pressed) };
        }
        let before = self.current_layer();
        let layer_action = self.profile.lookup(before, device, input).map(|(_, action)| action.clone());
        // What the press amounts to: the key itself when the layers pass it through, or the last
        // key of a `keys` action along with the action's own modifiers.
        let (key, modifiers) = match &layer_action {
            None => (key, modifiers),
            Some(Action::Keys { keys }) => match keys.split_last() {
                Some((last, rest)) => {
                    (Some(*last), rest.iter().fold(modifiers, |set, key| set | Modifiers::of_key(*key)))
                }
                None => (None, modifiers),
            },
            Some(_) => (None, modifiers),
        };
        // A tap counts when the key is pressed alone: no other input held, no modifier in effect
        // (a modifier held from before Neuron started, or one of a `keys` action).
        let lone = self.pressed.is_empty() && modifiers.is_empty();
        self.tap = match (self.tap.take(), key) {
            (Some(tap), Some(key))
                if lone
                    && !tap.down
                    && !tap.second
                    && same_key(tap.key, key)
                    && &tap.device == device
                    && self.tap_in_time(&tap) =>
            {
                Some(Tap { second: true, down: true, at: self.now, ..tap })
            }
            (_, Some(key)) if lone => {
                Some(Tap { key, device: device.clone(), at: self.now, second: false, down: true })
            }
            _ => None,
        };
        let shortcut = key.and_then(|key| {
            self.shortcuts.find(Trigger::Press, key, modifiers, self.profile_id.as_deref(), device).cloned()
        });
        let (action, lift, combo) = match shortcut {
            Some(shortcut) => {
                let combo = key.map(|key| combo_name(shortcut.modifiers, key));
                (Some(shortcut.action), shortcut.modifiers, combo)
            }
            None => (layer_action, Modifiers::NONE, None),
        };
        let mut reaction = Reaction { lift, ..Reaction::default() };
        let pressed = self.start(action.as_ref(), &source, combo, false, &mut reaction);
        // A one-shot layer lasts for exactly one press whose action is not itself a layer action.
        if !matches!(action, Some(Action::Layer { .. })) {
            self.one_shot = None;
        }
        self.pressed.insert(source, Held { pressed, key, lift });
        reaction.layer_changed = self.current_layer() != before;
        reaction
    }

    /// A release of `input`. `key` is the key the system would see, for a press the engine did not
    /// see. Release shortcuts fire on top of whatever the release does.
    pub fn release_key(&mut self, device: &DeviceId, input: &InputId, key: Option<Key>) -> Reaction {
        let source = (device.clone(), input.clone());
        let before = self.current_layer();
        let mut reaction = Reaction::default();
        let held = self.pressed.remove(&source);
        // Only a press the engine saw can end a tap.
        let seen = held.is_some();
        let key = held.as_ref().map_or(key, |held| held.key);
        match held {
            // Not pressed through the engine (pressed before it started): the system saw the press.
            None => reaction.pass_through = true,
            Some(held) => {
                reaction.lift = held.lift;
                self.finish(held.pressed, &source, &mut reaction);
            }
        }
        let Some(key) = key else {
            reaction.layer_changed = self.current_layer() != before;
            return reaction;
        };
        // The end of a tap: the first one waits for a second, the second one makes a double tap
        // unless it was held too long.
        let double = match self.tap.take() {
            Some(tap) if seen && tap.down && same_key(tap.key, key) && &tap.device == device => {
                let double = tap.second && self.tap_in_time(&tap);
                if !tap.second {
                    self.tap = Some(Tap { down: false, ..tap });
                }
                double
            }
            other => {
                self.tap = other;
                false
            }
        };
        let triggers = [Some(Trigger::Release), double.then_some(Trigger::Double)];
        for on in triggers.into_iter().flatten() {
            let profile = self.profile_id.as_deref();
            let Some(shortcut) = self.shortcuts.find(on, key, Modifiers::NONE, profile, device).cloned() else {
                continue;
            };
            // Pressed and released at once: these shortcuts have nothing to hold.
            let mut tap = Reaction::default();
            let combo = Some(combo_name(Modifiers::NONE, key));
            let pressed = self.start(Some(&shortcut.action), &source, combo, true, &mut tap);
            self.finish(pressed, &source, &mut tap);
            reaction.outputs.extend(tap.outputs);
            // Their outputs must keep the modifiers held; masking only mattered for key downs,
            // and the press's are gone.
            reaction.lift = Modifiers::NONE;
        }
        reaction.layer_changed = self.current_layer() != before;
        reaction
    }

    /// Carries out the press of `action` (`None`: let the event through). `combo` and `release`
    /// say which shortcut fired, for scripts.
    fn start(
        &mut self,
        action: Option<&Action>,
        source: &Source,
        combo: Option<String>,
        release: bool,
        reaction: &mut Reaction,
    ) -> Pressed {
        match action {
            // The stick resolves combined corners before dispatching individual inputs.
            // A misplaced combination in a hand-edited profile must not swallow a key.
            None | Some(Action::CombineDirections) => {
                reaction.pass_through = true;
                Pressed::PassThrough
            }
            Some(Action::Disabled) => Pressed::Nothing,
            Some(Action::Keys { keys }) => {
                for key in keys {
                    self.output_down(Target::Key(*key), &mut reaction.outputs);
                }
                Pressed::Keys(keys.clone())
            }
            Some(Action::Media { media }) => {
                self.output_down(Target::Media(*media), &mut reaction.outputs);
                Pressed::Media(*media)
            }
            Some(Action::Button { button }) => {
                self.output_down(Target::Button(*button), &mut reaction.outputs);
                Pressed::Button(*button)
            }
            Some(Action::Scroll { direction }) => {
                reaction.outputs.push(Output::Scroll(*direction));
                Pressed::Scroll(*direction)
            }
            Some(Action::Text { text }) => {
                reaction.outputs.push(Output::Text(text.clone()));
                Pressed::Text(text.clone())
            }
            Some(Action::Script { code }) => {
                let call = ScriptCall {
                    code: code.clone(),
                    // A script on a layer gets the input; one on a shortcut gets the combination.
                    input: combo.is_none().then(|| source.1.to_string()),
                    combo,
                    device: Some(source.0.to_string()),
                    release,
                    ..ScriptCall::default()
                };
                reaction.outputs.push(Output::Script(call.clone()));
                Pressed::Script(call)
            }
            Some(Action::Layer { mode, layer }) => match self.profile.layer_index(layer) {
                Some(target) => self.engage(*mode, target, source),
                None => Pressed::Nothing,
            },
            Some(Action::Profile { profile }) => {
                reaction.outputs.push(Output::Profile(profile.clone()));
                Pressed::Nothing
            }
            // Not repeated: held, a DPI step moves one stage, as the mouse's own buttons do.
            Some(Action::Device { device, command }) => {
                reaction.outputs.push(Output::Device { device: device.clone(), command: *command });
                if command.held() { Pressed::Device(device.clone(), *command) } else { Pressed::Nothing }
            }
        }
    }

    /// Undoes what a press did.
    fn finish(&mut self, pressed: Pressed, source: &Source, reaction: &mut Reaction) {
        match pressed {
            Pressed::PassThrough => reaction.pass_through = true,
            Pressed::Nothing | Pressed::Scroll(_) | Pressed::Text(_) | Pressed::Script(_) => {}
            Pressed::Keys(keys) => {
                for key in keys.iter().rev() {
                    self.output_up(Target::Key(*key), &mut reaction.outputs);
                }
            }
            Pressed::Media(media) => self.output_up(Target::Media(media), &mut reaction.outputs),
            Pressed::Button(button) => self.output_up(Target::Button(button), &mut reaction.outputs),
            Pressed::Hold => {
                self.held.remove(source);
            }
            Pressed::Device(device, command) => reaction.outputs.push(Output::DeviceRelease { device, command }),
        }
    }

    /// Whether an input of `device` is down, as the engine knows: its release is still to come.
    pub fn holds(&self, device: &DeviceId) -> bool {
        self.pressed.keys().chain(self.held.keys()).any(|(held_on, _)| held_on == device)
            || self.tap.as_ref().is_some_and(|tap| tap.device == *device)
    }

    /// Releases every output and device command the engine holds and goes back to the base layer,
    /// for instance when Neuron is disabled. Inputs still physically held are then ignored until released,
    /// except those that were passed through, whose release still reaches the system.
    pub fn reset(&mut self) -> Vec<Output> {
        let mut outputs: Vec<Output> = std::mem::take(&mut self.down).into_keys().rev().map(Target::up).collect();
        self.held.clear();
        self.toggled.clear();
        self.one_shot = None;
        self.picked = None;
        self.tap = None;
        for held in self.pressed.values_mut() {
            if let Pressed::Device(device, command) = &held.pressed {
                outputs.push(Output::DeviceRelease { device: device.clone(), command: *command });
            }
            if held.pressed != Pressed::PassThrough {
                // Ignored until released: no release shortcut either, from this profile or the next.
                held.pressed = Pressed::Nothing;
                held.key = None;
                held.lift = Modifiers::NONE;
            }
        }
        outputs
    }

    /// Switches to another profile, starting from its base layer.
    pub fn set_profile(&mut self, profile: Profile) -> Vec<Output> {
        let outputs = self.reset();
        self.profile = profile;
        outputs
    }

    /// Puts `layer` in effect as a `move_to` action would, for a choice made away from the devices,
    /// such as in the menu bar: a `toggle` of it or any `move_to` disengages it, and moving to the
    /// base layer goes back to it. Returns whether the layer in effect changed.
    pub fn move_to(&mut self, layer: &LayerId) -> bool {
        let Some(target) = self.profile.layer_index(layer) else {
            return false;
        };
        let before = self.current_layer();
        self.move_to_index(target);
        self.picked = (target > 0).then_some(target);
        self.current_layer() != before
    }

    fn move_to_index(&mut self, target: usize) {
        self.held.clear();
        self.toggled.clear();
        self.one_shot = None;
        self.picked = None;
        if target > 0 {
            self.toggled.insert(target);
        }
    }

    fn engage(&mut self, mode: LayerMode, target: usize, source: &Source) -> Pressed {
        match mode {
            LayerMode::Hold => {
                if target > 0 {
                    self.held.insert(source.clone(), target);
                }
                return Pressed::Hold;
            }
            LayerMode::Toggle => {
                if target > 0 && !self.toggled.remove(&target) {
                    self.toggled.insert(target);
                } else if self.picked == Some(target) {
                    // Toggled off: toggled on again, it is the input's doing.
                    self.picked = None;
                }
            }
            LayerMode::MoveTo => self.move_to_index(target),
            LayerMode::OneShot => {
                if target > 0 {
                    self.one_shot = Some(target);
                }
            }
        }
        Pressed::Nothing
    }

    /// The system auto-repeats a held key by sending its press again.
    fn repeat(pressed: &Pressed) -> Reaction {
        let outputs = match pressed {
            Pressed::PassThrough => return Reaction { pass_through: true, ..Reaction::default() },
            Pressed::Keys(keys) => keys.last().map(|k| Output::KeyRepeat(*k)).into_iter().collect(),
            Pressed::Media(media) => vec![Output::MediaRepeat(*media)],
            Pressed::Scroll(direction) => vec![Output::Scroll(*direction)],
            Pressed::Text(text) => vec![Output::Text(text.clone())],
            Pressed::Script(call) => vec![Output::Script(ScriptCall { repeat: true, ..call.clone() })],
            Pressed::Nothing | Pressed::Button(_) | Pressed::Hold | Pressed::Device(..) => Vec::new(),
        };
        Reaction { outputs, ..Reaction::default() }
    }

    fn output_down(&mut self, target: Target, outputs: &mut Vec<Output>) {
        let count = self.down.entry(target).or_insert(0);
        if *count == 0 {
            outputs.push(target.down());
        }
        *count += 1;
    }

    fn output_up(&mut self, target: Target, outputs: &mut Vec<Output>) {
        let Some(count) = self.down.get_mut(&target) else { return };
        *count -= 1;
        if *count == 0 {
            self.down.remove(&target);
            outputs.push(target.up());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::Layer;

    const NAGA: &str = "1532:00e8";
    const DEFY: &str = "35ef:0012";
    const TARTARUS: &str = "1532:02eb";

    fn key(name: &str) -> Key {
        Key::from_name(name).unwrap()
    }

    fn i(id: &str) -> InputId {
        id.into()
    }

    /// Base, Hypershift held with the Naga ring-finger click, a numpad toggled from the Defy, and a
    /// game layer reached with "move to".
    fn profile() -> Profile {
        Profile {
            name: "Test".into(),
            layers: vec![
                Layer::new("base", "Base")
                    .bind(NAGA, "ring_click", Action::layer(LayerMode::Hold, "hypershift"))
                    .bind(NAGA, "back", Action::keys(&[key("left_shift"), key("1")]))
                    .bind(DEFY, "thumb_1", Action::layer(LayerMode::Toggle, "numpad"))
                    .bind(DEFY, "thumb_2", Action::layer(LayerMode::MoveTo, "game"))
                    .bind(DEFY, "thumb_3", Action::layer(LayerMode::MoveTo, "base"))
                    .bind(DEFY, "thumb_4", Action::layer(LayerMode::OneShot, "hypershift"))
                    .bind(DEFY, "r2c1", Action::keys(&[key("y")])),
                Layer::new("hypershift", "Hypershift").bind(NAGA, "side_1", Action::keys(&[key("f1")])).bind(
                    DEFY,
                    "r2c1",
                    Action::Disabled,
                ),
                Layer::new("numpad", "Numpad").bind(DEFY, "r3c8", Action::keys(&[key("1")])),
                Layer::new("game", "Game").bind(TARTARUS, "stick_up", Action::keys(&[key("w")])),
            ],
        }
    }

    fn engine() -> LayerEngine {
        LayerEngine::new(profile())
    }

    fn naga() -> DeviceId {
        NAGA.into()
    }

    fn defy() -> DeviceId {
        DEFY.into()
    }

    fn tartarus() -> DeviceId {
        TARTARUS.into()
    }

    fn outputs(outputs: &[Output]) -> Reaction {
        Reaction { outputs: outputs.to_vec(), ..Reaction::default() }
    }

    fn pass() -> Reaction {
        Reaction { pass_through: true, ..Reaction::default() }
    }

    fn layer_changed() -> Reaction {
        Reaction { layer_changed: true, ..Reaction::default() }
    }

    fn tap(e: &mut LayerEngine, device: &DeviceId, input: &str) {
        e.press(device, &i(input));
        e.release(device, &i(input));
    }

    #[test]
    fn unbound_inputs_pass_through() {
        let mut e = engine();
        assert_eq!(e.press(&naga(), &i("side_2")), pass());
        assert_eq!(e.release(&naga(), &i("side_2")), pass());
        assert_eq!(e.press(&"046d:c52b".into(), &i("key:a")), pass());
    }

    #[test]
    fn keys_press_in_order_and_release_in_reverse() {
        let mut e = engine();
        assert_eq!(
            e.press(&naga(), &i("back")),
            outputs(&[Output::KeyDown(key("left_shift")), Output::KeyDown(key("1"))])
        );
        assert_eq!(
            e.release(&naga(), &i("back")),
            outputs(&[Output::KeyUp(key("1")), Output::KeyUp(key("left_shift"))])
        );
    }

    #[test]
    fn hold_engages_a_layer_while_held() {
        let mut e = engine();
        assert_eq!(e.press(&naga(), &i("ring_click")), layer_changed());
        assert_eq!(e.current_layer_id(), Some(&"hypershift".into()));
        assert_eq!(e.press(&naga(), &i("side_1")), outputs(&[Output::KeyDown(key("f1"))]));
        assert_eq!(e.release(&naga(), &i("side_1")), outputs(&[Output::KeyUp(key("f1"))]));
        assert_eq!(e.release(&naga(), &i("ring_click")), layer_changed());
        assert_eq!(e.current_layer(), 0);
        assert_eq!(e.press(&naga(), &i("side_1")), pass());
    }

    #[test]
    fn a_release_undoes_its_own_press_even_after_the_layer_changed() {
        let mut e = engine();
        e.press(&naga(), &i("ring_click"));
        assert_eq!(e.press(&naga(), &i("side_1")), outputs(&[Output::KeyDown(key("f1"))]));
        e.release(&naga(), &i("ring_click"));
        // Released on the base layer, where side 1 is unbound: F1 still goes up.
        assert_eq!(e.release(&naga(), &i("side_1")), outputs(&[Output::KeyUp(key("f1"))]));

        // And the other way round: pressed on the base layer, released on Hypershift.
        assert_eq!(e.press(&naga(), &i("side_1")), pass());
        e.press(&naga(), &i("ring_click"));
        assert_eq!(e.release(&naga(), &i("side_1")), pass());
    }

    #[test]
    fn a_device_holds_its_inputs_until_they_are_released() {
        let mut e = engine();
        e.press(&naga(), &i("ring_click"));
        assert_eq!(e.press(&naga(), &i("side_1")), outputs(&[Output::KeyDown(key("f1"))]));
        assert!(e.holds(&naga()) && !e.holds(&defy()));
        e.release(&naga(), &i("side_1"));
        assert!(e.holds(&naga()));
        e.release(&naga(), &i("ring_click"));
        assert!(!e.holds(&naga()));
    }

    #[test]
    fn layers_hold_inputs_of_every_device() {
        let mut e = engine();
        assert_eq!(e.press(&defy(), &i("r2c1")), outputs(&[Output::KeyDown(key("y"))]));
        e.release(&defy(), &i("r2c1"));
        e.press(&naga(), &i("ring_click"));
        // Hypershift, held on the Naga, disables a key of the Defy.
        assert_eq!(e.press(&defy(), &i("r2c1")), Reaction::default());
        assert_eq!(e.release(&defy(), &i("r2c1")), Reaction::default());
    }

    #[test]
    fn transparent_inputs_inherit_from_the_layers_below_engaged_or_not() {
        let mut e = engine();
        tap(&mut e, &defy(), "thumb_1");
        assert_eq!(e.current_layer_id(), Some(&"numpad".into()));
        assert_eq!(e.press(&defy(), &i("r3c8")), outputs(&[Output::KeyDown(key("1"))]));
        // Numpad leaves side 1 transparent: it inherits Hypershift's F1 although Hypershift is not held.
        assert_eq!(e.press(&naga(), &i("side_1")), outputs(&[Output::KeyDown(key("f1"))]));
    }

    #[test]
    fn the_highest_engaged_layer_wins() {
        let mut e = engine();
        tap(&mut e, &defy(), "thumb_1");
        // Holding Hypershift under the numpad does not change the layer in effect.
        assert_eq!(e.press(&naga(), &i("ring_click")), Reaction::default());
        assert_eq!(e.current_layer_id(), Some(&"numpad".into()));
        assert_eq!(e.release(&naga(), &i("ring_click")), Reaction::default());
    }

    #[test]
    fn toggle_engages_then_disengages() {
        let mut e = engine();
        assert_eq!(e.press(&defy(), &i("thumb_1")), layer_changed());
        assert_eq!(e.release(&defy(), &i("thumb_1")), Reaction::default());
        assert_eq!(e.press(&defy(), &i("thumb_1")), layer_changed());
        assert_eq!(e.current_layer(), 0);
    }

    #[test]
    fn move_to_replaces_every_engaged_layer() {
        let mut e = engine();
        tap(&mut e, &defy(), "thumb_1");
        e.press(&naga(), &i("ring_click"));
        assert_eq!(e.press(&defy(), &i("thumb_2")), layer_changed());
        assert_eq!(e.current_layer_id(), Some(&"game".into()));
        // The hold it cleared no longer counts when its input is released.
        assert_eq!(e.release(&naga(), &i("ring_click")), Reaction::default());
        assert_eq!(e.press(&tartarus(), &i("stick_up")), outputs(&[Output::KeyDown(key("w"))]));
        e.release(&tartarus(), &i("stick_up"));
        // Moving to the base layer goes back to it.
        e.release(&defy(), &i("thumb_2"));
        assert_eq!(e.press(&defy(), &i("thumb_3")), layer_changed());
        assert_eq!(e.current_layer(), 0);
    }

    #[test]
    fn move_to_from_outside_the_devices() {
        let mut e = engine();
        e.press(&naga(), &i("ring_click"));
        assert!(e.move_to(&"game".into()));
        assert_eq!(e.current_layer_id(), Some(&"game".into()));
        assert!(e.layer_picked());
        // The hold it cleared no longer counts when its input is released.
        assert_eq!(e.release(&naga(), &i("ring_click")), Reaction::default());
        assert!(!e.move_to(&"game".into()));
        assert!(!e.move_to(&"nowhere".into()));
        assert!(e.move_to(&"base".into()));
        assert_eq!(e.current_layer(), 0);
        assert!(!e.layer_picked());
    }

    #[test]
    fn a_picked_layer_stays_picked_until_toggled_off() {
        let mut e = engine();
        e.move_to(&"hypershift".into());
        // A higher layer engaged on top hides it; disengaged, the picked layer is back.
        tap(&mut e, &defy(), "thumb_1");
        assert!(!e.layer_picked());
        tap(&mut e, &defy(), "thumb_1");
        assert!(e.layer_picked());
        // Picked numpad, toggled off and on again by its input: the input's doing now.
        e.move_to(&"numpad".into());
        tap(&mut e, &defy(), "thumb_1");
        assert_eq!(e.current_layer(), 0);
        tap(&mut e, &defy(), "thumb_1");
        assert_eq!(e.current_layer_id(), Some(&"numpad".into()));
        assert!(!e.layer_picked());
    }

    #[test]
    fn one_shot_lasts_for_one_press() {
        let mut e = engine();
        assert_eq!(e.press(&defy(), &i("thumb_4")), layer_changed());
        e.release(&defy(), &i("thumb_4"));
        assert_eq!(
            e.press(&naga(), &i("side_1")),
            Reaction { outputs: vec![Output::KeyDown(key("f1"))], layer_changed: true, ..Reaction::default() }
        );
        assert_eq!(e.current_layer(), 0);
        assert_eq!(e.release(&naga(), &i("side_1")), outputs(&[Output::KeyUp(key("f1"))]));
        assert_eq!(e.press(&naga(), &i("side_1")), pass());
    }

    #[test]
    fn auto_repeat_repeats_the_last_key_only() {
        let mut e = engine();
        e.press(&naga(), &i("back"));
        assert_eq!(e.press(&naga(), &i("back")), outputs(&[Output::KeyRepeat(key("1"))]));
        assert_eq!(e.press(&naga(), &i("side_2")), pass());
        assert_eq!(e.press(&naga(), &i("side_2")), pass());
        e.press(&naga(), &i("ring_click"));
        assert_eq!(e.press(&naga(), &i("ring_click")), Reaction::default());
        assert_eq!(e.current_layer(), 1);
    }

    #[test]
    fn an_output_shared_by_two_inputs_goes_up_with_the_last_one() {
        let mut e = LayerEngine::new(Profile {
            name: "Shared".into(),
            layers: vec![Layer::new("base", "Base").bind(TARTARUS, "stick_up", Action::keys(&[key("w")])).bind(
                DEFY,
                "r2c2",
                Action::keys(&[key("w")]),
            )],
        });
        assert_eq!(e.press(&tartarus(), &i("stick_up")), outputs(&[Output::KeyDown(key("w"))]));
        assert_eq!(e.press(&defy(), &i("r2c2")), Reaction::default());
        assert_eq!(e.release(&tartarus(), &i("stick_up")), Reaction::default());
        assert_eq!(e.release(&defy(), &i("r2c2")), outputs(&[Output::KeyUp(key("w"))]));
    }

    #[test]
    fn reset_releases_everything_and_swallows_pending_releases() {
        let mut e = engine();
        e.press(&naga(), &i("ring_click"));
        e.press(&naga(), &i("side_1"));
        e.press(&naga(), &i("side_2"));
        assert_eq!(e.reset(), vec![Output::KeyUp(key("f1"))]);
        assert_eq!(e.current_layer(), 0);
        assert_eq!(e.release(&naga(), &i("side_1")), Reaction::default());
        assert_eq!(e.release(&naga(), &i("ring_click")), Reaction::default());
        // A passed-through press still gets its release to the system.
        assert_eq!(e.release(&naga(), &i("side_2")), pass());
    }

    #[test]
    fn releases_without_a_press_pass_through() {
        assert_eq!(engine().release(&naga(), &i("side_1")), pass());
    }

    #[test]
    fn mouse_buttons() {
        let mut e = LayerEngine::new(Profile {
            name: "Buttons".into(),
            layers: vec![Layer::new("base", "Base").bind(DEFY, "thumb_1", Action::Button { button: 1 })],
        });
        assert_eq!(e.press(&defy(), &i("thumb_1")), outputs(&[Output::ButtonDown(1)]));
        assert_eq!(e.release(&defy(), &i("thumb_1")), outputs(&[Output::ButtonUp(1)]));
    }

    #[test]
    fn a_scroll_scrolls_on_each_press_and_repeat() {
        let left = Action::Scroll { direction: Cardinal::Left };
        let mut e = LayerEngine::new(Profile {
            name: "Scroll".into(),
            layers: vec![Layer::new("base", "Base").bind(NAGA, "tilt_left", left)],
        });
        let tilt = (DeviceId::from(NAGA), i("tilt_left"));
        assert_eq!(e.press(&tilt.0, &tilt.1), outputs(&[Output::Scroll(Cardinal::Left)]));
        assert_eq!(e.press(&tilt.0, &tilt.1), outputs(&[Output::Scroll(Cardinal::Left)]));
        // Nothing was held: the release posts nothing.
        assert_eq!(e.release(&tilt.0, &tilt.1), Reaction::default());
    }

    #[test]
    fn media_keys_go_down_repeat_and_up() {
        let volume_up = Action::Media { media: MediaKey::VolumeUp };
        let base = Layer::new("base", "Base").bind(TARTARUS, "r3c4", volume_up.clone()).bind(DEFY, "r0c2", volume_up);
        let mut e = LayerEngine::new(Profile { name: "Media".into(), layers: vec![base] });
        assert_eq!(e.press(&tartarus(), &i("r3c4")), outputs(&[Output::MediaDown(MediaKey::VolumeUp)]));
        assert_eq!(e.press(&tartarus(), &i("r3c4")), outputs(&[Output::MediaRepeat(MediaKey::VolumeUp)]));
        // Shared with another held input, it goes up with the last one, like a key.
        assert_eq!(e.press(&defy(), &i("r0c2")), Reaction::default());
        assert_eq!(e.release(&tartarus(), &i("r3c4")), Reaction::default());
        assert_eq!(e.release(&defy(), &i("r0c2")), outputs(&[Output::MediaUp(MediaKey::VolumeUp)]));
    }

    #[test]
    fn tolerates_broken_profiles() {
        let mut e = LayerEngine::new(Profile {
            name: "Broken".into(),
            layers: vec![
                Layer::new("base", "Base")
                    .bind(NAGA, "side_1", Action::layer(LayerMode::Hold, "missing"))
                    .bind(NAGA, "side_2", Action::layer(LayerMode::Toggle, "base"))
                    .bind(NAGA, "side_3", Action::layer(LayerMode::OneShot, "base")),
            ],
        });
        for input in ["side_1", "side_2", "side_3"] {
            assert_eq!(e.press(&naga(), &i(input)), Reaction::default());
            assert_eq!(e.release(&naga(), &i(input)), Reaction::default());
        }
        assert_eq!(e.current_layer(), 0);

        let mut empty = LayerEngine::new(Profile { name: "Empty".into(), layers: vec![] });
        assert_eq!(empty.press(&naga(), &i("side_1")), pass());
        assert_eq!(empty.current_layer_id(), None);
    }

    #[test]
    fn set_profile_starts_from_the_new_base_layer() {
        let mut e = engine();
        e.press(&naga(), &i("ring_click"));
        e.press(&naga(), &i("side_1"));
        assert_eq!(e.set_profile(profile()), vec![Output::KeyUp(key("f1"))]);
        assert_eq!(e.current_layer(), 0);
        assert_eq!(e.release(&naga(), &i("side_1")), Reaction::default());
        assert_eq!(e.release(&naga(), &i("ring_click")), Reaction::default());
    }

    #[test]
    fn switching_profiles_releases_a_remapped_drag_once() {
        let mut e = LayerEngine::new(Profile {
            name: "Drag".into(),
            layers: vec![Layer::new("base", "Base").bind(DEFY, "thumb_1", Action::Button { button: 1 })],
        });
        assert_eq!(e.press(&defy(), &i("thumb_1")), outputs(&[Output::ButtonDown(1)]));
        assert_eq!(e.set_profile(profile()), vec![Output::ButtonUp(1)]);
        assert_eq!(e.release(&defy(), &i("thumb_1")), Reaction::default());
    }

    // --- Shortcuts -----------------------------------------------------------------------------

    fn text(text: &str) -> Action {
        Action::Text { text: text.into() }
    }

    fn typed(text: &str) -> Output {
        Output::Text(text.into())
    }

    /// F17 types "(" from the Defy in the `desk` profile; ⌥H types "x"; releasing ⌥ types "!".
    fn with_shortcuts() -> LayerEngine {
        let mut e = engine();
        e.set_profile_id(Some("desk".into()));
        e.set_shortcuts(Shortcuts {
            shortcuts: vec![
                crate::Shortcut {
                    modifiers: Modifiers::NONE,
                    key: key("f17"),
                    on: Trigger::Press,
                    profiles: Some(vec!["desk".into()]),
                    devices: Some(vec![defy()]),
                    action: text("("),
                },
                crate::Shortcut {
                    modifiers: Modifiers::ALT,
                    key: key("y"),
                    on: Trigger::Press,
                    profiles: None,
                    devices: None,
                    action: text("x"),
                },
                crate::Shortcut {
                    modifiers: Modifiers::NONE,
                    key: key("left_alt"),
                    on: Trigger::Release,
                    profiles: None,
                    devices: None,
                    action: text("!"),
                },
            ],
        });
        e
    }

    #[test]
    fn a_shortcut_replaces_a_key_that_would_pass_through() {
        let mut e = with_shortcuts();
        assert_eq!(e.press_key(&defy(), &i("key:f17"), Some(key("f17")), Modifiers::NONE), outputs(&[typed("(")]));
        // Held, it types again as the key repeats; its release reaches nothing.
        assert_eq!(e.press_key(&defy(), &i("key:f17"), Some(key("f17")), Modifiers::NONE), outputs(&[typed("(")]));
        assert_eq!(e.release_key(&defy(), &i("key:f17"), Some(key("f17"))), Reaction::default());
        // Not from the Defy, or in another profile: F17 goes through.
        assert_eq!(e.press_key(&naga(), &i("key:f17"), Some(key("f17")), Modifiers::NONE), pass());
        e.set_profile_id(Some("elden".into()));
        assert_eq!(e.press_key(&defy(), &i("key:f17"), Some(key("f17")), Modifiers::NONE), pass());
    }

    #[test]
    fn a_shortcut_matches_what_the_layers_make_of_a_press() {
        let mut e = with_shortcuts();
        // r2c1 sends Y on the base layer: ⌥ + r2c1 is ⌥Y.
        let reaction = e.press_key(&defy(), &i("r2c1"), Some(key("q")), Modifiers::ALT);
        assert_eq!(reaction, Reaction { outputs: vec![typed("x")], lift: Modifiers::ALT, ..Reaction::default() });
        assert_eq!(e.release_key(&defy(), &i("r2c1"), None), Reaction { lift: Modifiers::ALT, ..Reaction::default() });
        // Without ⌥, the layer's action runs.
        assert_eq!(
            e.press_key(&defy(), &i("r2c1"), Some(key("q")), Modifiers::NONE),
            outputs(&[Output::KeyDown(key("y"))])
        );
    }

    #[test]
    fn a_keys_action_brings_its_own_modifiers() {
        let mut e = with_shortcuts();
        // "back" sends ⇧1: with ⌥ held as well, that is ⌥⇧1, which no shortcut takes.
        let reaction = e.press_key(&naga(), &i("back"), Some(key("4")), Modifiers::ALT);
        assert_eq!(reaction, outputs(&[Output::KeyDown(key("left_shift")), Output::KeyDown(key("1"))]));
    }

    #[test]
    fn release_shortcuts_fire_on_top_of_the_release() {
        let mut e = with_shortcuts();
        assert_eq!(e.press_key(&defy(), &i("key:left_alt"), Some(key("left_alt")), Modifiers::NONE), pass());
        let released = e.release_key(&defy(), &i("key:left_alt"), Some(key("left_alt")));
        assert_eq!(released, Reaction { pass_through: true, outputs: vec![typed("!")], ..Reaction::default() });
        // Either side, and even for a press made before the engine started.
        let released = e.release_key(&naga(), &i("key:right_alt"), Some(key("right_alt")));
        assert_eq!(released, Reaction { pass_through: true, outputs: vec![typed("!")], ..Reaction::default() });
    }

    #[test]
    fn a_profile_action_asks_the_app_once() {
        let mut e = LayerEngine::new(Profile {
            name: "Desk".into(),
            layers: vec![Layer::new("base", "Base").bind(NAGA, "side_1", Action::Profile { profile: "elden".into() })],
        });
        let asked = Reaction { outputs: vec![Output::Profile("elden".into())], ..Reaction::default() };
        assert_eq!(e.press(&naga(), &i("side_1")), asked);
        // Held, it asks nothing more, and its release does nothing.
        assert_eq!(e.press(&naga(), &i("side_1")), Reaction::default());
        assert_eq!(e.release(&naga(), &i("side_1")), Reaction::default());
    }

    fn device(device: &str, command: DeviceCommand) -> Action {
        Action::Device { device: device.into(), command }
    }

    #[test]
    fn a_device_command_goes_to_its_device_once_per_press() {
        // A Naga button steps the DPI of another mouse.
        let step = DeviceCommand::Dpi { step: crate::DpiStep::Up };
        let mut e = LayerEngine::new(Profile {
            name: "Desk".into(),
            layers: vec![Layer::new("base", "Base").bind(NAGA, "forward", device("1532:00ab", step))],
        });
        let asked = outputs(&[Output::Device { device: "1532:00ab".into(), command: step }]);
        assert_eq!(e.press(&naga(), &i("forward")), asked);
        assert_eq!(e.press(&naga(), &i("forward")), Reaction::default());
        assert_eq!(e.release(&naga(), &i("forward")), Reaction::default());
    }

    #[test]
    fn dpi_stage_serializes_the_number_and_runs_only_on_press() {
        let target = "razer:TEST";
        let command = DeviceCommand::DpiStage { stage: 2 };
        assert_eq!(serde_json::to_value(command).unwrap(), serde_json::json!({"type":"dpi_stage","stage":2}));
        let mut engine = LayerEngine::new(Profile {
            name: "Desk".into(),
            layers: vec![Layer::new("base", "Base").bind(NAGA, "forward", device(target, command))],
        });
        assert_eq!(engine.press(&naga(), &i("forward")), outputs(&[Output::Device { device: target.into(), command }]));
        assert_eq!(engine.press(&naga(), &i("forward")), Reaction::default());
        assert_eq!(engine.release(&naga(), &i("forward")), Reaction::default());
    }

    #[test]
    fn tartarus_setting_runs_once_on_press_after_a_profile_round_trip() {
        let command = DeviceCommand::Tartarus {
            action: crate::TartarusAction::Stick {
                profile: 1,
                keymap: 2,
                setting: crate::StickSetting::ToggleOrientation,
            },
        };
        let target = "razer:TEST";
        let profile = Profile {
            name: "Desk".into(),
            layers: vec![Layer::new("base", "Base").bind(NAGA, "forward", device(target, command))],
        };
        let json = serde_json::to_string(&profile).unwrap();
        let mut e = LayerEngine::new(serde_json::from_str(&json).unwrap());
        assert_eq!(e.press(&naga(), &i("forward")), outputs(&[Output::Device { device: target.into(), command }]));
        assert_eq!(e.press(&naga(), &i("forward")), Reaction::default());
        assert_eq!(e.release(&naga(), &i("forward")), Reaction::default());
        assert!(e.reset().is_empty());
    }

    #[test]
    fn a_held_device_command_lasts_until_its_release_or_a_reset() {
        // A Naga button holds the Defy on its layer 3, another one toggles it.
        let hold = DeviceCommand::Layer { layer: 3, mode: LayerMode::Hold };
        let toggle = DeviceCommand::Layer { layer: 3, mode: LayerMode::Toggle };
        let base = Layer::new("base", "Base").bind(NAGA, "forward", device(DEFY, hold));
        let mut e = LayerEngine::new(Profile {
            name: "Desk".into(),
            layers: vec![base.bind(NAGA, "back", device(DEFY, toggle))],
        });
        let held = outputs(&[Output::Device { device: defy(), command: hold }]);
        let released = outputs(&[Output::DeviceRelease { device: defy(), command: hold }]);
        assert_eq!(e.press(&naga(), &i("forward")), held);
        assert_eq!(e.press(&naga(), &i("forward")), Reaction::default());
        assert_eq!(e.release(&naga(), &i("forward")), released);
        // Switching profiles or pausing Neuron ends it too, and the release then does nothing more.
        assert_eq!(e.press(&naga(), &i("forward")), held);
        assert_eq!(e.reset(), vec![Output::DeviceRelease { device: defy(), command: hold }]);
        assert_eq!(e.release(&naga(), &i("forward")), Reaction::default());
        // Toggling lasts no longer than the press.
        assert_eq!(e.press(&naga(), &i("back")), outputs(&[Output::Device { device: defy(), command: toggle }]));
        assert_eq!(e.release(&naga(), &i("back")), Reaction::default());
    }

    #[test]
    fn two_lone_taps_of_a_key_make_a_double_tap() {
        let mut e = engine();
        e.set_shortcuts(Shortcuts {
            shortcuts: vec![crate::Shortcut {
                modifiers: Modifiers::NONE,
                key: key("left_shift"),
                on: Trigger::Double,
                profiles: None,
                devices: None,
                action: text("search"),
            }],
        });
        let shift = |e: &mut LayerEngine, side: &str, pressed: bool, ms: u64| {
            e.set_time(Duration::from_millis(ms));
            let input = i(&format!("key:{side}_shift"));
            let key = Some(key(&format!("{side}_shift")));
            if pressed {
                e.press_key(&defy(), &input, key, Modifiers::NONE)
            } else {
                e.release_key(&defy(), &input, key)
            }
        };
        let double = Reaction { pass_through: true, outputs: vec![typed("search")], ..Reaction::default() };
        // Both taps go through; the second release fires, on either side.
        assert_eq!(shift(&mut e, "left", true, 1000), pass());
        assert_eq!(shift(&mut e, "left", false, 1080), pass());
        assert_eq!(shift(&mut e, "right", true, 1250), pass());
        assert_eq!(shift(&mut e, "right", false, 1320), double);
        // A third tap starts over.
        shift(&mut e, "left", true, 1400);
        assert_eq!(shift(&mut e, "left", false, 1450), pass());
        // Too slow: the second press comes more than DOUBLE_TAP after the first.
        shift(&mut e, "left", true, 3000);
        shift(&mut e, "left", false, 3100);
        shift(&mut e, "left", true, 3500);
        assert_eq!(shift(&mut e, "left", false, 3550), pass());
        // A key pressed with the second tap (⇧A) spoils it.
        shift(&mut e, "left", true, 5000);
        shift(&mut e, "left", false, 5050);
        shift(&mut e, "left", true, 5100);
        e.press_key(&defy(), &i("key:a"), Some(key("a")), Modifiers::SHIFT);
        e.release_key(&defy(), &i("key:a"), Some(key("a")));
        assert_eq!(shift(&mut e, "left", false, 5200), pass());
        // So does a key between the taps.
        shift(&mut e, "left", true, 7000);
        shift(&mut e, "left", false, 7050);
        e.press_key(&defy(), &i("key:a"), Some(key("a")), Modifiers::NONE);
        e.release_key(&defy(), &i("key:a"), Some(key("a")));
        shift(&mut e, "left", true, 7150);
        assert_eq!(shift(&mut e, "left", false, 7200), pass());
        // Exactly DOUBLE_TAP between the presses is too slow.
        shift(&mut e, "left", true, 9000);
        shift(&mut e, "left", false, 9050);
        shift(&mut e, "left", true, 9400);
        assert_eq!(shift(&mut e, "left", false, 9450), pass());
        // A second tap held too long is no tap.
        shift(&mut e, "left", true, 11000);
        shift(&mut e, "left", false, 11050);
        shift(&mut e, "left", true, 11100);
        assert_eq!(shift(&mut e, "left", false, 11600), pass());
        // Nor is one that repeats.
        let key_tap = |e: &mut LayerEngine, pressed: bool, ms: u64| {
            e.set_time(Duration::from_millis(ms));
            if pressed {
                e.press_key(&defy(), &i("key:a"), Some(key("a")), Modifiers::NONE)
            } else {
                e.release_key(&defy(), &i("key:a"), Some(key("a")))
            }
        };
        e.set_shortcuts(Shortcuts {
            shortcuts: vec![crate::Shortcut {
                modifiers: Modifiers::NONE,
                key: key("a"),
                on: Trigger::Double,
                profiles: None,
                devices: None,
                action: text("aa"),
            }],
        });
        key_tap(&mut e, true, 13000);
        key_tap(&mut e, false, 13050);
        key_tap(&mut e, true, 13100);
        key_tap(&mut e, true, 13150);
        assert_eq!(key_tap(&mut e, false, 13200), pass());
        // A modifier in effect (held from before Neuron started) spoils a tap.
        key_tap(&mut e, true, 15000);
        key_tap(&mut e, false, 15050);
        e.set_time(Duration::from_millis(15100));
        e.press_key(&defy(), &i("key:a"), Some(key("a")), Modifiers::GUI);
        assert_eq!(key_tap(&mut e, false, 15150), pass());
        // Both taps come from one device.
        key_tap(&mut e, true, 17000);
        key_tap(&mut e, false, 17050);
        e.set_time(Duration::from_millis(17100));
        e.press_key(&naga(), &i("key:a"), Some(key("a")), Modifiers::NONE);
        e.set_time(Duration::from_millis(17150));
        assert_eq!(e.release_key(&naga(), &i("key:a"), Some(key("a"))), pass());
        // A click or Caps Lock between the taps, or new shortcuts, start over.
        key_tap(&mut e, true, 19000);
        key_tap(&mut e, false, 19050);
        e.interrupt();
        key_tap(&mut e, true, 19100);
        assert_eq!(key_tap(&mut e, false, 19150), pass());
        // While all is well, it fires.
        key_tap(&mut e, true, 21000);
        key_tap(&mut e, false, 21050);
        key_tap(&mut e, true, 21100);
        let double = Reaction { pass_through: true, outputs: vec![typed("aa")], ..Reaction::default() };
        assert_eq!(key_tap(&mut e, false, 21150), double);
    }

    #[test]
    fn a_profile_switch_forgets_the_release_shortcuts_of_held_shortcuts() {
        let mut e = with_shortcuts();
        e.set_shortcuts(Shortcuts {
            shortcuts: vec![
                crate::Shortcut {
                    modifiers: Modifiers::ALT,
                    key: key("y"),
                    on: Trigger::Press,
                    profiles: None,
                    devices: None,
                    action: text("x"),
                },
                crate::Shortcut {
                    modifiers: Modifiers::NONE,
                    key: key("y"),
                    on: Trigger::Release,
                    profiles: None,
                    devices: None,
                    action: text("!"),
                },
            ],
        });
        e.press_key(&defy(), &i("key:y"), Some(key("y")), Modifiers::ALT);
        e.set_profile(profile());
        // Ignored until released, release shortcut included.
        assert_eq!(e.release_key(&defy(), &i("key:y"), Some(key("y"))), Reaction::default());
    }

    #[test]
    fn scripts_get_their_combination_or_their_input() {
        let script = |code: &str| Action::Script { code: code.into() };
        let mut e = with_shortcuts();
        e.set_shortcuts(Shortcuts {
            shortcuts: vec![
                crate::Shortcut {
                    modifiers: Modifiers::ALT,
                    key: key("e"),
                    on: Trigger::Press,
                    profiles: None,
                    devices: None,
                    action: script("chars.next(event, \"éèêë€\")"),
                },
                crate::Shortcut {
                    modifiers: Modifiers::NONE,
                    key: key("left_alt"),
                    on: Trigger::Release,
                    profiles: None,
                    devices: None,
                    action: script("chars.commit()"),
                },
            ],
        });
        let call = ScriptCall {
            code: "chars.next(event, \"éèêë€\")".into(),
            combo: Some("alt+e".into()),
            device: Some(DEFY.into()),
            ..ScriptCall::default()
        };
        let pressed = e.press_key(&defy(), &i("key:e"), Some(key("e")), Modifiers::ALT);
        assert_eq!(pressed.outputs, vec![Output::Script(call.clone())]);
        let repeated = e.press_key(&defy(), &i("key:e"), Some(key("e")), Modifiers::ALT);
        assert_eq!(repeated.outputs, vec![Output::Script(ScriptCall { repeat: true, ..call })]);
        assert_eq!(e.release_key(&defy(), &i("key:e"), Some(key("e"))).outputs, vec![]);

        let released = e.release_key(&naga(), &i("key:right_alt"), Some(key("right_alt")));
        let commit = ScriptCall {
            code: "chars.commit()".into(),
            combo: Some("alt".into()),
            device: Some(NAGA.into()),
            release: true,
            ..ScriptCall::default()
        };
        assert_eq!(released.outputs, vec![Output::Script(commit)]);

        let mut layer = LayerEngine::new(Profile {
            name: "Script".into(),
            layers: vec![Layer::new("base", "Base").bind(NAGA, "side_1", script("notes.open()"))],
        });
        let on_layer = ScriptCall {
            code: "notes.open()".into(),
            input: Some("side_1".into()),
            device: Some(NAGA.into()),
            ..ScriptCall::default()
        };
        assert_eq!(layer.press(&naga(), &i("side_1")).outputs, vec![Output::Script(on_layer)]);
    }

    #[test]
    fn a_text_action_on_a_layer() {
        let mut e = LayerEngine::new(Profile {
            name: "Text".into(),
            layers: vec![Layer::new("base", "Base").bind(NAGA, "side_1", text("é"))],
        });
        assert_eq!(e.press(&naga(), &i("side_1")), outputs(&[typed("é")]));
        assert_eq!(e.release(&naga(), &i("side_1")), Reaction::default());
    }
}
