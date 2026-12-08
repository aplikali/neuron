//! Device models: the physical inputs of a device, and the signal each one sends in the device's
//! neutral configuration.
//!
//! Profiles refer to inputs, never to signals: they survive changes to the neutral configuration,
//! read the same on every platform, and two inputs can never be confused as long as the model
//! gives each one its own signal (`DeviceModel::problems` reports those that share one).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::Key;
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
    /// The device's own number for the input in its onboard button mapping, when the neutral
    /// configuration is set on the device itself: Neuron makes the button send `signal`, at the
    /// user's request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub onboard: Option<u8>,
    /// The key the input stands for, when its signal is only there to tell it apart: one of the
    /// Defy's four Shift keys sends F13 in Neuron's layer. Where no layer binds the input, it is
    /// this key rather than its signal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<Key>,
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
    fn reports_inputs_that_cannot_be_told_apart() {
        // Two inputs sending the same signal, like two Defy keys both set to A in Bazecor.
        let mut model = naga();
        model.inputs.push(InputDef {
            id: "side_1".into(),
            label: "Copy".into(),
            signal: None,
            onboard: None,
            role: None,
        });
        model.inputs.push(InputDef {
            id: "side_2".into(),
            label: "Side 2".into(),
            signal: Some(Signal::Key(Key::F19)),
            onboard: None,
            role: None,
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
