//! Route explicit Tartarus bindings off the input thread. A selection is
//! resolved against a fresh reading and checked again by the hardware service.
use crate::{DeviceStatus, Engine, HardwareCommand};
use neuron_core::{LocalStick, StickSetting, TartarusAction};
use neuron_devices::razer::tartarus::{Keymaps, Orientation, StickAction, StickChange, StickMode, StickSide};
use neuron_io::config::{StickRoute, StickTuning, StickTurn};
use std::sync::{Arc, mpsc};

pub(crate) fn listen(engine: &Arc<Engine>) {
    let (tx, rx) = mpsc::sync_channel(0);
    engine.routing.set_tartarus_handler(tx);
    let weak = Arc::downgrade(engine);
    std::thread::spawn(move || {
        for (id, action) in rx {
            let Some(engine) = weak.upgrade() else { break };
            if engine.routing.running()
                && let Err(error) = run(&engine, &id.0, action)
            {
                eprintln!("[tartarus] {error}");
            }
        }
    });
}

fn adjacent(mut slots: Vec<u8>, active: u8, next: bool) -> Option<u8> {
    slots.sort_unstable();
    let index = slots.iter().position(|&n| n == active)?;
    let delta = if next { 1 } else { slots.len() - 1 };
    Some(slots[(index + delta) % slots.len()])
}

fn setting_edit(maps: &Keymaps, setting: StickSetting) -> Option<StickAction> {
    use StickSetting::*;
    let before = maps.stick;
    Some(match setting {
        Analog => StickAction::Mode(StickMode::Analog),
        FourWay => StickAction::Mode(StickMode::FourWay),
        EightWay => StickAction::Mode(StickMode::EightWay),
        CycleMode => StickAction::Mode(match before.mode? {
            StickMode::Analog => StickMode::FourWay,
            StickMode::FourWay => StickMode::EightWay,
            StickMode::EightWay => StickMode::Analog,
        }),
        DefaultOrientation => StickAction::Orientation(Orientation::Default),
        Rotated => StickAction::Orientation(Orientation::Rotated),
        ToggleOrientation => StickAction::Orientation(match before.orientation? {
            Orientation::Default => Orientation::Rotated,
            Orientation::Rotated => Orientation::Default,
        }),
        LeftStick => StickAction::Side(StickSide::Left),
        RightStick => StickAction::Side(StickSide::Right),
        ToggleSide => StickAction::Side(match before.side? {
            StickSide::Left => StickSide::Right,
            StickSide::Right => StickSide::Left,
        }),
    })
}

// A missing slot, a stale target and a value already in effect all avoid a write.
fn plan(d: &DeviceStatus, action: TartarusAction) -> Option<HardwareCommand> {
    use TartarusAction::*;
    let onboard = d.onboard.as_ref()?;
    let active = onboard.active;
    if matches!(action, NextProfile | PreviousProfile) {
        let to = adjacent(onboard.profiles.clone(), active, action == NextProfile)?;
        return (to != active).then_some(HardwareCommand::Activate { from: active, to });
    }
    let maps = d.keymaps.as_ref()?;
    let edit = match action {
        NextKeymap | PreviousKeymap => StickAction::Keymap(adjacent(
            maps.names.iter().map(|(n, _)| *n).collect(),
            maps.active,
            action == NextKeymap,
        )?),
        Keymap { number } => StickAction::Keymap(number),
        Stick { profile, keymap, setting } if active == profile && maps.active == keymap => {
            setting_edit(maps, setting)?
        }
        _ => return None,
    };
    let change = StickChange { profile: active, keymap: maps.active, before: maps.stick, edit };
    change.matches(active, maps).then_some(HardwareCommand::SetStick(change))
}

fn local(mut tuning: StickTuning, mode: StickMode, setting: LocalStick) -> StickTuning {
    use LocalStick::*;
    let (route, turn) = match mode {
        StickMode::Analog => (&mut tuning.route, &mut tuning.turn),
        _ => (&mut tuning.dpad_route, &mut tuning.dpad_turn),
    };
    match setting {
        Neuron => *route = StickRoute::Neuron,
        Gamepad => *route = StickRoute::Gamepad,
        Both => *route = StickRoute::Both,
        CycleRoute => {
            *route = match route {
                StickRoute::Neuron => StickRoute::Gamepad,
                StickRoute::Gamepad => StickRoute::Both,
                StickRoute::Both => StickRoute::Neuron,
            }
        }
        NoTurn => *turn = StickTurn::None,
        Left => *turn = StickTurn::Left,
        Right => *turn = StickTurn::Right,
        Half => *turn = StickTurn::Half,
        CycleTurn => {
            *turn = match turn {
                StickTurn::None => StickTurn::Right,
                StickTurn::Right => StickTurn::Half,
                StickTurn::Half => StickTurn::Left,
                StickTurn::Left => StickTurn::None,
            }
        }
    }
    tuning
}

fn agrees(d: &DeviceStatus, active: u8, profiles: &[u8], maps: &Keymaps) -> bool {
    d.onboard.as_ref().is_some_and(|o| o.active == active && o.profiles == profiles)
        && d.keymaps.as_ref().is_some_and(|m| {
            m.active == maps.active
                && m.stick == maps.stick
                && m.names.iter().map(|v| v.0).eq(maps.names.iter().map(|v| v.0))
        })
}

fn refresh(engine: &Engine, address: &str) {
    let start = std::time::Instant::now();
    let statuses = engine.devices.scan(Some(address));
    engine.learn(&statuses, start);
    engine.devices_changed();
}

fn run(engine: &Arc<Engine>, id: &str, action: TartarusAction) -> Result<(), String> {
    let Some(mut d) = engine.devices.last_read().into_iter().find(|d| d.id == id) else { return Ok(()) };
    if d.asleep || d.error.is_some() || !HardwareCommand::supports_stick_edit(&d) {
        return Ok(());
    }
    let address = d.address();
    let (active, slots, maps) = engine.devices.tartarus_selection(id, &address)?;
    if !agrees(&d, active, &slots, &maps) {
        refresh(engine, &address);
        let Some(updated) = engine.devices.last_read().into_iter().find(|d| d.id == id && d.address() == address)
        else {
            return Ok(());
        };
        if updated.asleep
            || updated.error.is_some()
            || !HardwareCommand::supports_stick_edit(&updated)
            || !agrees(&updated, active, &slots, &maps)
        {
            return Ok(());
        }
        d = updated;
    }
    if !engine.routing.running() {
        return Ok(());
    }
    if let TartarusAction::Local { setting } = action {
        let Some(mode) = d.keymaps.as_ref().and_then(|m| m.stick.mode) else { return Ok(()) };
        let Some(slot) = d.onboard.as_ref().map(|o| o.active) else { return Ok(()) };
        engine.routing.update_stick_tuning(id, slot, |t| Some(local(t, mode, setting)))?;
        engine.devices_changed();
        return Ok(());
    }
    let Some(command) = plan(&d, action) else { return Ok(()) };
    // As with an absolute profile binding, preserve the automatic switching rule.
    // The device checks the source slot again before switching.
    if let HardwareCommand::Activate { from, to } = command {
        if engine.devices.use_profile(id, to, Some(from))?.is_none() {
            refresh(engine, &address);
        }
        return Ok(());
    }
    let result = engine.reader().run_hardware(id, &address, command);
    // Even an unconfirmed edit may have changed the keypad. Never retry a write.
    refresh(engine, &address);
    result.map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use TartarusAction::*;
    use neuron_devices::razer::tartarus::StickSettings;

    fn keypad() -> DeviceStatus {
        DeviceStatus {
            onboard: Some(crate::OnboardStatus {
                slots: 4,
                profiles: vec![4, 1, 3],
                active: 1,
                items: vec![],
                buttons: vec![],
            }),
            keymaps: Some(Keymaps {
                active: 2,
                names: vec![(7, "Race".into()), (2, "Base".into()), (4, "Game".into())],
                click: None,
                stick: StickSettings {
                    profile: 0,
                    mode: Some(StickMode::Analog),
                    side: Some(StickSide::Right),
                    orientation: Some(Orientation::Default),
                },
            }),
            ..Default::default()
        }
    }

    fn edit(d: &DeviceStatus, action: TartarusAction) -> Option<StickAction> {
        match plan(d, action)? {
            HardwareCommand::SetStick(change) => Some(change.edit),
            _ => panic!("unexpected profile change"),
        }
    }

    #[test]
    fn selection_is_fresh_only_for_the_same_slots_mode_and_active_keymap() {
        let d = keypad();
        let mut maps = d.keymaps.clone().unwrap();
        let slots = &[4, 1, 3];
        for (_, name) in &mut maps.names {
            name.clear();
        }
        assert!(agrees(&d, 1, slots, &maps));
        assert!(!agrees(&d, 3, slots, &maps));
        assert!(!agrees(&d, 1, &[1, 3], &maps));
        maps.active = 4;
        assert!(!agrees(&d, 1, slots, &maps));
        maps.active = 2;
        maps.stick.mode = Some(StickMode::EightWay);
        assert!(!agrees(&d, 1, slots, &maps));
    }

    #[test]
    fn step_uses_numbers_skips_holes_and_wraps() {
        let d = keypad();
        assert!(matches!(plan(&d, NextProfile), Some(HardwareCommand::Activate { from: 1, to: 3 })));
        assert!(matches!(plan(&d, PreviousProfile), Some(HardwareCommand::Activate { from: 1, to: 4 })));
        assert_eq!(edit(&d, PreviousKeymap), Some(StickAction::Keymap(7)));
        assert_eq!(edit(&d, NextKeymap), Some(StickAction::Keymap(4)));
        assert_eq!(edit(&d, Keymap { number: 7 }), Some(StickAction::Keymap(7)));
        for number in [0, 2, 3, 8, 9] {
            assert_eq!(edit(&d, Keymap { number }), None);
        }
        assert_eq!(adjacent(vec![], 1, true), None);
        assert_eq!(adjacent(vec![2, 3], 1, true), None);
    }

    #[test]
    fn saved_setting_is_bound_to_one_profile_and_keymap() {
        use StickSetting::*;
        let mut d = keypad();
        let scoped = |setting| Stick { profile: 1, keymap: 2, setting };
        assert_eq!(edit(&d, scoped(ToggleOrientation)), Some(StickAction::Orientation(Orientation::Rotated)));
        assert_eq!(edit(&d, scoped(ToggleSide)), Some(StickAction::Side(StickSide::Left)));
        for same in [RightStick, DefaultOrientation, Analog] {
            assert_eq!(edit(&d, scoped(same)), None);
        }
        assert_eq!(edit(&d, scoped(CycleMode)), Some(StickAction::Mode(StickMode::FourWay)));
        d.keymaps.as_mut().unwrap().stick = StickSettings { mode: Some(StickMode::FourWay), ..Default::default() };
        assert_eq!(edit(&d, scoped(ToggleSide)), None);
        assert_eq!(edit(&d, scoped(LeftStick)), None);
        assert_eq!(edit(&d, scoped(CycleMode)), Some(StickAction::Mode(StickMode::EightWay)));
        d.keymaps.as_mut().unwrap().stick.mode = Some(StickMode::EightWay);
        assert_eq!(edit(&d, scoped(CycleMode)), Some(StickAction::Mode(StickMode::Analog)));
        d.keymaps.as_mut().unwrap().active = 7;
        assert_eq!(edit(&d, scoped(CycleMode)), None);
        d.keymaps.as_mut().unwrap().active = 2;
        d.onboard.as_mut().unwrap().active = 3;
        assert_eq!(edit(&d, scoped(CycleMode)), None);
        assert_eq!(edit(&d, Stick { profile: 3, keymap: 2, setting: CycleMode }), None);
    }

    #[test]
    fn local_settings_preserve_the_other_family_and_the_deadzone() {
        let initial = StickTuning { deadzone: 45, cardinal_only: true, turn: StickTurn::Left, ..Default::default() };
        let digital = local(initial, StickMode::FourWay, LocalStick::Both);
        let rotated = local(digital, StickMode::EightWay, LocalStick::CycleTurn);
        assert_eq!(rotated, StickTuning { dpad_route: StickRoute::Both, dpad_turn: StickTurn::Right, ..initial });
        let mut t = rotated;
        for _ in 0..4 {
            t = local(t, StickMode::Analog, LocalStick::CycleTurn);
        }
        for _ in 0..3 {
            t = local(t, StickMode::Analog, LocalStick::CycleRoute);
        }
        assert_eq!(t, rotated);
        assert!(plan(&keypad(), Local { setting: LocalStick::Gamepad }).is_none());
    }
}
