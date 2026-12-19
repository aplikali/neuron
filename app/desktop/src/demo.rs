//! Offline inventory with the same decoded slots and drafts as a live device.
//! No Reader, profile store or input service is created in this mode.
use super::{Device, Key, live, model};
use neuron_core::Signal;
use neuron_devices::{defy, razer::mapping::Action};
use neuron_runtime::{ButtonActions, DeviceKind, DeviceStatus, OnboardStatus};

pub fn stored_actions() -> neuron_runtime::StoredActions {
    let chord = |names: &[&str]| defy::KeymapKey::Keys {
        keys: names.iter().map(|name| Key::from_name(name).unwrap()).collect(),
    };
    neuron_runtime::StoredActions {
        superkeys: vec![
            [
                Some(chord(&["left_gui", "c"])),
                Some(chord(&["left_gui", "v"])),
                Some(chord(&["left_shift", "left_gui", "v"])),
                Some(chord(&["left_gui", "x"])),
                Some(defy::KeymapKey::Macro { number: 1 }),
            ],
            [
                Some(chord(&["escape"])),
                None,
                None,
                Some(defy::KeymapKey::Layer { layer: 3, mode: neuron_core::LayerMode::MoveTo }),
                None,
            ],
        ],
        macros: vec![
            vec![chord(&["left_gui", "c"]), chord(&["left_gui", "tab"]), chord(&["left_gui", "v"])],
            vec![
                chord(&["left_gui", "a"]),
                chord(&["left_gui", "c"]),
                chord(&["right"]),
                chord(&["enter"]),
                chord(&["left_gui", "v"]),
            ],
        ],
    }
}

pub fn unit(kind: Device) -> model::Unit {
    let mut device = DeviceStatus {
        id: kind.id().into(),
        name: kind.name().into(),
        connection: kind.id().into(),
        ..Default::default()
    };
    if kind.is_mouse() {
        device.vendor_id = neuron_devices::razer::VENDOR_ID;
        device.kind = Some(DeviceKind::Mouse);
        device.battery = Some(86);
        device.polling_hz = Some(1000);
        device.mouse_settings = super::mouse_settings::demo();
        if kind == Device::Naga {
            device.naga_plate_buttons = Some(12);
            device.mouse_settings.insert(neuron_devices::razer::mouse::Setting::Wheel, 2);
        }
        device.dpi = Some(1600);
        device.live_dpi_y = Some(1600);
        device.dpi_stages = vec![400, 800, 1600, 3200, 6400];
        device.live_stage_y = device.dpi_stages.clone();
        device.dpi_stage = Some(3);
        device.onboard =
            Some(OnboardStatus { slots: 5, profiles: vec![1, 2], active: 1, items: vec![], buttons: buttons(kind, 1) });
    } else {
        device.kind = Some(DeviceKind::Keyboard);
        device.active_layer = Some(0);
        device.keys = vec![None; defy::KEYS_PER_LAYER];
        for c in model::keyboard() {
            device.keys[c.position] = c.signal;
        }
        device.layer_keys = vec![device.keys.clone(); defy::LAYERS];
        for signal in device.layer_keys[1].iter_mut().flatten() {
            for (name, key) in [("w", Key::UP), ("a", Key::LEFT), ("s", Key::DOWN), ("d", Key::RIGHT)] {
                if *signal == Signal::Key(Key::from_name(name).unwrap()) {
                    *signal = Signal::Key(key);
                }
            }
        }
        device.layer_codes = device
            .layer_keys
            .iter()
            .map(|layer| {
                layer
                    .iter()
                    .map(|signal| match signal {
                        Some(Signal::Key(k)) => k.usage(),
                        _ => 0,
                    })
                    .collect()
            })
            .collect();
    }
    let mut unit = live::read_unit(device, None, &Default::default());
    if let Some(read) = &mut unit.reading
        && let Some(p) = &mut read.razer
    {
        read.can_select_dpi_stage = kind.is_mouse();
        read.can_edit_mouse = kind.is_mouse();
        p.slots[1].populate(&read.base, &p.buttons, &buttons(kind, 2));
    }
    unit
}

pub(super) fn model_buttons(kind: Device) -> Vec<ButtonActions> {
    use neuron_core::Signal;
    let model = neuron_devices::models::builtin().into_iter().find(|(k, _)| k.0 == kind.id()).unwrap().1;
    model
        .inputs
        .into_iter()
        .filter_map(|input| {
            let button = input.button?;
            let normal = match (kind, button) {
                (Device::Naga, 4 | 5 | 9 | 10) => Action::MouseButton { button },
                (Device::Naga, 11 | 12) => Action::Dpi { step: button - 10 },
                (Device::Naga, 14) => Action::Profile { step: 1 },
                (Device::Naga, 57) => Action::Hypershift,
                (Device::Naga, 106) => Action::ScrollMode,
                (Device::Naga, 80..=85) => Action::Key { modifiers: 0, key: Key(0x1e + u16::from(button - 80)) },
                _ => match input.signal {
                    Some(Signal::Key(key)) => Action::Key { modifiers: 0, key },
                    signal => signal.and_then(Action::sending).unwrap_or(Action::Disabled),
                },
            };
            Some(ButtonActions { button, normal, hypershift: Action::Disabled })
        })
        .collect()
}

fn buttons(kind: Device, slot: u8) -> Vec<ButtonActions> {
    if kind == Device::Naga {
        return model_buttons(kind);
    }
    let key = |name| Action::Key { modifiers: 0, key: Key::from_name(name).unwrap() };
    model::mouse()
        .into_iter()
        .map(|c| {
            let button = c.position as u8;
            let normal = match (slot, button) {
                (1, 3) | (2, 5) => key("f13"),
                (_, 15) => key("f19"),
                (_, 96) => Action::Dpi { step: 0 },
                (_, 106) => Action::ScrollMode,
                (_, 52) => Action::MouseButton { button: 0x68 },
                (_, 53) => Action::MouseButton { button: 0x69 },
                _ => Action::MouseButton { button },
            };
            let hypershift = match (slot, button) {
                (2, 3) => key("f14"),
                (_, 4) => key("left"),
                (_, 5) => key("right"),
                _ => normal.clone(),
            };
            ButtonActions { button, normal, hypershift }
        })
        .collect()
}

pub fn presets(profile: u8) -> neuron_devices::razer::presets::Presets {
    let mut raw = vec![profile, 3, 5];
    for (i, dpi) in [400u16, 800, 1600, 3200, 6400].into_iter().enumerate() {
        let [a, b] = dpi.to_be_bytes();
        raw.extend([i as u8 + 1, a, b, a, b, 0, 0]);
    }
    neuron_devices::razer::presets::Presets::parse(profile, &raw).unwrap()
}

pub fn tartarus() -> model::Unit {
    use neuron_devices::razer::tartarus::{Keymaps, StickMode, StickSettings};

    let kind = Device::TartarusV2;
    let (_, model) = neuron_devices::models::builtin().into_iter().find(|(id, _)| id.0 == kind.id()).unwrap();
    let buttons = model
        .inputs
        .into_iter()
        .filter_map(|input| {
            let button = input.button?;
            let normal = match input.signal {
                Some(Signal::Key(key)) => Action::Key { modifiers: 0, key },
                _ => Action::Disabled,
            };
            Some(ButtonActions { button, normal, hypershift: Action::Disabled })
        })
        .collect();
    let device = DeviceStatus {
        id: "razer:DEMOPAD".into(),
        serial: Some("DEMOPAD".into()),
        location: Some(42),
        firmware: Some("1.02".into()),
        name: kind.name().into(),
        connection: kind.id().into(),
        kind: Some(DeviceKind::Keypad),
        onboard: Some(OnboardStatus { slots: 4, profiles: vec![1], active: 1, items: vec![], buttons }),
        keymaps: Some(Keymaps {
            active: 2,
            names: vec![(2, "Jeu".into())],
            stick: StickSettings { mode: Some(StickMode::Analog), ..Default::default() },
            click: None,
        }),
        ..Default::default()
    };
    live::read_unit(device, None, &Default::default())
}

pub fn key_points(key: &neuron_io::TartarusKey) -> Option<[u8; 2]> {
    // Simulate missing points on the three auxiliary buttons.
    match (key.key, key.hypershift) {
        (0x3b | 0xd9 | 0xda, _) => None,
        (_, false) => Some([76, 70]),
        (_, true) => Some([127, 121]),
    }
}
