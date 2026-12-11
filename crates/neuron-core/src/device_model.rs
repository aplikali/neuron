//! Device models: the physical inputs of a device, and the signal each one sends in the device's
//! neutral configuration.
//!
//! Profiles refer to inputs, never to signals: they survive changes to the neutral configuration,
//! read the same on every platform, and two inputs can never be confused as long as the model
//! gives each one its own signal (`DeviceModel::problems` reports those that share one).

use std::collections::BTreeMap;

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

    /// The model as the device is set now. `sends` gives, for inputs it lists, the signal each
    /// sends where the device keeps its own settings, or none when it sends nothing Neuron can tell
    /// it by; the other inputs send the model's. A signal several inputs send stays with the input
    /// the model gives it to, or else with the first one: Neuron cannot tell the others apart from
    /// it, and sees none of them.
    pub fn as_set(&self, sends: &BTreeMap<InputId, Option<Signal>>) -> DeviceModel {
        let mut model = self.clone();
        for input in &mut model.inputs {
            if let Some(&signal) = sends.get(&input.id) {
                input.signal = signal;
            }
        }
        let mut taken = BTreeMap::new();
        // The inputs that send what the model gives them first, so that they keep it.
        let order = (0..model.inputs.len()).filter(|&i| self.inputs[i].signal == model.inputs[i].signal);
        let others = (0..model.inputs.len()).filter(|&i| self.inputs[i].signal != model.inputs[i].signal);
        for i in order.chain(others).collect::<Vec<_>>() {
            if let Some(signal) = model.inputs[i].signal
                && taken.insert(signal, i).is_some()
            {
                model.inputs[i].signal = None;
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
        let sends = |list: &[(&str, Option<Signal>)]| list.iter().map(|(id, s)| (InputId::from(*id), *s)).collect();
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
        let set = model.as_set(&sends(&[
            ("ring_click", Some(Signal::Key(Key::F18))),
            ("below_wheel", Some(Signal::Key(Key::F19))),
        ]));
        assert_eq!(set.input_for(Signal::Key(Key::F18)), InputId::from("ring_click"));
        assert_eq!(set.input_for(Signal::Key(Key::F19)), InputId::from("below_wheel"));
        // A button that sends nothing Neuron can tell it by, as one the device handles itself.
        let set = model.as_set(&sends(&[("ring_click", None)]));
        assert_eq!(set.input_for(Signal::Key(Key::F19)), InputId::from("key:f19"));
        // Two buttons set to one signal the model gives neither: the first in the model keeps it.
        let set = model.as_set(&sends(&[("ring_click", Some(q)), ("below_wheel", Some(q))]));
        assert_eq!(set.input_for(q), InputId::from("ring_click"));
        assert_eq!(set.input(&"below_wheel".into()).unwrap().signal, None);
        assert!(set.problems().is_empty());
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
