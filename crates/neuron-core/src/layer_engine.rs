//! Runs a profile: turns presses and releases of device inputs into output events, according to
//! the layers engaged at the time of each press. See `docs/layers.md`.

use std::collections::{BTreeMap, BTreeSet};

use crate::Key;
use crate::input::{DeviceId, Input};
use crate::profile::{Action, LayerId, LayerMode, Profile};

/// An event to post in place of the original one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    KeyDown(Key),
    /// Auto-repeat of a key that is already down (post it as a repeated key down).
    KeyRepeat(Key),
    KeyUp(Key),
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
    Button(u8),
    /// Holds a layer; the layer itself is in `LayerEngine::held`.
    Hold,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Target {
    Key(Key),
    Button(u8),
}

type Source = (DeviceId, Input);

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

    pub fn press(&mut self, device: &DeviceId, input: Input) -> Reaction {
        let source = (device.clone(), input);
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

    pub fn release(&mut self, device: &DeviceId, input: Input) -> Reaction {
        let source = (device.clone(), input);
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
        let outputs = std::mem::take(&mut self.down)
            .into_keys()
            .rev()
            .map(|target| match target {
                Target::Key(key) => Output::KeyUp(key),
                Target::Button(button) => Output::ButtonUp(button),
            })
            .collect();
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
            _ => Reaction::default(),
        }
    }

    fn output_down(&mut self, target: Target, outputs: &mut Vec<Output>) {
        let count = self.down.entry(target).or_insert(0);
        if *count == 0 {
            outputs.push(match target {
                Target::Key(key) => Output::KeyDown(key),
                Target::Button(button) => Output::ButtonDown(button),
            });
        }
        *count += 1;
    }

    fn output_up(&mut self, target: Target, outputs: &mut Vec<Output>) {
        let Some(count) = self.down.get_mut(&target) else { return };
        *count -= 1;
        if *count == 0 {
            self.down.remove(&target);
            outputs.push(match target {
                Target::Key(key) => Output::KeyUp(key),
                Target::Button(button) => Output::ButtonUp(button),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Cardinal;
    use crate::profile::Layer;

    const NAGA: &str = "1532:00e8";
    const DEFY: &str = "35ef:0012";

    fn key(name: &str) -> Key {
        Key::from_name(name).unwrap()
    }

    fn k(name: &str) -> Input {
        Input::Key(key(name))
    }

    /// Base, Hypershift held with the Naga ring-finger click (F19), a numpad toggled from the Defy,
    /// and a game layer reached with "move to".
    fn profile() -> Profile {
        Profile {
            name: "Test".into(),
            layers: vec![
                Layer::new("base", "Base")
                    .bind(NAGA, k("f19"), Action::layer(LayerMode::Hold, "hypershift"))
                    .bind(NAGA, Input::Button(4), Action::keys(&[key("left_shift"), key("1")]))
                    .bind(DEFY, k("f13"), Action::layer(LayerMode::Toggle, "numpad"))
                    .bind(DEFY, k("f14"), Action::layer(LayerMode::MoveTo, "game"))
                    .bind(DEFY, k("f15"), Action::layer(LayerMode::MoveTo, "base"))
                    .bind(DEFY, k("f16"), Action::layer(LayerMode::OneShot, "hypershift"))
                    .bind(DEFY, k("x"), Action::keys(&[key("y")])),
                Layer::new("hypershift", "Hypershift").bind(NAGA, k("1"), Action::keys(&[key("f1")])).bind(
                    DEFY,
                    k("x"),
                    Action::Disabled,
                ),
                Layer::new("numpad", "Numpad").bind(DEFY, k("j"), Action::keys(&[key("1")])),
                Layer::new("game", "Game").bind(NAGA, Input::Stick(Cardinal::Up), Action::keys(&[key("w")])),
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

    fn outputs(outputs: &[Output]) -> Reaction {
        Reaction { outputs: outputs.to_vec(), ..Reaction::default() }
    }

    fn pass() -> Reaction {
        Reaction { pass_through: true, ..Reaction::default() }
    }

    fn layer_changed() -> Reaction {
        Reaction { layer_changed: true, ..Reaction::default() }
    }

    #[test]
    fn unbound_inputs_pass_through() {
        let mut e = engine();
        assert_eq!(e.press(&naga(), k("2")), pass());
        assert_eq!(e.release(&naga(), k("2")), pass());
        assert_eq!(e.press(&"other:0001".into(), k("a")), pass());
    }

    #[test]
    fn keys_press_in_order_and_release_in_reverse() {
        let mut e = engine();
        assert_eq!(
            e.press(&naga(), Input::Button(4)),
            outputs(&[Output::KeyDown(key("left_shift")), Output::KeyDown(key("1"))])
        );
        assert_eq!(
            e.release(&naga(), Input::Button(4)),
            outputs(&[Output::KeyUp(key("1")), Output::KeyUp(key("left_shift"))])
        );
    }

    #[test]
    fn hold_engages_a_layer_while_held() {
        let mut e = engine();
        assert_eq!(e.press(&naga(), k("f19")), layer_changed());
        assert_eq!(e.current_layer_id(), Some(&"hypershift".into()));
        assert_eq!(e.press(&naga(), k("1")), outputs(&[Output::KeyDown(key("f1"))]));
        assert_eq!(e.release(&naga(), k("1")), outputs(&[Output::KeyUp(key("f1"))]));
        assert_eq!(e.release(&naga(), k("f19")), layer_changed());
        assert_eq!(e.current_layer(), 0);
        assert_eq!(e.press(&naga(), k("1")), pass());
    }

    #[test]
    fn a_release_undoes_its_own_press_even_after_the_layer_changed() {
        let mut e = engine();
        e.press(&naga(), k("f19"));
        assert_eq!(e.press(&naga(), k("1")), outputs(&[Output::KeyDown(key("f1"))]));
        e.release(&naga(), k("f19"));
        // Released on the base layer, where Naga 1 is unbound: F1 still goes up.
        assert_eq!(e.release(&naga(), k("1")), outputs(&[Output::KeyUp(key("f1"))]));

        // And the other way round: pressed on the base layer, released on Hypershift.
        assert_eq!(e.press(&naga(), k("1")), pass());
        e.press(&naga(), k("f19"));
        assert_eq!(e.release(&naga(), k("1")), pass());
    }

    #[test]
    fn layers_hold_inputs_of_every_device() {
        let mut e = engine();
        assert_eq!(e.press(&defy(), k("x")), outputs(&[Output::KeyDown(key("y"))]));
        e.release(&defy(), k("x"));
        e.press(&naga(), k("f19"));
        // Hypershift, held on the Naga, disables X on the Defy.
        assert_eq!(e.press(&defy(), k("x")), Reaction::default());
        assert_eq!(e.release(&defy(), k("x")), Reaction::default());
    }

    #[test]
    fn transparent_inputs_inherit_from_the_layers_below_engaged_or_not() {
        let mut e = engine();
        e.press(&defy(), k("f13"));
        e.release(&defy(), k("f13"));
        assert_eq!(e.current_layer_id(), Some(&"numpad".into()));
        assert_eq!(e.press(&defy(), k("j")), outputs(&[Output::KeyDown(key("1"))]));
        // Numpad leaves Naga 1 transparent: it inherits Hypershift's F1 although Hypershift is not held.
        assert_eq!(e.press(&naga(), k("1")), outputs(&[Output::KeyDown(key("f1"))]));
    }

    #[test]
    fn the_highest_engaged_layer_wins() {
        let mut e = engine();
        e.press(&defy(), k("f13"));
        e.release(&defy(), k("f13"));
        // Holding Hypershift under the numpad does not change the layer in effect.
        assert_eq!(e.press(&naga(), k("f19")), Reaction::default());
        assert_eq!(e.current_layer_id(), Some(&"numpad".into()));
        assert_eq!(e.release(&naga(), k("f19")), Reaction::default());
    }

    #[test]
    fn toggle_engages_then_disengages() {
        let mut e = engine();
        assert_eq!(e.press(&defy(), k("f13")), layer_changed());
        assert_eq!(e.release(&defy(), k("f13")), Reaction::default());
        assert_eq!(e.press(&defy(), k("f13")), layer_changed());
        assert_eq!(e.current_layer(), 0);
    }

    #[test]
    fn move_to_replaces_every_engaged_layer() {
        let mut e = engine();
        e.press(&defy(), k("f13"));
        e.release(&defy(), k("f13"));
        e.press(&naga(), k("f19"));
        assert_eq!(e.press(&defy(), k("f14")), layer_changed());
        assert_eq!(e.current_layer_id(), Some(&"game".into()));
        // The hold it cleared no longer counts when its input is released.
        assert_eq!(e.release(&naga(), k("f19")), Reaction::default());
        assert_eq!(e.press(&naga(), Input::Stick(Cardinal::Up)), outputs(&[Output::KeyDown(key("w"))]));
        e.release(&naga(), Input::Stick(Cardinal::Up));
        // Moving to the base layer goes back to it.
        e.release(&defy(), k("f14"));
        assert_eq!(e.press(&defy(), k("f15")), layer_changed());
        assert_eq!(e.current_layer(), 0);
    }

    #[test]
    fn one_shot_lasts_for_one_press() {
        let mut e = engine();
        assert_eq!(e.press(&defy(), k("f16")), layer_changed());
        e.release(&defy(), k("f16"));
        assert_eq!(
            e.press(&naga(), k("1")),
            Reaction { outputs: vec![Output::KeyDown(key("f1"))], layer_changed: true, ..Reaction::default() }
        );
        assert_eq!(e.current_layer(), 0);
        assert_eq!(e.release(&naga(), k("1")), outputs(&[Output::KeyUp(key("f1"))]));
        assert_eq!(e.press(&naga(), k("1")), pass());
    }

    #[test]
    fn auto_repeat_repeats_the_last_key_only() {
        let mut e = engine();
        e.press(&naga(), Input::Button(4));
        assert_eq!(e.press(&naga(), Input::Button(4)), outputs(&[Output::KeyRepeat(key("1"))]));
        assert_eq!(e.press(&naga(), k("2")), pass());
        assert_eq!(e.press(&naga(), k("2")), pass());
        e.press(&naga(), k("f19"));
        assert_eq!(e.press(&naga(), k("f19")), Reaction::default());
        assert_eq!(e.current_layer(), 1);
    }

    #[test]
    fn an_output_shared_by_two_inputs_goes_up_with_the_last_one() {
        let mut e = LayerEngine::new(Profile {
            name: "Shared".into(),
            layers: vec![
                Layer::new("base", "Base").bind(NAGA, Input::Stick(Cardinal::Up), Action::keys(&[key("w")])).bind(
                    DEFY,
                    k("f17"),
                    Action::keys(&[key("w")]),
                ),
            ],
        });
        assert_eq!(e.press(&naga(), Input::Stick(Cardinal::Up)), outputs(&[Output::KeyDown(key("w"))]));
        assert_eq!(e.press(&defy(), k("f17")), Reaction::default());
        assert_eq!(e.release(&naga(), Input::Stick(Cardinal::Up)), Reaction::default());
        assert_eq!(e.release(&defy(), k("f17")), outputs(&[Output::KeyUp(key("w"))]));
    }

    #[test]
    fn reset_releases_everything_and_swallows_pending_releases() {
        let mut e = engine();
        e.press(&naga(), k("f19"));
        e.press(&naga(), k("1"));
        e.press(&naga(), k("2"));
        assert_eq!(e.reset(), vec![Output::KeyUp(key("f1"))]);
        assert_eq!(e.current_layer(), 0);
        assert_eq!(e.release(&naga(), k("1")), Reaction::default());
        assert_eq!(e.release(&naga(), k("f19")), Reaction::default());
        // A passed-through press still gets its release to the system.
        assert_eq!(e.release(&naga(), k("2")), pass());
    }

    #[test]
    fn releases_without_a_press_pass_through() {
        assert_eq!(engine().release(&naga(), k("1")), pass());
    }

    #[test]
    fn mouse_buttons() {
        let mut e = LayerEngine::new(Profile {
            name: "Buttons".into(),
            layers: vec![Layer::new("base", "Base").bind(DEFY, k("space"), Action::Button { button: 1 })],
        });
        assert_eq!(e.press(&defy(), k("space")), outputs(&[Output::ButtonDown(1)]));
        assert_eq!(e.release(&defy(), k("space")), outputs(&[Output::ButtonUp(1)]));
    }

    #[test]
    fn tolerates_broken_profiles() {
        let mut e = LayerEngine::new(Profile {
            name: "Broken".into(),
            layers: vec![
                Layer::new("base", "Base")
                    .bind(NAGA, k("1"), Action::layer(LayerMode::Hold, "missing"))
                    .bind(NAGA, k("2"), Action::layer(LayerMode::Toggle, "base"))
                    .bind(NAGA, k("3"), Action::layer(LayerMode::OneShot, "base")),
            ],
        });
        for name in ["1", "2", "3"] {
            assert_eq!(e.press(&naga(), k(name)), Reaction::default());
            assert_eq!(e.release(&naga(), k(name)), Reaction::default());
        }
        assert_eq!(e.current_layer(), 0);

        let mut empty = LayerEngine::new(Profile { name: "Empty".into(), layers: vec![] });
        assert_eq!(empty.press(&naga(), k("1")), pass());
        assert_eq!(empty.current_layer_id(), None);
    }

    #[test]
    fn set_profile_starts_from_the_new_base_layer() {
        let mut e = engine();
        e.press(&naga(), k("f19"));
        e.press(&naga(), k("1"));
        assert_eq!(e.set_profile(profile()), vec![Output::KeyUp(key("f1"))]);
        assert_eq!(e.current_layer(), 0);
    }
}
