//! Device models shipped with Neuron: for each supported device, its inputs and the signal each
//! one sends in the neutral configuration Neuron expects on the device.

use neuron_core::{DeviceId, DeviceModel};

/// Razer Naga V3 Pro, as configured on 2026-11-28 (backup in `tools/backups`): the button below
/// the wheel sends F18 and the ring finger click sends F19 instead of their onboard functions; the
/// 12 side buttons keep their default number-row keys. The wheel tilts never reach macOS in normal
/// device mode and the DPI buttons are handled by the mouse itself, so they have no signal.
const NAGA_V3_PRO: (&str, &str) = ("1532:00e8", include_str!("../models/razer-naga-v3-pro.json"));

const MODELS: &[(&str, &str)] = &[NAGA_V3_PRO];

/// Every built-in model, keyed by the id the I/O layer gives the device.
pub fn builtin() -> Vec<(DeviceId, DeviceModel)> {
    MODELS
        .iter()
        .map(|(id, json)| (DeviceId::from(*id), serde_json::from_str(json).expect("built-in device model is valid")))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use neuron_core::{InputId, Key, Signal};

    #[test]
    fn built_in_models_parse_and_tell_every_input_apart() {
        for (id, model) in builtin() {
            assert!(model.problems().is_empty(), "{id}: {:?}", model.problems());
        }
    }

    #[test]
    fn naga_buttons_that_reach_the_host() {
        let (_, naga) = builtin().into_iter().find(|(id, _)| id == &DeviceId::from("1532:00e8")).unwrap();
        assert_eq!(naga.input_for(Signal::Key(Key::F19)), InputId::from("ring_click"));
        assert_eq!(naga.input_for(Signal::Key(Key::F18)), InputId::from("below_wheel"));
        assert_eq!(naga.input_for(Signal::Key(Key::from_name("equal").unwrap())), InputId::from("side_12"));
        assert_eq!(naga.input_for(Signal::Button(3)), InputId::from("wheel_click"));
    }
}
