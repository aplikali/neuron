//! Device models: the physical inputs of a device, and the signal each one sends in the device's
//! neutral configuration.
//!
//! Profiles refer to inputs, never to signals: they survive changes to the neutral configuration,
//! read the same on every platform, and two inputs can never be confused as long as the model
//! gives each one its own signal (`DeviceModel::problems` reports those that share one).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::input::{InputId, Signal};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputDef {
    pub id: InputId,
    /// Name shown in the app.
    pub label: String,
    /// Signal the input sends in the neutral configuration. `None` for an input Neuron cannot see,
    /// such as a button the device handles itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal: Option<Signal>,
    /// The device's own number for a button it handles itself at the factory (a mouse's DPI or
    /// scroll mode button): it sends `signal` only where the profile in use makes it, as the user
    /// sets it in the device page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub onboard: Option<u8>,
    /// The device's own number for the input in its onboard profiles, which the device page edits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button: Option<u8>,
}

/// What an input sends where the device keeps its own settings (`DeviceModel::as_set`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sends {
    /// The one signal it sends, by which Neuron can tell it: none when it sends nothing of the kind.
    pub signal: Option<Signal>,
    /// The signals it sends at other times: each key of a combination, or what it sends on a layer
    /// the device holds itself (a Razer device's Hypershift).
    pub also: Vec<Signal>,
}

impl From<Option<Signal>> for Sends {
    fn from(signal: Option<Signal>) -> Sends {
        Sends { signal, also: Vec::new() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceModel {
    pub name: String,
    pub inputs: Vec<InputDef>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelProblem {
    DuplicateInput(InputId),
    /// Several inputs send the same signal, so Neuron cannot tell them apart.
    SharedSignal {
        signal: Signal,
        inputs: Vec<InputId>,
    },
}

impl DeviceModel {
    /// The input that sent `signal`. A signal the model does not list comes from an input the
    /// model does not describe; it is identified by the signal itself, as on a device without a
    /// model.
    pub fn input_for(&self, signal: Signal) -> InputId {
        self.inputs
            .iter()
            .find(|input| input.signal == Some(signal))
            .map_or_else(|| InputId::from(signal), |input| input.id.clone())
    }

    /// The model as the device is set now: `sends` says what the inputs it lists send where the
    /// device keeps its own settings, and the other inputs send the model's. A signal more than one
    /// input may send stays with the input the model gives it to, if that one sends it: Neuron
    /// cannot tell the others apart from it, and sees none of them; it sees none at all when the
    /// model gives the signal to none of them.
    pub fn as_set(&self, sends: &BTreeMap<InputId, Sends>) -> DeviceModel {
        let mut model = self.clone();
        for input in &mut model.inputs {
            if let Some(sends) = sends.get(&input.id) {
                input.signal = sends.signal;
            }
        }
        let mut senders: BTreeMap<Signal, BTreeSet<usize>> = BTreeMap::new();
        for (i, input) in model.inputs.iter().enumerate() {
            let also = sends.get(&input.id).map_or(&[][..], |sends| &sends.also[..]);
            for &signal in input.signal.iter().chain(also) {
                senders.entry(signal).or_default().insert(i);
            }
        }
        for (i, input) in model.inputs.iter_mut().enumerate() {
            if let Some(signal) = input.signal
                && senders[&signal].len() > 1
                && self.inputs[i].signal != Some(signal)
            {
                input.signal = None;
            }
        }
        model
    }

    pub fn input(&self, id: &InputId) -> Option<&InputDef> {
        self.inputs.iter().find(|input| &input.id == id)
    }

    pub fn problems(&self) -> Vec<ModelProblem> {
        let mut problems = Vec::new();
        let mut ids = BTreeMap::new();
        let mut signals: BTreeMap<Signal, Vec<InputId>> = BTreeMap::new();
        for input in &self.inputs {
            if ids.insert(&input.id, ()).is_some() {
                problems.push(ModelProblem::DuplicateInput(input.id.clone()));
            }
            if let Some(signal) = input.signal {
                signals.entry(signal).or_default().push(input.id.clone());
            }
        }
        problems.extend(
            signals
                .into_iter()
                .filter(|(_, inputs)| inputs.len() > 1)
                .map(|(signal, inputs)| ModelProblem::SharedSignal { signal, inputs }),
        );
        problems
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Key;

    fn naga() -> DeviceModel {
        serde_json::from_str(
            r#"{
                "name": "Razer Naga V3 Pro",
                "inputs": [
                    { "id": "left_click", "label": "Left click", "signal": "button:1" },
                    { "id": "ring_click", "label": "Ring finger click", "signal": "key:f19" },
                    { "id": "below_wheel", "label": "Button below the wheel", "signal": "key:f18" },
                    { "id": "side_1", "label": "Side 1", "signal": "key:1" },
                    { "id": "dpi_up", "label": "DPI up" }
                ]
            }"#,
        )
        .unwrap()
    }

    #[test]
    fn finds_the_input_behind_a_signal() {
        let model = naga();
        assert_eq!(model.input_for(Signal::Key(Key::F19)), InputId::from("ring_click"));
        assert_eq!(model.input_for(Signal::Button(1)), InputId::from("left_click"));
        // Not in the model: named after the signal.
        assert_eq!(model.input_for(Signal::Key(Key::A)), InputId::from("key:a"));
        assert_eq!(model.input(&"dpi_up".into()).map(|i| i.signal), Some(None));
        assert!(model.problems().is_empty());
    }

    #[test]
    fn a_device_s_own_settings_say_what_each_input_sends() {
        let model = naga();
        let q = Signal::Key(Key::from_name("q").unwrap());
        let sends = |list: &[(&str, Option<Signal>)]| {
            list.iter().map(|(id, signal)| (InputId::from(*id), Sends::from(*signal))).collect()
        };
        // The button below the wheel set to Q: Q is that button, F18 no input of the model's.
        let set = model.as_set(&sends(&[("below_wheel", Some(q))]));
        assert_eq!(set.input_for(q), InputId::from("below_wheel"));
        assert_eq!(set.input_for(Signal::Key(Key::F18)), InputId::from("key:f18"));
        assert_eq!(set.input_for(Signal::Key(Key::F19)), InputId::from("ring_click"), "unchanged");
        // Set to what the left click sends: the left click keeps it, and Neuron does not see the
        // button below the wheel.
        let set = model.as_set(&sends(&[("below_wheel", Some(Signal::Button(1)))]));
        assert_eq!(set.input_for(Signal::Button(1)), InputId::from("left_click"));
        assert_eq!(set.input(&"below_wheel".into()).unwrap().signal, None);
        // Two buttons swapped: each is told by what it sends now.
        let swapped = [("ring_click", Some(Signal::Key(Key::F18))), ("below_wheel", Some(Signal::Key(Key::F19)))];
        let set = model.as_set(&sends(&swapped));
        assert_eq!(set.input_for(Signal::Key(Key::F18)), InputId::from("ring_click"));
        assert_eq!(set.input_for(Signal::Key(Key::F19)), InputId::from("below_wheel"));
        // A button that sends nothing Neuron can tell it by, as one the device handles itself.
        let set = model.as_set(&sends(&[("ring_click", None)]));
        assert_eq!(set.input_for(Signal::Key(Key::F19)), InputId::from("key:f19"));
        // Two buttons set to one signal the model gives neither: Neuron tells neither by it.
        let set = model.as_set(&sends(&[("ring_click", Some(q)), ("below_wheel", Some(q))]));
        assert_eq!(set.input_for(q), InputId::from("key:q"));
        assert!(set.problems().is_empty());
        // Q under the device's Hypershift, or in a combination, on another button: the same.
        let shifted = Sends { signal: None, also: vec![Signal::Key(Key::LEFT_SHIFT), q] };
        let mut list: BTreeMap<InputId, Sends> = sends(&[("below_wheel", Some(q))]);
        list.insert("ring_click".into(), shifted);
        assert_eq!(model.as_set(&list).input_for(q), InputId::from("key:q"));
        // Its own Hypershift sending Q as well changes nothing.
        let list = [("below_wheel".into(), Sends { signal: Some(q), also: vec![q] })].into();
        assert_eq!(model.as_set(&list).input_for(q), InputId::from("below_wheel"));
        // What the model gives an input stays with it, though another sends it at times.
        let list = [("ring_click".into(), Sends { signal: None, also: vec![Signal::Button(1)] })].into();
        assert_eq!(model.as_set(&list).input_for(Signal::Button(1)), InputId::from("left_click"));
        let set = model.as_set(&sends(&[("below_wheel", Some(q))]));
        assert_eq!(set.as_set(&BTreeMap::new()), set, "applied once and for all");
    }

    #[test]
    fn reports_inputs_that_cannot_be_told_apart() {
        // Two inputs sending the same signal, like two Defy keys both set to A in Bazecor.
        let mut model = naga();
        model.inputs.push(InputDef {
            id: "side_1".into(),
            label: "Copy".into(),
            signal: None,
            onboard: None,
            button: None,
        });
        model.inputs.push(InputDef {
            id: "side_2".into(),
            label: "Side 2".into(),
            signal: Some(Signal::Key(Key::F19)),
            onboard: None,
            button: None,
        });
        assert_eq!(
            model.problems(),
            vec![
                ModelProblem::DuplicateInput("side_1".into()),
                ModelProblem::SharedSignal {
                    signal: Signal::Key(Key::F19),
                    inputs: vec!["ring_click".into(), "side_2".into()],
                },
            ]
        );
    }
}
