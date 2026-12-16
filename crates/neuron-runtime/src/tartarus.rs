//! Route explicit Tartarus bindings off the input thread. A selection is
//! resolved against a fresh reading and checked again by the hardware service.
use crate::{DeviceStatus, Engine, HardwareCommand};
use neuron_core::{LocalStick, StickSetting, TartarusAction};
use neuron_devices::razer::tartarus::{Keymaps, Orientation, StickAction, StickChange, StickMode, StickSide};
use neuron_io::config::{StickRoute, StickTuning, StickTurn};
use std::sync::{Arc, mpsc};

pub(crate) struct Request {
    pub id: String,
    pub action: TartarusAction,
    // HTTP requests wait for readback. Input events never block.
    pub reply: Option<mpsc::Sender<Result<(), String>>>,
}

pub(crate) fn listen(engine: &Arc<Engine>) {
    let (tx, rx) = mpsc::sync_channel(0);
    engine.routing.set_tartarus_handler(tx);
    let weak = Arc::downgrade(engine);
    std::thread::spawn(move || {
        for Request { id, action, reply } in rx {
            let Some(engine) = weak.upgrade() else { break };
            if let Some(reply) = reply {
                let _ = reply.send(run(&engine, &id, action, true));
            } else if engine.routing.running()
                && let Err(error) = run(&engine, &id, action, false)
            {
                eprintln!("[tartarus] {error}");
            }
        }
    });
}

/// Shared by the picker, HTTP catalogue and the fresh check on the command worker.
/// An explicit value already in effect is valid and needs no write.
pub fn tartarus_action_available(active: u8, profiles: usize, maps: Option<&Keymaps>, action: TartarusAction) -> bool {
    use TartarusAction::*;
    if matches!(action, PreviousProfile | NextProfile) {
        return profiles > 1;
    }
    let Some(maps) = maps else { return false };
    let Some(mode) = maps.stick.mode else { return false };
    if matches!(action, Local { .. }) {
        return true;
    }
    if maps.stick.profile != 0
        || !maps.names.iter().any(|&(n, _)| n == maps.active)
        || (mode == StickMode::Analog && (maps.stick.side.is_none() || maps.stick.orientation.is_none()))
    {
        return false;
    }
    match action {
        Keymap { number } => maps.names.iter().any(|&(n, _)| n == number),
        NextKeymap | PreviousKeymap => maps.names.len() > 1,
        Stick { profile, keymap, setting } if active == profile && maps.active == keymap => {
            use StickSetting::*;
            match setting {
                Analog | FourWay | EightWay | CycleMode => profile == 1,
                DefaultOrientation | Rotated | ToggleOrientation | LeftStick | RightStick | ToggleSide => {
                    mode == StickMode::Analog
                }
            }
        }
        _ => false,
    }
}

pub(crate) fn available(d: &DeviceStatus, action: TartarusAction) -> bool {
    d.onboard
        .as_ref()
        .is_some_and(|o| tartarus_action_available(o.active, o.profiles.len(), d.keymaps.as_ref(), action))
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

const UNAVAILABLE: &str = "Tartarus V2 Pro indisponible ou non identifié. Actualise la liste.";
const STALE: &str = "Vérifie le profil, la disposition et le mode actifs sur le Tartarus.";

fn resolve(devices: Vec<DeviceStatus>, id: &str, action: TartarusAction) -> Result<DeviceStatus, String> {
    // A native edit stays pinned to the original unit, even if another keypad takes its port.
    if matches!(action, TartarusAction::Stick { .. }) && !id.starts_with("razer:") {
        return Err("Utilise l’adresse du stick avec le numéro de série indiqué dans la liste.".into());
    }
    let mut matching = devices.into_iter().filter(|d| d.id == id || d.connection == id);
    let d = matching.next().ok_or(UNAVAILABLE)?;
    if matching.next().is_some() || d.asleep || d.error.is_some() || !HardwareCommand::supports_stick_edit(&d) {
        return Err(UNAVAILABLE.into());
    }
    Ok(d)
}

fn run(engine: &Arc<Engine>, id: &str, action: TartarusAction, remote: bool) -> Result<(), String> {
    if engine.stopping() {
        return Err("Neuron se ferme.".into());
    }
    let mut d = resolve(engine.devices.last_read_by_address(), id, action)?;
    let unit = d.id.clone();
    let id = unit.as_str();
    let address = d.address();
    let (active, slots, maps) = engine.devices.tartarus_selection(id, &address)?;
    if !agrees(&d, active, &slots, &maps) {
        refresh(engine, &address);
        let updated = resolve(engine.devices.last_read_by_address(), id, action)?;
        if updated.address() != address || !agrees(&updated, active, &slots, &maps) {
            return Err(STALE.into());
        }
        d = updated;
    }
    // Like other device URLs, an explicit API request works with routing paused.
    if engine.stopping() || (!remote && !engine.routing.running()) {
        return Err("Routage interrompu.".into());
    }
    if !available(&d, action) {
        return Err(STALE.into());
    }
    if let TartarusAction::Local { setting } = action {
        let mode = maps.stick.mode.ok_or(STALE)?;
        engine.routing.update_stick_tuning(id, active, |t| Some(local(t, mode, setting)))?;
        engine.devices_changed();
        return Ok(());
    }
    let Some(command) = plan(&d, action) else { return Ok(()) };
    // As with an absolute profile binding, preserve the automatic switching rule.
    // The device checks the source slot again before switching.
    if let HardwareCommand::Activate { from, to } = command {
        if engine.devices.use_profile(id, to, Some(from))?.is_none() {
            refresh(engine, &address);
            return Err(STALE.into());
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
            id: "razer:TESTPAD".into(),
            serial: Some("TESTPAD".into()),
            vendor_id: 0x1532,
            connection: "1532:02eb".into(),
            kind: Some(crate::DeviceKind::Keypad),
            location: Some(42),
            firmware: Some("1.02".into()),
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

    #[test]
    fn only_a_unique_serial_can_address_an_onboard_stick_edit() {
        let d = keypad();
        let stick = Stick { profile: 1, keymap: 2, setting: StickSetting::ToggleSide };
        assert!(resolve(vec![d.clone()], &d.id, stick).is_ok());
        assert!(resolve(vec![d.clone()], &d.connection, stick).is_err());
        assert!(resolve(vec![d.clone()], &d.connection, NextProfile).is_ok());
        let other =
            DeviceStatus { id: "razer:OTHER".into(), serial: Some("OTHER".into()), location: Some(43), ..d.clone() };
        assert!(resolve(vec![d.clone(), other.clone()], &d.connection, NextProfile).is_err());
        assert!(resolve(vec![d.clone(), other], &d.id, stick).is_ok());
        assert!(resolve(vec![d.clone(), d.clone()], &d.id, stick).is_err());
        assert!(resolve(vec![DeviceStatus { serial: None, ..d.clone() }], &d.id, stick).is_err());
        assert!(resolve(vec![DeviceStatus { firmware: None, ..d.clone() }], &d.id, stick).is_err());
    }

    #[test]
    fn unavailable_and_already_applied_have_distinct_outcomes() {
        let d = keypad();
        let same = Stick { profile: 1, keymap: 2, setting: StickSetting::RightStick };
        for action in [Keymap { number: 2 }, same] {
            assert!(available(&d, action));
            assert!(plan(&d, action).is_none());
        }
        for action in [Keymap { number: 8 }, Stick { profile: 1, keymap: 4, setting: StickSetting::ToggleSide }] {
            assert!(!available(&d, action));
            assert!(plan(&d, action).is_none());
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
