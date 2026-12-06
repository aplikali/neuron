//! Runs a profile: turns presses and releases of device inputs into output events, according to
//! the layers engaged at the time of each press. See `docs/layers.md`.

use std::collections::{BTreeMap, BTreeSet};

use crate::input::{DeviceId, InputId};
use crate::profile::{Action, LayerId, LayerMode, Profile};
use crate::{Key, MediaKey};

/// An event to post in place of the original one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
}

/// What the platform layer must do with one input event.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reaction {
    /// Let the original event through unchanged: no layer defines this input.
    pub pass_through: bool,
    /// Events to post, in order. The original event is dropped unless `pass_through` is set.
    pub outputs: Vec<Output>,
    /// The layer in effect changed (show it in the HUD).
    pub layer_changed: bool,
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
    /// Holds a layer; the layer itself is in `LayerEngine::held`.
    Hold,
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
/// `Profile::lookup`).
#[derive(Clone, Debug)]
pub struct LayerEngine {
    profile: Profile,
    pressed: BTreeMap<Source, Pressed>,
    /// Layers engaged by `Hold` inputs, keyed by the input holding them.
    held: BTreeMap<Source, usize>,
    toggled: BTreeSet<usize>,
    one_shot: Option<usize>,
    /// How many presses hold each output down: an output goes up when the last of them is released.
    down: BTreeMap<Target, u32>,
}

impl LayerEngine {
    pub fn new(profile: Profile) -> LayerEngine {
        LayerEngine {
            profile,
            pressed: BTreeMap::new(),
            held: BTreeMap::new(),
            toggled: BTreeSet::new(),
            one_shot: None,
            down: BTreeMap::new(),
        }
    }

    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    /// Index of the layer in effect.
    pub fn current_layer(&self) -> usize {
        self.held.values().chain(&self.toggled).chain(&self.one_shot).copied().max().unwrap_or(0)
    }

    pub fn current_layer_id(&self) -> Option<&LayerId> {
        self.profile.layers.get(self.current_layer()).map(|layer| &layer.id)
    }

    /// Whether the engine saw `input` go down and not up yet.
    pub fn is_pressed(&self, device: &DeviceId, input: &InputId) -> bool {
        self.pressed.contains_key(&(device.clone(), input.clone()))
    }

    pub fn press(&mut self, device: &DeviceId, input: &InputId) -> Reaction {
        let source = (device.clone(), input.clone());
        if let Some(pressed) = self.pressed.get(&source) {
            return Self::repeat(pressed);
        }
        let before = self.current_layer();
        let action = self.profile.lookup(before, device, input).map(|(_, action)| action.clone());
        let mut reaction = Reaction::default();
        let pressed = match &action {
            None => {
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
            Some(Action::Layer { mode, layer }) => match self.profile.layer_index(layer) {
                Some(target) => self.engage(*mode, target, &source),
                None => Pressed::Nothing,
            },
        };
        // A one-shot layer lasts for exactly one press that is not itself a layer action.
        if !matches!(action, Some(Action::Layer { .. })) {
            self.one_shot = None;
        }
        self.pressed.insert(source, pressed);
        reaction.layer_changed = self.current_layer() != before;
        reaction
    }

    pub fn release(&mut self, device: &DeviceId, input: &InputId) -> Reaction {
        let source = (device.clone(), input.clone());
        let before = self.current_layer();
        let mut reaction = Reaction::default();
        match self.pressed.remove(&source) {
            // Not pressed through the engine (pressed before it started): the system saw the press.
            None | Some(Pressed::PassThrough) => reaction.pass_through = true,
            Some(Pressed::Nothing) => {}
            Some(Pressed::Keys(keys)) => {
                for key in keys.iter().rev() {
                    self.output_up(Target::Key(*key), &mut reaction.outputs);
                }
            }
            Some(Pressed::Media(media)) => self.output_up(Target::Media(media), &mut reaction.outputs),
            Some(Pressed::Button(button)) => self.output_up(Target::Button(button), &mut reaction.outputs),
            Some(Pressed::Hold) => {
                self.held.remove(&source);
            }
        }
        reaction.layer_changed = self.current_layer() != before;
        reaction
    }

    /// Releases every output the engine holds down and goes back to the base layer, for instance
    /// when Neuron is disabled. Inputs still physically held are then ignored until released,
    /// except those that were passed through, whose release still reaches the system.
    pub fn reset(&mut self) -> Vec<Output> {
        let outputs = std::mem::take(&mut self.down).into_keys().rev().map(Target::up).collect();
        self.held.clear();
        self.toggled.clear();
        self.one_shot = None;
        for pressed in self.pressed.values_mut() {
            if *pressed != Pressed::PassThrough {
                *pressed = Pressed::Nothing;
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
                }
            }
            LayerMode::MoveTo => {
                self.held.clear();
                self.toggled.clear();
                self.one_shot = None;
                if target > 0 {
                    self.toggled.insert(target);
                }
            }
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
        match pressed {
            Pressed::PassThrough => Reaction { pass_through: true, ..Reaction::default() },
            Pressed::Keys(keys) => Reaction {
                outputs: keys.last().map(|k| Output::KeyRepeat(*k)).into_iter().collect(),
                ..Reaction::default()
            },
            Pressed::Media(media) => Reaction { outputs: vec![Output::MediaRepeat(*media)], ..Reaction::default() },
            _ => Reaction::default(),
        }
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
    }
}
