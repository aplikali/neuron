//! Tartarus V2 Pro firmware 1.02, observed with the physical keymap button.
//! Profile 0 addresses the live copy. The three LEDs encode the keymap, not the profile.
use super::report::{Command, commands};
use neuron_core::Key;

mod edit;
pub mod lighting;
pub use edit::{AnalogPreview, StickAction, StickChange};

/// Observed in Synapse and on firmware 1.02. This does not describe the center button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StickMode {
    Analog,
    FourWay,
    EightWay,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StickSide {
    #[default]
    Right,
    Left,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    Default,
    Rotated,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StickSettings {
    pub profile: u8,
    pub mode: Option<StickMode>,
    pub side: Option<StickSide>,
    pub orientation: Option<Orientation>,
}

fn read_stick(profile: u8, get: &mut impl FnMut(Command) -> Option<Vec<u8>>) -> StickSettings {
    let mut read = |id| get(Command::new(2, id, 0x50, &[profile]));
    let mode = read(0xb9).and_then(|a| stick_mode(profile, &a));
    let mut settings = StickSettings { profile, mode, ..Default::default() };
    // Synapse exposes these controls only in pure analog mode. Other modes can
    // retain bytes from an earlier assignment that no longer governs the stick.
    if mode == Some(StickMode::Analog) {
        let mut flag = |id| match read(id).as_deref() {
            Some([p, value @ 0..=1]) if *p == profile => Some(*value == 1),
            _ => None,
        };
        settings.side = flag(0xc4).map(|left| if left { StickSide::Left } else { StickSide::Right });
        settings.orientation =
            flag(0xc5).map(|rotated| if rotated { Orientation::Rotated } else { Orientation::Default });
    }
    settings
}

pub fn valid_profiles(active: u8, capacity: u8, slots: &[u8]) -> bool {
    (1..=4).contains(&capacity)
        && slots.contains(&active)
        && slots.iter().enumerate().all(|(i, n)| (1..=capacity).contains(n) && !slots[..i].contains(n))
}

/// On demand only. Read each stored slot directly, even when it is inactive.
pub fn stick_settings(
    active: u8,
    keymap: u8,
    capacity: u8,
    slots: &[u8],
    mut get: impl FnMut(Command) -> Option<Vec<u8>>,
) -> Option<Vec<StickSettings>> {
    if !valid_profiles(active, capacity, slots) || selection(commands::LIVE, &get(selected(commands::LIVE))?)? != keymap
    {
        return None;
    }
    let rows = slots.iter().map(|&n| read_stick(n, &mut get)).collect();
    matches_live(active, keymap, get).then_some(rows)
}

fn stick_mode(profile: u8, args: &[u8]) -> Option<StickMode> {
    match args {
        [p, mode] if *p == profile => match mode {
            0 => Some(StickMode::Analog),
            1 => Some(StickMode::FourWay),
            2 => Some(StickMode::EightWay),
            _ => None,
        },
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keymaps {
    pub active: u8,
    pub names: Vec<(u8, String)>,
    pub stick: StickSettings,
    /// Only a plain keyboard assignment on Standard. Never infer one from XInput.
    pub click: Option<Key>,
}

pub const CENTER: u8 = 0xdb;

/// Reject late replies from other keys/layers and records we could not reproduce exactly.
pub fn center_key(profile: u8, record: &[u8]) -> Option<Key> {
    let [p, CENTER, 0, 2, 2, 0, usage, padding @ ..] = record else { return None };
    let key = Key(u16::from(*usage));
    (*p == profile
        && matches!(record.len(), 7 | 10)
        && padding.iter().all(|&b| b == 0)
        && key.name().is_some()
        && !key.is_modifier())
    .then_some(key)
}

fn read_center(profile: u8, get: &mut impl FnMut(Command) -> Option<Vec<u8>>) -> Option<Key> {
    // Firmware 1.02 declares seven bytes for this GET. Backups have a ten-byte record.
    let mut read = |slot| {
        let bytes = get(commands::key_mapping(slot, CENTER, false))?;
        center_key(slot, &bytes)
    };
    let stored = read(profile)?;
    (read(commands::LIVE)? == stored).then_some(stored)
}

pub fn selected(profile: u8) -> Command {
    Command::new(2, 0xb6, 0x50, &[profile])
}

pub fn selection(profile: u8, args: &[u8]) -> Option<u8> {
    match args {
        [p, n @ 1..=8] if *p == profile => Some(*n),
        _ => None,
    }
}

/// Firmware 1.02 returns one byte for the editing context. Switching the live
/// keymap (B6) can leave this pointing at the last keymap edited in Synapse.
pub fn editing_keymap(mut get: impl FnMut(Command) -> Option<Vec<u8>>) -> Option<u8> {
    match get(Command::new(2, 0xb7, 1, &[0]))?.as_slice() {
        [k @ 1..=8] => Some(*k),
        _ => None,
    }
}

fn target_keymap(keymap: u8) -> Command {
    Command::new(2, 0x37, 1, &[keymap])
}

/// Recheck the hardware, even when the cached scan still matches the editor.
pub fn matches_live(profile: u8, keymap: u8, mut get: impl FnMut(Command) -> Option<Vec<u8>>) -> bool {
    get(commands::active_profile()).as_deref() == Some(&[profile])
        && get(selected(commands::LIVE)).and_then(|a| selection(commands::LIVE, &a)) == Some(keymap)
}

pub fn indicators(number: u8) -> Option<[bool; 3]> {
    let mask = *[1u8, 2, 4, 3, 5, 6, 7, 0].get(number.checked_sub(1)? as usize)?;
    Some([1, 2, 4].map(|bit| mask & bit != 0))
}

/// Fast read for an action on the input path. Only the slot numbers matter.
pub fn read_selection(profile: u8, mut get: impl FnMut(Command) -> Option<Vec<u8>>) -> Option<Keymaps> {
    let (active, slots) = selectors(profile, &mut get)?;
    let stick = read_stick(commands::LIVE, &mut get);
    Some(Keymaps { active, names: slots.into_iter().map(|n| (n, String::new())).collect(), stick, click: None })
}

fn selectors(profile: u8, mut get: impl FnMut(Command) -> Option<Vec<u8>>) -> Option<(u8, Vec<u8>)> {
    let active = selection(profile, &get(selected(profile))?)?;
    let list = get(Command::new(2, 0xb2, 0x50, &[profile]))?;
    if list.len() < 2 || list[0] != profile || !(1..=8).contains(&list[1]) {
        return None;
    }
    let slots = list.get(2..2 + usize::from(list[1]))?;
    if !slots.contains(&active) || slots.iter().enumerate().any(|(i, n)| !(1..=8).contains(n) || slots[..i].contains(n))
    {
        return None;
    }
    Some((active, slots.to_vec()))
}

/// GETs only. A late name must never be attached to a different slot. A missing name or
/// unknown stick setting does not invalidate the independently verified selector.
pub fn read(profile: u8, mut get: impl FnMut(Command) -> Option<Vec<u8>>) -> Option<Keymaps> {
    let (active, slots) = selectors(profile, &mut get)?;
    let mut names = Vec::new();
    for slot in slots {
        let name = get(Command::new(2, 0xb5, 0x50, &[profile, slot])).and_then(|bytes| {
            if !bytes.starts_with(&[profile, slot]) {
                return None;
            }
            let tail = bytes.get(20..)?;
            let name = std::str::from_utf8(tail.split(|&b| b == 0).next()?).ok()?.trim();
            (!name.chars().any(char::is_control)).then(|| name.to_owned())
        });
        names.push((slot, name.unwrap_or_default()));
    }
    // Report the live value without assuming how Synapse stores it across keymaps.
    let stick = read_stick(commands::LIVE, &mut get);
    let click = if matches!(stick.mode, Some(StickMode::FourWay | StickMode::EightWay))
        && editing_keymap(&mut get) == Some(active)
    {
        read_center(profile, &mut get).filter(|_| editing_keymap(&mut get) == Some(active))
    } else {
        None
    };
    Some(Keymaps { active, names, stick, click })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::razer::report::{REPORT_LEN, Reply, checksum};

    // Rebuild 90-byte reports from the observed size and payload on firmware 1.02.
    // These GETs request 0x50 bytes. The device declares only two in the reply.
    fn reply(id: u8, pair: [u8; 2]) -> Vec<u8> {
        let mut bytes = [0; REPORT_LEN];
        bytes[..8].copy_from_slice(&[2, 0x1f, 0, 0, 0, 2, 2, id]);
        bytes[8..10].copy_from_slice(&pair);
        bytes[88] = checksum(&bytes);
        Reply::parse(&bytes).unwrap().payload().unwrap().to_vec()
    }

    #[test]
    fn standard_center_key_is_separate_from_xinput_and_bound_to_the_editing_keymap() {
        let f9 = [1, CENTER, 0, 2, 2, 0, 0x42, 0, 0, 0];
        let key = Key::from_name("f9");
        assert_eq!(center_key(1, &f9), key);
        assert_eq!(center_key(1, &f9[..7]), key);
        for (i, value) in [(0, 4), (1, 0xda), (2, 1), (3, 0), (4, 1), (5, 1), (6, 0), (6, 0xe0), (9, 1)] {
            let mut other = f9;
            other[i] = value;
            assert_eq!(center_key(1, &other), None);
        }
        assert_eq!(center_key(1, &f9[..6]), None);
        for (start, end, expected) in [(1, 1, key), (2, 1, None), (1, 2, None)] {
            let mut context = start;
            let maps = read(1, |cmd| {
                assert!(cmd.is_read());
                Some(match cmd.id {
                    0xb6 => vec![1, 1],
                    0xb2 => vec![1, 1, 1],
                    0xb5 => return None,
                    0xb9 => vec![0, 2],
                    0xb7 => vec![context],
                    0x8d => {
                        assert_eq!(context, 1);
                        let slot = cmd.args[0];
                        assert_eq!(cmd.args, [slot, CENTER, 0]);
                        if slot == 0 {
                            context = end;
                        }
                        vec![slot, CENTER, 0, 2, 2, 0, 0x42]
                    }
                    _ => panic!(),
                })
            })
            .unwrap();
            assert_eq!(maps.click, expected);
        }
    }

    #[test]
    fn editing_context_is_a_single_keymap_number() {
        for value in [vec![], vec![0], vec![9], vec![1, 7]] {
            assert_eq!(editing_keymap(|_| Some(value.clone())), None);
        }
        for k in [2, 7, 8] {
            assert_eq!(
                editing_keymap(|cmd| {
                    assert_eq!(cmd, Command::new(2, 0xb7, 1, &[0]));
                    Some(vec![k])
                }),
                Some(k)
            );
        }
    }

    #[test]
    fn stored_analog_settings_are_independent_and_read_only() {
        let compare = |orientation, active, final_keymap| {
            let mut first = true;
            stick_settings(4, 1, 4, &[1, 4], |cmd| {
                assert!(cmd.is_read());
                match (cmd.class, cmd.id, cmd.args.as_slice()) {
                    (5, 0x84, _) => Some(vec![active]),
                    (2, 0xb6, [0]) => {
                        let k = if first { 1 } else { final_keymap };
                        first = false;
                        Some(reply(cmd.id, [0, k]))
                    }
                    (2, 0xb9 | 0xc4 | 0xc5, [1]) => Some(reply(cmd.id, [1, 0])),
                    (2, 0xb9, [4]) => Some(reply(cmd.id, [4, 0])),
                    (2, 0xc4, [4]) => Some(reply(cmd.id, [4, 1])),
                    (2, 0xc5, [4]) => Some(reply(cmd.id, [4, orientation])),
                    _ => panic!(),
                }
            })
        };
        for (value, expected) in [(1, Orientation::Rotated), (0, Orientation::Default)] {
            let rows = compare(value, 4, 1).unwrap();
            assert_eq!(rows[0].profile, 1);
            assert_eq!(rows[0].side, Some(StickSide::Right));
            assert_eq!(rows[0].orientation, Some(Orientation::Default));
            assert_eq!(rows[1].profile, 4);
            assert_eq!(rows[1].side, Some(StickSide::Left));
            assert_eq!(rows[1].orientation, Some(expected));
        }
        assert!(compare(0, 1, 1).is_none());
        assert!(compare(0, 4, 2).is_none());
        for slots in [&[1, 1][..], &[1, 5], &[2, 4]] {
            assert!(stick_settings(1, 1, 4, slots, |_| panic!()).is_none());
        }
        assert!(stick_settings(1, 1, 2, &[1, 3], |_| panic!()).is_none());
        assert!(stick_settings(1, 1, 5, &[1, 5], |_| panic!()).is_none());
    }

    #[test]
    fn unknown_and_directional_settings_do_not_guess_a_side() {
        for invalid in [None, Some(vec![4]), Some(vec![1, 0]), Some(vec![4, 2]), Some(vec![4, 0, 0])] {
            let row = read_stick(4, &mut |cmd| match cmd.id {
                0xb9 => Some(vec![4, 0]),
                0xc4 | 0xc5 => invalid.clone(),
                _ => panic!(),
            });
            assert_eq!(row.mode, Some(StickMode::Analog));
            assert_eq!((row.side, row.orientation), (None, None));
        }
        for mode in [1, 2, 3] {
            let row = read_stick(4, &mut |cmd| {
                assert_eq!(cmd.id, 0xb9);
                Some(vec![4, mode])
            });
            assert_eq!((row.side, row.orientation), (None, None));
        }
    }

    #[test]
    fn binding_checks_the_live_mode_without_reading_names_or_keys() {
        let maps = read_selection(1, |cmd| {
            assert!(cmd.is_read());
            Some(match (cmd.id, cmd.args.as_slice()) {
                (0xb6, [1]) => vec![1, 2],
                (0xb2, [1]) => vec![1, 2, 2, 4],
                (0xb9 | 0xc5, [0]) => vec![0, 0],
                (0xc4, [0]) => vec![0, 1],
                _ => panic!(),
            })
        })
        .unwrap();
        assert_eq!(maps.active, 2);
        assert_eq!(maps.names, [(2, String::new()), (4, String::new())]);
        assert_eq!(maps.stick.side, Some(StickSide::Left));
        assert_eq!(maps.stick.orientation, Some(Orientation::Default));
        assert!(read_selection(1, |_| Some(vec![1, 0])).is_none());
    }

    #[test]
    fn physical_selector_updates_live_and_active_slot_together() {
        for n in [1, 2, 4, 5, 1, 8] {
            let live = selection(0, &reply(0xb6, [0, n])).unwrap();
            let maps = read(1, |cmd| {
                assert!(cmd.is_read());
                assert_eq!(cmd.size, 0x50);
                match (cmd.id, cmd.args.as_slice()) {
                    (0xb6, [1]) => Some(reply(0xb6, [1, n])),
                    (0xb2, [1]) => Some(vec![1, 8, 1, 2, 3, 4, 5, 6, 7, 8]),
                    (0xb5, _) => None,
                    (0xb9 | 0xc4 | 0xc5, [0]) => Some(reply(cmd.id, [0, 0])),
                    _ => panic!(),
                }
            })
            .unwrap();
            assert_eq!(maps.active, live);
            assert_eq!(maps.stick.mode, Some(StickMode::Analog));
            assert_eq!(maps.stick.side, Some(StickSide::Right));
            assert_eq!(maps.stick.orientation, Some(Orientation::Default));
        }
        assert_eq!(stick_mode(0, &reply(0xb9, [0, 2])), Some(StickMode::EightWay));
    }

    #[test]
    fn eight_keymaps_including_all_lights_off() {
        let maps = read(1, |cmd| {
            assert!(cmd.is_read());
            assert_eq!(cmd.class, 2);
            let mut a = vec![0; 27];
            match cmd.id {
                0xb6 => return Some(vec![1, 8]),
                0xb2 => a[..10].copy_from_slice(&[1, 8, 1, 2, 3, 4, 5, 6, 7, 8]),
                0xb5 => {
                    a[..2].copy_from_slice(&cmd.args);
                    if cmd.args[1] == 5 {
                        a[1] = 4;
                    }
                    a[20..27].copy_from_slice(b"Default");
                }
                0xb9 | 0xc4 | 0xc5 => return Some(vec![0, 0]),
                _ => panic!(),
            }
            Some(a)
        })
        .unwrap();
        assert_eq!(maps.active, 8);
        assert_eq!(maps.names[4], (5, String::new()));
        assert_eq!(maps.names[7], (8, "Default".into()));
        assert_eq!(maps.stick.mode, Some(StickMode::Analog));
        assert_eq!(indicators(4), Some([true, true, false]));
        assert_eq!(indicators(5), Some([true, false, true]));
        assert_eq!(indicators(8), Some([false; 3]));
        assert_eq!((1..=8).filter_map(indicators).collect::<std::collections::BTreeSet<_>>().len(), 8);
    }

    #[test]
    fn a_changed_profile_or_live_keymap_stops_the_save() {
        let current = |active, selected: &[u8]| {
            matches_live(1, 8, |cmd| {
                assert!(cmd.is_read());
                match (cmd.class, cmd.id) {
                    (5, 0x84) => Some(vec![active]),
                    (2, 0xb6) if cmd.args == [0] => Some(selected.to_vec()),
                    _ => panic!(),
                }
            })
        };
        assert!(current(1, &[0, 8]));
        assert!(!current(2, &[0, 8]));
        assert!(!current(1, &[0, 1]));
        assert!(!current(1, &[1, 8]));
        assert!(!current(1, &[0]));
        assert!(!matches_live(1, 8, |_| None));
    }

    #[test]
    fn stick_modes_require_a_complete_reply_for_this_profile() {
        assert_eq!(stick_mode(1, &[1, 1]), Some(StickMode::FourWay));
        assert_eq!(stick_mode(1, &[1, 2]), Some(StickMode::EightWay));
        assert_eq!(stick_mode(1, &[1]), None);
        assert_eq!(stick_mode(1, &[4, 0]), None);
        assert_eq!(stick_mode(1, &[1, 3]), None);
    }

    #[test]
    fn refuses_stale_or_invalid_selectors_and_duplicate_slots() {
        assert_eq!(selection(1, &[2, 4]), None);
        assert_eq!(selection(1, &[1, 9]), None);
        assert_eq!(selection(0, &[0, 0]), None);
        assert_eq!(selection(0, &[0, 4]), Some(4));
        for list in [[1, 2, 4, 4], [2, 2, 1, 4], [1, 2, 1, 2], [1, 9, 4, 5]] {
            assert!(
                read(1, |cmd| {
                    let mut a = vec![0; 27];
                    match cmd.id {
                        0xb6 => return Some(vec![1, 4]),
                        0xb2 => a[..4].copy_from_slice(&list),
                        _ => panic!(),
                    }
                    Some(a)
                })
                .is_none()
            );
        }
    }
}
