//! Tartarus V2 Pro firmware 1.02, observed with the physical keymap button.
//! Profile 0 addresses the live copy. The three LEDs encode the keymap, not the profile.
use super::report::{Command, commands};

/// Observed in Synapse and on firmware 1.02. This does not describe the center button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StickMode {
    Analog,
    FourWay,
    EightWay,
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
    pub stick: Option<StickMode>,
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

/// Recheck the hardware, even when the cached scan still matches the editor.
pub fn matches_live(profile: u8, keymap: u8, mut get: impl FnMut(Command) -> Option<Vec<u8>>) -> bool {
    get(commands::active_profile()).as_deref() == Some(&[profile])
        && get(selected(commands::LIVE)).and_then(|a| selection(commands::LIVE, &a)) == Some(keymap)
}

pub fn indicators(number: u8) -> Option<[bool; 3]> {
    let mask = *[1u8, 2, 4, 3, 5, 6, 7, 0].get(number.checked_sub(1)? as usize)?;
    Some([1, 2, 4].map(|bit| mask & bit != 0))
}

/// GETs only. A late name must never be attached to a different slot. A missing name or
/// unknown stick setting does not invalidate the independently verified selector.
pub fn read(profile: u8, mut get: impl FnMut(Command) -> Option<Vec<u8>>) -> Option<Keymaps> {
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
    let mut names = Vec::new();
    for &slot in slots {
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
    let stick = get(Command::new(2, 0xb9, 0x50, &[commands::LIVE])).and_then(|a| stick_mode(commands::LIVE, &a));
    Some(Keymaps { active, names, stick })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::razer::report::{REPORT_LEN, Reply, checksum};

    // Rebuild 90-byte reports from the observed size and payload on firmware 1.02.
    // Both GETs request 0x50 bytes. The device declares only two in the reply.
    fn reply(id: u8, pair: [u8; 2]) -> Vec<u8> {
        let mut bytes = [0; REPORT_LEN];
        bytes[..8].copy_from_slice(&[2, 0x1f, 0, 0, 0, 2, 2, id]);
        bytes[8..10].copy_from_slice(&pair);
        bytes[88] = checksum(&bytes);
        Reply::parse(&bytes).unwrap().payload().unwrap().to_vec()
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
                    (0xb9, [0]) => Some(reply(0xb9, [0, 0])),
                    _ => panic!(),
                }
            })
            .unwrap();
            assert_eq!(maps.active, live);
            assert_eq!(maps.stick, Some(StickMode::Analog));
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
                0xb9 => return Some(vec![0, 0]),
                _ => panic!(),
            }
            Some(a)
        })
        .unwrap();
        assert_eq!(maps.active, 8);
        assert_eq!(maps.names[4], (5, String::new()));
        assert_eq!(maps.names[7], (8, "Default".into()));
        assert_eq!(maps.stick, Some(StickMode::Analog));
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
