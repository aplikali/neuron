//! Profiles and layers: the configuration the layer engine runs. See `docs/layers.md`.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::input::{Cardinal, DeviceId, InputId, Signal};
use crate::{Key, MediaKey};

/// Stable id of a layer. Actions refer to layers by id, so reordering layers keeps them valid.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LayerId(pub String);

impl From<&str> for LayerId {
    fn from(id: &str) -> LayerId {
        LayerId(id.to_string())
    }
}

impl fmt::Display for LayerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// How an input engages a layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayerMode {
    /// The layer is engaged while the input is held (Razer's Hypershift).
    Hold,
    /// Each press engages or disengages the layer.
    Toggle,
    /// Disengages every layer, then engages this one. Moving to the base layer goes back to it.
    MoveTo,
    /// The layer is engaged for the next press only.
    OneShot,
}

/// What an input does on a layer. An input with no action on a layer is transparent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    /// Does nothing. Unlike a transparent input, it hides what the layers below define.
    Disabled,
    /// On a stick diagonal, use the two cardinal bindings of the current
    /// layer even when a lower layer assigns an action to this corner.
    CombineDirections,
    /// Presses the keys in order (modifiers first) and releases them in reverse order.
    Keys {
        keys: Vec<Key>,
    },
    /// A media key. It takes no modifiers, so it is not part of `Keys`.
    Media {
        media: MediaKey,
    },
    /// A mouse button, HID numbering (1 left, 2 right, 3 middle, 4 back, 5 forward).
    Button {
        button: u8,
    },
    /// One notch of the mouse wheel, the way the hand would turn it: `left` and `right` for a
    /// horizontal wheel or a tilt. Held, it scrolls again as a key repeats.
    Scroll {
        direction: Cardinal,
    },
    /// Types a string, whatever the keyboard layout. Held, it types again as a key repeats.
    Text {
        text: String,
    },
    /// Runs JavaScript (see `docs/shortcuts-and-scripts.md`). Held, it runs again as a key repeats.
    Script {
        code: String,
    },
    Layer {
        mode: LayerMode,
        layer: LayerId,
    },
    /// Puts another profile in use, as picking it in the menu bar does. Its id is its file name.
    Profile {
        profile: String,
    },
    /// Sends a command to a device: any of them, not only the one the input belongs to.
    Device {
        device: DeviceId,
        command: DeviceCommand,
    },
}

/// Explicit changes to the currently selected onboard profile and keymap.
/// These are persistent, unlike the local stick bindings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StickSetting {
    Analog,
    FourWay,
    EightWay,
    CycleMode,
    DefaultOrientation,
    Rotated,
    ToggleOrientation,
    LeftStick,
    RightStick,
    ToggleSide,
}

/// Changes only Neuron's local settings for the current stick mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalStick {
    Neuron,
    Gamepad,
    Both,
    CycleRoute,
    NoTurn,
    Left,
    Right,
    Half,
    CycleTurn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TartarusAction {
    PreviousProfile,
    NextProfile,
    Keymap {
        number: u8,
    },
    PreviousKeymap,
    NextKeymap,
    /// Never change the settings of another keymap when a binding outlives a switch.
    Stick {
        profile: u8,
        keymap: u8,
        setting: StickSetting,
    },
    Local {
        setting: LocalStick,
    },
}

/// A live wheel command. Never changes the stored wheel setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WheelMode {
    Tactile,
    FreeSpin,
    Toggle,
}

/// An explicit command to a physical device. Unsupported commands do nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DeviceCommand {
    Tartarus {
        action: TartarusAction,
    },
    /// Moves a mouse through its DPI stages, as its own DPI buttons do.
    Dpi {
        step: DpiStep,
    },
    Wheel {
        mode: WheelMode,
    },
    /// Selects a one-based stage in the current live table, without changing stored profiles.
    DpiStage {
        stage: u8,
    },
    /// Holds a mouse at `dpi` while the input is held (a sniper button), then puts back the DPI it
    /// had.
    DpiHold {
        dpi: u16,
    },
    /// Puts one of the profiles in the device's memory in use, numbered from 1.
    Profile {
        profile: u8,
    },
    /// Engages one of the keyboard's own layers, numbered from 1 as its software does. A keyboard
    /// layer is held, toggled or moved to, not engaged for one press.
    Layer {
        layer: u8,
        mode: LayerMode,
    },
    /// Plays one of the macros the keyboard holds, numbered from 1 as its software does: the
    /// keyboard types it.
    Macro {
        number: u8,
    },
}

impl DeviceCommand {
    /// Whether the command lasts while its input is held, until its release.
    pub fn held(self) -> bool {
        matches!(self, DeviceCommand::DpiHold { .. } | DeviceCommand::Layer { mode: LayerMode::Hold, .. })
    }
}

/// A move through the DPI stages of a mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DpiStep {
    /// The next stage; nothing at the last one.
    Up,
    /// The previous stage; nothing at the first one.
    Down,
    /// The next stage, and the first one after the last.
    Cycle,
}

impl Action {
    /// An unassigned corner and an explicit pair both follow the axes.
    /// Disabled consumes the diagonal, suppressing both cardinal actions.
    pub fn combines_directions(binding: Option<&Self>) -> bool {
        matches!(binding, None | Some(Self::CombineDirections))
    }

    pub fn keys(keys: &[Key]) -> Action {
        Action::Keys { keys: keys.to_vec() }
    }

    pub fn layer(mode: LayerMode, layer: &str) -> Action {
        Action::Layer { mode, layer: layer.into() }
    }
}

/// What each input of one device does on one layer.
pub type Bindings = BTreeMap<InputId, Action>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layer {
    pub id: LayerId,
    pub name: String,
    /// Per device, the inputs this layer defines. Inputs left out are transparent.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub devices: BTreeMap<DeviceId, Bindings>,
}

impl Layer {
    pub fn new(id: &str, name: &str) -> Layer {
        Layer { id: id.into(), name: name.to_string(), devices: BTreeMap::new() }
    }

    pub fn bind(mut self, device: &str, input: &str, action: Action) -> Layer {
        self.devices.entry(device.into()).or_default().insert(input.into(), action);
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    /// From bottom to top: `layers[0]` is the base layer, always engaged.
    pub layers: Vec<Layer>,
}

impl Profile {
    /// Binds the keys an earlier version saved by their usage, before they had a name, under their
    /// name, the input routing looks up for them: `key:0x5f` becomes `key:num_7`. One the layer
    /// already binds by its name stays as it was. Returns whether anything changed.
    pub fn name_legacy_keys(&mut self) -> bool {
        let mut changed = false;
        for bindings in self.layers.iter_mut().flat_map(|layer| layer.devices.values_mut()) {
            let legacy: Vec<(InputId, InputId)> = (bindings.keys())
                .filter(|id| id.0.starts_with("key:0x"))
                .filter_map(|id| match id.0.parse::<Signal>() {
                    Ok(signal @ Signal::Key(key)) if key.name().is_some() => Some((id.clone(), signal.into())),
                    _ => None,
                })
                .collect();
            for (old, new) in legacy {
                if !bindings.contains_key(&new) {
                    let action = bindings.remove(&old).expect("listed above");
                    bindings.insert(new, action);
                    changed = true;
                }
            }
        }
        changed
    }

    /// Gives what this profile says of the device `from` to `to`, another name of the same device:
    /// its bindings, where `to` binds nothing yet, and the `device` actions aimed at it. What `to`
    /// binds already stays, and the binding `from` had in its place stays `from`'s. Returns whether
    /// anything changed.
    pub fn rename_device(&mut self, from: &DeviceId, to: &DeviceId) -> bool {
        let mut changed = false;
        for layer in &mut self.layers {
            if let Some(bindings) = layer.devices.remove(from) {
                let kept = layer.devices.entry(to.clone()).or_default();
                let mut left = BTreeMap::new();
                for (input, action) in bindings {
                    match kept.entry(input) {
                        Entry::Occupied(taken) => {
                            left.insert(taken.key().clone(), action);
                        }
                        Entry::Vacant(free) => {
                            free.insert(action);
                            changed = true;
                        }
                    }
                }
                if kept.is_empty() {
                    layer.devices.remove(to);
                }
                if !left.is_empty() {
                    layer.devices.insert(from.clone(), left);
                }
            }
            for action in layer.devices.values_mut().flat_map(|bindings| bindings.values_mut()) {
                if let Action::Device { device, .. } = action
                    && device == from
                {
                    *device = to.clone();
                    changed = true;
                }
            }
        }
        changed
    }
}

/// A configuration mistake the app should point out. The engine tolerates all of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    NoLayers,
    DuplicateLayerId(LayerId),
    /// An action on `layer` engages `target`, which does not exist.
    UnknownLayer {
        layer: LayerId,
        device: DeviceId,
        input: InputId,
        target: LayerId,
    },
}

impl Profile {
    pub fn layer_index(&self, id: &LayerId) -> Option<usize> {
        self.layers.iter().position(|l| &l.id == id)
    }

    /// What `input` does on layer `layer`, and the layer that defines it: `layer` itself, or the
    /// closest layer below that defines the input, whether that layer is engaged or not. `None`
    /// when no layer defines it down to the base: the input then keeps its native behavior.
    pub fn lookup(&self, layer: usize, device: &DeviceId, input: &InputId) -> Option<(usize, &Action)> {
        let top = layer.min(self.layers.len().checked_sub(1)?);
        (0..=top).rev().find_map(|i| self.layers[i].devices.get(device)?.get(input).map(|action| (i, action)))
    }

    /// Choose the binding for an observed signal, including legacy physical IDs.
    /// The closest layer wins. Within a layer the explicit signal takes precedence.
    /// The legacy ID comes from the current device model, never a previewed slot.
    pub fn binding_input(&self, layer: usize, device: &DeviceId, signal: Signal, legacy: Option<&InputId>) -> InputId {
        let raw = InputId::from(signal);
        let Some(old) = legacy.filter(|id| **id != raw) else { return raw };
        for l in self.layers.iter().take(layer.saturating_add(1)).rev() {
            if let Some(bindings) = l.devices.get(device) {
                if bindings.contains_key(&raw) {
                    return raw;
                }
                if bindings.contains_key(old) {
                    return old.clone();
                }
            }
        }
        // Preserve the model's label for unbound inputs in diagnostics.
        old.clone()
    }

    pub fn problems(&self) -> Vec<Problem> {
        let mut problems = Vec::new();
        if self.layers.is_empty() {
            problems.push(Problem::NoLayers);
        }
        let mut seen = BTreeSet::new();
        for layer in &self.layers {
            if !seen.insert(&layer.id) {
                problems.push(Problem::DuplicateLayerId(layer.id.clone()));
            }
        }
        for layer in &self.layers {
            for (device, bindings) in &layer.devices {
                for (input, action) in bindings {
                    if let Action::Layer { layer: target, .. } = action
                        && self.layer_index(target).is_none()
                    {
                        problems.push(Problem::UnknownLayer {
                            layer: layer.id.clone(),
                            device: device.clone(),
                            input: input.clone(),
                            target: target.clone(),
                        });
                    }
                }
            }
        }
        problems
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAGA: &str = "1532:00e8";
    const DEFY: &str = "35ef:0012";

    fn key(name: &str) -> Key {
        Key::from_name(name).unwrap()
    }

    fn input(id: &str) -> InputId {
        id.into()
    }

    /// A mouse once named by its connection keeps its bindings and the actions aimed at it under
    /// its unit, where the unit binds nothing yet.
    #[test]
    fn a_device_renamed_keeps_its_bindings() {
        const CABLE: &str = "1532:00aa";
        const UNIT: &str = "razer:PM2414H26300793";
        let aim =
            |device: &str| Action::Device { device: device.into(), command: DeviceCommand::Profile { profile: 2 } };
        let mut profile = Profile {
            name: "Desk".into(),
            layers: vec![
                Layer::new("base", "Base")
                    .bind(CABLE, "back", Action::keys(&[key("a")]))
                    .bind(CABLE, "forward", Action::keys(&[key("b")]))
                    .bind(UNIT, "forward", Action::keys(&[key("c")]))
                    .bind(DEFY, "thumb_1", aim(CABLE)),
            ],
        };
        assert!(profile.rename_device(&CABLE.into(), &UNIT.into()));
        let base = &profile.layers[0].devices;
        assert_eq!(base[&DeviceId::from(UNIT)][&input("back")], Action::keys(&[key("a")]));
        assert_eq!(base[&DeviceId::from(UNIT)][&input("forward")], Action::keys(&[key("c")]), "the unit's own stays");
        // The cable's binding in its place is not lost: it stays the cable's.
        assert_eq!(base[&DeviceId::from(CABLE)].len(), 1);
        assert_eq!(base[&DeviceId::from(CABLE)][&input("forward")], Action::keys(&[key("b")]));
        assert_eq!(base[&DeviceId::from(DEFY)][&input("thumb_1")], aim(UNIT));
        assert!(!profile.rename_device(&CABLE.into(), &UNIT.into()));
    }

    fn sample() -> Profile {
        Profile {
            name: "Default".into(),
            layers: vec![
                Layer::new("base", "Base").bind(NAGA, "ring_click", Action::layer(LayerMode::Hold, "hypershift")).bind(
                    DEFY,
                    "thumb_1",
                    Action::layer(LayerMode::Toggle, "numpad"),
                ),
                Layer::new("hypershift", "Hypershift").bind(NAGA, "side_1", Action::keys(&[key("f1")])).bind(
                    DEFY,
                    "r2c1",
                    Action::Disabled,
                ),
                Layer::new("numpad", "Numpad").bind(DEFY, "r3c8", Action::keys(&[key("1")])),
            ],
        }
    }

    #[test]
    fn a_combined_diagonal_masks_lower_actions_and_can_itself_be_inherited() {
        let p = Profile {
            name: "Stick".into(),
            layers: vec![
                Layer::new("base", "Base").bind("pad", "stick:up_right", Action::Disabled),
                Layer::new("game", "Game").bind("pad", "stick:up_right", Action::CombineDirections),
                Layer::new("overlay", "Overlay"),
            ],
        };
        let json = serde_json::to_string(&p).unwrap();
        assert!(json.contains("combine_directions"));
        let saved: Profile = serde_json::from_str(&json).unwrap();
        assert_eq!(saved, p);
        let corner = |l| saved.lookup(l, &"pad".into(), &input("stick:up_right"));
        assert_eq!(corner(0), Some((0, &Action::Disabled)));
        assert_eq!(corner(1), Some((1, &Action::CombineDirections)));
        assert_eq!(corner(2), corner(1));
    }

    #[test]
    fn lookup_inherits_from_the_layers_below_by_order() {
        let p = sample();
        let naga = DeviceId::from(NAGA);
        // Defined on the layer itself.
        assert_eq!(p.lookup(1, &naga, &input("side_1")), Some((1, &Action::keys(&[key("f1")]))));
        // Numpad does not define Naga side 1: it inherits Hypershift's, engaged or not.
        assert_eq!(p.lookup(2, &naga, &input("side_1")).map(|(layer, _)| layer), Some(1));
        // Defined nowhere down to the base: native behavior.
        assert_eq!(p.lookup(0, &naga, &input("side_1")), None);
        assert_eq!(p.lookup(2, &naga, &input("side_2")), None);
        // Base bindings show through every layer.
        assert_eq!(p.lookup(2, &naga, &input("ring_click")).map(|(layer, _)| layer), Some(0));
        // Out-of-range layers resolve from the top layer; no layers at all resolves nothing.
        assert_eq!(p.lookup(9, &naga, &input("side_1")).map(|(layer, _)| layer), Some(1));
        assert_eq!(Profile { name: "Empty".into(), layers: vec![] }.lookup(0, &naga, &input("side_1")), None);
    }

    #[test]
    fn signals_and_old_physical_ids_resolve_per_layer() {
        let d = DeviceId::from(NAGA);
        let old = input("back");
        let p = Profile {
            name: "Mixed".into(),
            layers: vec![
                Layer::new("base", "Base").bind(NAGA, "back", Action::Disabled),
                Layer::new("shift", "Shift").bind(NAGA, "back", Action::Disabled).bind(
                    NAGA,
                    "button:4",
                    Action::keys(&[key("a")]),
                ),
                Layer::new("more", "More").bind(NAGA, "back", Action::keys(&[key("b")])),
            ],
        };
        let resolve = |l| p.binding_input(l, &d, Signal::Button(4), Some(&old));
        assert_eq!(resolve(0), old);
        assert_eq!(resolve(1), input("button:4"));
        assert_eq!(resolve(2), old);
        assert_eq!(p.binding_input(2, &d, Signal::Button(4), None), input("button:4"));
    }

    #[test]
    fn disabled_hides_the_layers_below() {
        let p = sample();
        assert_eq!(p.lookup(2, &DEFY.into(), &input("r2c1")), Some((1, &Action::Disabled)));
    }

    #[test]
    fn reports_problems() {
        assert!(sample().problems().is_empty());

        let mut p = sample();
        p.layers.push(Layer::new("numpad", "Copy").bind(NAGA, "side_2", Action::layer(LayerMode::MoveTo, "gone")));
        assert_eq!(
            p.problems(),
            vec![
                Problem::DuplicateLayerId("numpad".into()),
                Problem::UnknownLayer {
                    layer: "numpad".into(),
                    device: NAGA.into(),
                    input: input("side_2"),
                    target: "gone".into(),
                },
            ]
        );
        assert_eq!(Profile { name: "Empty".into(), layers: vec![] }.problems(), vec![Problem::NoLayers]);
    }

    #[test]
    fn json_format_is_readable_and_round_trips() {
        let json = r#"{
            "name": "Default",
            "layers": [
                {
                    "id": "base",
                    "name": "Base",
                    "devices": {
                        "1532:00e8": {
                            "ring_click": { "type": "layer", "mode": "hold", "layer": "hypershift" },
                            "back": { "type": "keys", "keys": ["left_shift", "1"] }
                        },
                        "046d:c52b": {
                            "key:a": { "type": "keys", "keys": ["b"] }
                        }
                    }
                },
                {
                    "id": "hypershift",
                    "name": "Hypershift",
                    "devices": {
                        "35ef:0012": {
                            "r2c1": { "type": "disabled" },
                            "r2c2": { "type": "button", "button": 1 },
                            "r2c3": { "type": "layer", "mode": "one_shot", "layer": "base" },
                            "r2c4": { "type": "layer", "mode": "move_to", "layer": "base" },
                            "r2c5": { "type": "media", "media": "volume_up" },
                            "r2c6": { "type": "scroll", "direction": "left" }
                        },
                        "1532:00e8": {
                            "back": { "type": "device", "device": "1532:00e8", "command": { "type": "dpi", "step": "cycle" } },
                            "forward": {
                                "type": "device",
                                "device": "35ef:0012",
                                "command": { "type": "layer", "layer": 3, "mode": "hold" }
                            },
                            "side_1": { "type": "device", "device": "35ef:0012", "command": { "type": "macro", "number": 2 } }
                        }
                    }
                },
                { "id": "empty", "name": "Empty" }
            ]
        }"#;
        let profile: Profile = serde_json::from_str(json).unwrap();
        assert_eq!(profile.layers.len(), 3);
        assert_eq!(
            profile.lookup(0, &NAGA.into(), &input("back")),
            Some((0, &Action::keys(&[Key::LEFT_SHIFT, key("1")])))
        );
        assert_eq!(
            profile.lookup(1, &DEFY.into(), &input("r2c5")),
            Some((1, &Action::Media { media: MediaKey::VolumeUp }))
        );
        assert_eq!(
            profile.lookup(1, &DEFY.into(), &input("r2c6")),
            Some((1, &Action::Scroll { direction: Cardinal::Left }))
        );
        let device = |device: &str, command| Action::Device { device: device.into(), command };
        assert_eq!(
            profile.lookup(1, &NAGA.into(), &input("back")),
            Some((1, &device(NAGA, DeviceCommand::Dpi { step: DpiStep::Cycle })))
        );
        assert_eq!(
            profile.lookup(1, &NAGA.into(), &input("forward")),
            Some((1, &device(DEFY, DeviceCommand::Layer { layer: 3, mode: LayerMode::Hold })))
        );
        assert_eq!(
            profile.lookup(1, &NAGA.into(), &input("side_1")),
            Some((1, &device(DEFY, DeviceCommand::Macro { number: 2 })))
        );
        // A device without a model: inputs are named after their signal.
        assert_eq!(profile.lookup(2, &"046d:c52b".into(), &input("key:a")), Some((0, &Action::keys(&[key("b")]))));
        let again: Profile = serde_json::from_str(&serde_json::to_string(&profile).unwrap()).unwrap();
        assert_eq!(again, profile);
    }

    #[test]
    fn keys_saved_by_their_usage_are_bound_under_their_name() {
        let mut profile = Profile {
            name: "Jeux".into(),
            layers: vec![
                Layer::new("base", "Base")
                    .bind(DEFY, "key:0x5f", Action::keys(&[Key::A]))
                    .bind(DEFY, "key:0x60", Action::keys(&[Key::D]))
                    .bind(DEFY, "key:num_8", Action::keys(&[Key::E]))
                    .bind(DEFY, "key:0x99", Action::keys(&[Key::Q])),
            ],
        };
        assert!(profile.name_legacy_keys());
        let bindings = &profile.layers[0].devices[&DeviceId::from(DEFY)];
        assert_eq!(bindings[&InputId::from("key:num_7")], Action::keys(&[Key::A]));
        assert!(!bindings.contains_key(&InputId::from("key:0x5f")));
        // Bound by its name already: neither is lost.
        assert_eq!(bindings[&InputId::from("key:0x60")], Action::keys(&[Key::D]));
        assert_eq!(bindings[&InputId::from("key:num_8")], Action::keys(&[Key::E]));
        // A usage with no name yet stays as it is.
        assert!(bindings.contains_key(&InputId::from("key:0x99")));
        assert!(!profile.name_legacy_keys());
    }
}
