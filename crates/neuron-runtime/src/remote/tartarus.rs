//! Paths and copyable labels share one vocabulary. Native edits carry their
//! full scope so a shortcut cannot silently start editing a different keymap.
use crate::{DeviceStatus, HardwareCommand};
use neuron_core::{LocalStick as Local, StickSetting as Setting, TartarusAction as Action};

const STEPS: &[(&str, Action, &str)] = &[
    ("profile/previous", Action::PreviousProfile, "Profil précédent"),
    ("profile/next", Action::NextProfile, "Profil suivant"),
    ("keymap/previous", Action::PreviousKeymap, "Disposition précédente"),
    ("keymap/next", Action::NextKeymap, "Disposition suivante"),
];

const STICK: &[(&str, Setting, &str)] = &[
    ("mode/analog", Setting::Analog, "Analogique pur"),
    ("mode/4", Setting::FourWay, "4 directions"),
    ("mode/8", Setting::EightWay, "8 directions"),
    ("mode/cycle", Setting::CycleMode, "Mode suivant"),
    ("orientation/default", Setting::DefaultOrientation, "Orientation par défaut"),
    ("orientation/rotated", Setting::Rotated, "Orientation pivotée"),
    ("orientation/toggle", Setting::ToggleOrientation, "Basculer l’orientation"),
    ("side/left", Setting::LeftStick, "Stick gauche"),
    ("side/right", Setting::RightStick, "Stick droit"),
    ("side/toggle", Setting::ToggleSide, "Basculer gauche/droite"),
];

const LOCAL: &[(&str, Local, &str)] = &[
    ("route/neuron", Local::Neuron, "Sortie Neuron"),
    ("route/gamepad", Local::Gamepad, "Sortie manette"),
    ("route/both", Local::Both, "Sortie Neuron + manette"),
    ("route/cycle", Local::CycleRoute, "Sortie suivante"),
    ("rotation/none", Local::NoTurn, "Sans rotation"),
    ("rotation/left", Local::Left, "Rotation 90° à gauche"),
    ("rotation/right", Local::Right, "Rotation 90° à droite"),
    ("rotation/half", Local::Half, "Rotation 180°"),
    ("rotation/cycle", Local::CycleTurn, "Rotation suivante"),
];

fn lookup<T: Copy>(entries: &[(&str, T, &str)], group: &str, value: &str) -> Option<T> {
    entries.iter().find(|e| e.0.split_once('/') == Some((group, value))).map(|e| e.1)
}

pub(super) fn parse(parts: &[&str]) -> Option<Action> {
    let slot = |s: &str, max| s.parse::<u8>().ok().filter(|n| (1..=max).contains(n));
    match *parts {
        ["profile", p, "keymap", k, "stick", group, value] => {
            Some(Action::Stick { profile: slot(p, 4)?, keymap: slot(k, 8)?, setting: lookup(STICK, group, value)? })
        }
        ["local", group, value] => Some(Action::Local { setting: lookup(LOCAL, group, value)? }),
        [group, value] => lookup(STEPS, group, value).or_else(|| match group {
            "keymap" => Some(Action::Keymap { number: slot(value, 8)? }),
            _ => None,
        }),
        _ => None,
    }
}

pub(super) fn lines(d: &DeviceStatus, mut add: impl FnMut(&str, String)) {
    if d.asleep || d.error.is_some() || !HardwareCommand::supports_stick_edit(d) {
        return;
    }
    let Some(o) = &d.onboard else { return };
    let mut offer = |action, path: &str, label: String| {
        if crate::tartarus::available(d, action) {
            add(path, label);
        }
    };
    for &(path, action, label) in STEPS {
        offer(action, path, label.into());
    }
    let Some(maps) = &d.keymaps else { return };
    for (number, name) in &maps.names {
        let mut label = format!("Disposition {number}");
        if !name.is_empty() {
            label.push_str(" · ");
            label.push_str(name);
        }
        offer(Action::Keymap { number: *number }, &format!("keymap/{number}"), label);
    }
    let (profile, keymap) = (o.active, maps.active);
    for &(path, setting, label) in STICK {
        offer(
            Action::Stick { profile, keymap, setting },
            &format!("profile/{profile}/keymap/{keymap}/stick/{path}"),
            format!("Sur le pavé · Profil {profile} · Disposition {keymap} · {label}"),
        );
    }
    for &(path, setting, label) in LOCAL {
        offer(Action::Local { setting }, &format!("local/{path}"), format!("Sur ce Mac · {label}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::{Target, device_lines};
    use neuron_core::DeviceCommand;
    use neuron_devices::razer::tartarus::{Keymaps, Orientation, StickMode, StickSettings, StickSide};

    fn pad() -> DeviceStatus {
        DeviceStatus {
            id: "razer:TESTPAD".into(),
            serial: Some("TESTPAD".into()),
            vendor_id: 0x1532,
            connection: "1532:02eb".into(),
            location: Some(42),
            kind: Some(crate::DeviceKind::Keypad),
            firmware: Some("1.02".into()),
            onboard: Some(crate::OnboardStatus {
                active: 1,
                profiles: vec![1, 4],
                slots: 4,
                items: vec![],
                buttons: vec![],
            }),
            keymaps: Some(Keymaps {
                active: 2,
                names: vec![(2, "FPS".into()), (8, "".into())],
                click: None,
                stick: StickSettings {
                    mode: Some(StickMode::Analog),
                    orientation: Some(Orientation::Default),
                    side: Some(StickSide::Right),
                    ..Default::default()
                },
            }),
            ..Default::default()
        }
    }

    #[test]
    fn every_advertised_address_round_trips_and_uses_the_right_unit() {
        let d = pad();
        let lines = device_lines("", &d, None);
        let mut actions = Vec::new();
        for (path, _) in &lines {
            let Some(Target::Device { device, command }) = crate::remote::parse(path) else { panic!("{path}") };
            assert_eq!(device, d.id);
            match command {
                DeviceCommand::Profile { profile: 1 | 4 } => {}
                DeviceCommand::Tartarus { action } => {
                    assert!(crate::tartarus::available(&d, action));
                    assert!(!actions.contains(&action));
                    actions.push(action);
                }
                _ => panic!("{command:?}"),
            }
        }
        assert_eq!(actions.len(), 4 + 2 + 10 + 9);
        assert!(lines.iter().any(|(path, label)| path.ends_with("/keymap/2") && label.contains("FPS")));
        assert!(actions.contains(&Action::Keymap { number: 8 }));
        assert!(actions.contains(&Action::Stick { profile: 1, keymap: 2, setting: Setting::CycleMode }));
        assert!(actions.contains(&Action::Local { setting: Local::Both }));
    }

    #[test]
    fn catalogue_tracks_analog_settings_firmware_and_hybrid_slot() {
        let mut d = pad();
        let has = |d: &DeviceStatus, s: &str| device_lines("", d, None).iter().any(|(url, _)| url.contains(s));
        d.onboard.as_mut().unwrap().active = 4;
        assert!(has(&d, "/profile/4/keymap/2/stick/orientation/toggle"));
        assert!(!has(&d, "/mode/"));
        d.onboard.as_mut().unwrap().active = 1;
        d.keymaps.as_mut().unwrap().stick = StickSettings { mode: Some(StickMode::EightWay), ..Default::default() };
        assert!(has(&d, "/mode/analog"));
        assert!(!has(&d, "/orientation/") && !has(&d, "/side/"));
        assert!(has(&d, "/local/rotation/cycle"));
        d.firmware = None;
        assert!(!has(&d, "/keymap/") && !has(&d, "/local/"));
        assert!(has(&d, "/profile/4"));
    }

    #[test]
    fn native_paths_require_both_slots_and_a_known_setting() {
        for suffix in [
            "stick/mode/4",
            "keymap/0",
            "keymap/9",
            "profile/5/keymap/1/stick/mode/4",
            "profile/1/keymap/0/stick/side/left",
            "profile/1/keymap/2/stick/mode/6",
            "profile/1/keymap/2/stick/side%2Fleft",
            "local/route/x",
            "keymap/next/foo",
        ] {
            assert_eq!(crate::remote::parse(&format!("/device/razer:TESTPAD/{suffix}")), None);
        }
    }
}
