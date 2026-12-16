//! Device models shipped with Neuron: for each supported device, its inputs and the signal each
//! one sends in the neutral configuration Neuron expects on the device.

use neuron_core::{DeviceId, DeviceModel};

/// Razer Naga V3 Pro. In its neutral configuration, seven buttons the mouse handles itself at the
/// factory (`onboard`) send a signal of their own, where the profile in use makes them, as the user
/// sets it in the device page:
/// - the wheel tilts send F13 and F16 instead of a repeated sideways scroll, which never says when
///   a tilt starts or ends;
/// - the button below the wheel sends F18 instead of switching the scroll mode;
/// - the second button below it, which does nothing at the factory, sends F17. It is 0x80: set to
///   "DPI up", it raised the DPI (2026-12-08);
/// - the ring finger click, which sends nothing at the factory either, sends F19;
/// - the two buttons left of the left click, DPI up (0x0B, front) and down (0x0C, rear) at the
///   factory, send mouse buttons 5 and 4. The mouse's own 0x04 and 0x05 belong to the 2-button
///   side plate, which sends buttons 4 and 5 as well: the model is for the 12-button plate.
///
/// The 12 side buttons keep their default number-row keys. The mouse keeps the buttons of its other
/// side plates in each profile as well, the 2-button one (0x04, 0x05) and the 6-button one (0x50 to
/// 0x55), which the device page edits apart from the drawing.
const NAGA_V3_PRO: (&str, &str) = ("1532:00e8", include_str!("../models/razer-naga-v3-pro.json"));

/// Razer Basilisk V3 Pro. In its neutral configuration, every button the mouse handles itself at
/// the factory sends a key, where the profile in use makes it, with the same keys as the Naga's
/// buttons of the same role: the wheel tilts send F13
/// and F16, the scroll mode button right below the wheel (0x6A, as on the Naga) F18, the DPI
/// button below it (0x60) F17 and the multi-function trigger (0x0F) F19. The mouse lists 13
/// records for its 13 buttons; the maintainer found which top button is which on 2026-12-07 (rz3,
/// github.com/cemozkeser/rz3, names them the other way round). The profile button underneath is
/// left alone.
const BASILISK_V3_PRO: (&str, &str) = ("1532:00ab", include_str!("../models/razer-basilisk-v3-pro.json"));

/// The Basilisk V3 Pro on its cable, which gives it another product id than its receiver's: the
/// same mouse, read the same way.
const BASILISK_V3_PRO_WIRED: (&str, &str) = ("1532:00aa", BASILISK_V3_PRO.1);

/// The Basilisk V3 Pro over Bluetooth, with another vendor id: the same buttons reach the Mac,
/// a keyboard's included (2026-12-11).
const BASILISK_V3_PRO_BLUETOOTH: (&str, &str) = ("068e:00ac", BASILISK_V3_PRO.1);

/// Razer Tartarus Pro with its factory mapping, as Razer's guide gives it for this layout (keys 01
/// to 19 from 1 to C, space bar on key 20, Alt on the thumb key, arrows on the thumbpad); checked
/// key by key on 2026-12-07.
const TARTARUS_PRO: (&str, &str) = ("1532:0244", include_str!("../models/razer-tartarus-pro.json"));

/// Razer Tartarus V2 Pro with its factory mapping, captured key by key on 2026-12-07 (firmware
/// 1.02). Caps lock on key 13 reaches Neuron only once a profile gives it an action (see
/// `docs/layers.md`, On macOS); the Hypershift, keymap and profile buttons work on the keypad
/// itself. The stick is read separately. Its XInput click can accompany HID motion.
/// `button` is each key's number in the keypad's
/// profiles (read 2026-12-10): the position of its factory key on a full keyboard, and for the
/// round buttons, as the maintainer found them on 2026-12-10, 0x3B Hypershift, 0xDA keymap and
/// 0xD9 profile. Synapse uses 0xDB for the Standard click in eight-way mode. Keep that
/// separate from the XInput click signal, which has no keyboard record in analog mode.
const TARTARUS_V2_PRO: (&str, &str) = ("1532:02eb", include_str!("../models/razer-tartarus-v2-pro.json"));

const MODELS: &[(&str, &str)] =
    &[NAGA_V3_PRO, BASILISK_V3_PRO, BASILISK_V3_PRO_WIRED, BASILISK_V3_PRO_BLUETOOTH, TARTARUS_PRO, TARTARUS_V2_PRO];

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

    #[test]
    fn basilisk_side_buttons_and_tartarus_keys() {
        let model = |id: &str| builtin().into_iter().find(|(d, _)| d == &DeviceId::from(id)).unwrap().1;
        for basilisk in ["1532:00ab", "1532:00aa", "068e:00ac"].map(model) {
            assert_eq!(basilisk.input_for(Signal::Button(4)), InputId::from("back"));
            assert_eq!(basilisk.input_for(Signal::Button(5)), InputId::from("forward"));
        }
        let tartarus = model("1532:0244");
        assert_eq!(tartarus.input_for(Signal::Key(Key::SPACE)), InputId::from("key_20"));
        assert_eq!(tartarus.input_for(Signal::Key(Key::LEFT_ALT)), InputId::from("thumb_key"));
        assert_eq!(tartarus.inputs.len(), 28);
        let v2 = model("1532:02eb");
        assert_eq!(v2.input_for(Signal::Key(Key::from_name("grave").unwrap())), InputId::from("key_1"));
        assert_eq!(v2.input_for(Signal::Key(Key::SPACE)), InputId::from("key_27"));
    }
}
