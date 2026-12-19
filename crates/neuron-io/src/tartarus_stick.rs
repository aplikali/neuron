//! Explicit native stick edits. Use one handle for identity, backup, write and verification.
use crate::{config::Config, onboard, razer::RazerControl, units};
use hidapi::HidApi;
use neuron_devices::razer::{
    self,
    report::{Command, commands, decode},
    tartarus::{self, StickChange, StickMode},
};
use serde_json::json;

const STALE: &str = "Le pavé ou ses réglages ont changé. Actualise avec ⌘R.";

pub(super) fn open(api: &HidApi, device: &str, unit: &str) -> Result<(RazerControl, u8, Vec<u8>), String> {
    let Some(("1532:02eb", Some(port))) = units::split_address(device) else { return Err(STALE.into()) };
    let (control, firmware) =
        RazerControl::open(api, razer::VENDOR_ID, razer::pid::TARTARUS_V2_PRO, Some(port)).map_err(onboard::text)?;
    let serial = decode::serial(&control.call(&commands::serial(), 0).map_err(onboard::text)?);
    if firmware != Some((1, 2)) || units::razer_unit(&serial).as_deref() != Some(unit) {
        return Err(STALE.into());
    }
    let (capacity, slots, active) = onboard::read_profiles(&control).map_err(onboard::text)?;
    if capacity != 4 || !tartarus::valid_profiles(active, capacity, &slots) {
        return Err(STALE.into());
    }
    Ok((control, active, slots))
}

/// Recheck the target before resolving relative or local commands. Reading every
/// key and actuation point here would delay even a local rotation by a full scan.
pub(crate) fn current(api: &HidApi, device: &str, unit: &str) -> Result<(u8, Vec<u8>, tartarus::Keymaps), String> {
    let (control, active, slots) = open(api, device, unit)?;
    let mut get = |cmd| Some(control.call(&cmd, 0).ok()?.payload()?.to_vec());
    let maps = tartarus::read_selection(active, &mut get).ok_or(STALE)?;
    if !tartarus::matches_live(active, maps.active, get) {
        return Err(STALE.into());
    }
    Ok((active, slots, maps))
}

pub(crate) fn save(api: &HidApi, device: &str, unit: &str, change: StickChange, config: &Config) -> Result<(), String> {
    let (control, active, _) = open(api, device, unit)?;
    if active != change.profile {
        return Err(STALE.into());
    }
    save_checked(
        config,
        change,
        |cmd| Some(control.call(&cmd, 0).ok()?.payload()?.to_vec()),
        |key, shift| {
            let record =
                onboard::read_record_on(&control, onboard::Keymap::Keys, active, key, shift).map_err(onboard::text)?;
            let points = onboard::analog_points(&control, &record).map_err(onboard::text)?;
            Ok((record, points))
        },
    )
}

fn save_checked(
    config: &Config,
    change: StickChange,
    mut exchange: impl FnMut(Command) -> Option<Vec<u8>>,
    mut read_key: impl FnMut(u8, bool) -> Result<(onboard::Record, Option<[u8; 2]>), String>,
) -> Result<(), String> {
    let active = change.profile;
    let maps = tartarus::read(active, &mut exchange).ok_or(STALE)?;
    if !change.matches(active, &maps) || !tartarus::matches_live(active, change.keymap, &mut exchange) {
        return Err(STALE.into());
    }
    let name = format!("tartarus-profile-{active}-keymap-{}-stick", change.keymap);
    let mode = match maps.stick.mode.ok_or(STALE)? {
        StickMode::Analog => "analog",
        StickMode::FourWay => "4-way",
        StickMode::EightWay => "8-way",
    };
    let mut backup = json!({
        "device": "1532:02eb", "firmware": "1.02", "profile": active, "keymap": change.keymap,
        "mode": mode, "side": maps.stick.side.map(|v| format!("{v:?}")),
        "orientation": maps.stick.orientation.map(|v| format!("{v:?}")),
    });
    // 02/92 can return the previous keymap's actuation points until 02/37.
    // Preserve the old selector separately before correcting a stale context.
    let context = tartarus::editing_keymap(&mut exchange).ok_or(STALE)?;
    if context != change.keymap {
        let mut original = backup.clone();
        original["editing_keymap"] = context.into();
        config
            .save_backup(&format!("{name}-context"), &original.to_string())
            .map_err(|e| format!("Sauvegarde impossible. {e}"))?;
        change.prepare(&maps, context, &mut exchange)?;
    }
    let (_, model) = neuron_devices::models::builtin().into_iter().find(|(id, _)| id.0 == "1532:02eb").ok_or(STALE)?;
    let mut keys = std::collections::BTreeSet::from([tartarus::CENTER]); // Center record, absent from the editable keys.
    keys.extend(model.inputs.iter().filter_map(|input| input.button));
    let mut records = Vec::new();
    for shift in [false, true] {
        for &key in &keys {
            let (record, points) = read_key(key, shift)?;
            if let tartarus::StickAction::Click { from, .. } = change.edit
                && key == tartarus::CENTER
                && !shift
                && (points.is_some() || tartarus::center_key(active, &record) != Some(from))
            {
                return Err(STALE.into());
            }
            records.push(json!({"record": record, "analog_points": points}));
        }
    }
    if !tartarus::matches_live(active, change.keymap, &mut exchange)
        || tartarus::editing_keymap(&mut exchange) != Some(change.keymap)
    {
        return Err(STALE.into());
    }
    backup["keys"] = records.into();
    config.save_backup(&name, &backup.to_string()).map_err(|e| format!("Sauvegarde impossible. {e}"))?;
    // The device thread stays occupied throughout. No resend on timeout, even for the context.
    if context == change.keymap {
        change.prepare(&maps, context, &mut exchange)?;
    }
    change.apply(&maps, exchange).map_err(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use neuron_devices::razer::tartarus::{Orientation, StickAction, StickMode, StickSettings, StickSide};
    use std::{cell::Cell, fs};

    #[test]
    fn both_layers_are_backed_up_before_any_write_and_failures_stop_the_edit() {
        let change = StickChange {
            profile: 1,
            keymap: 2,
            before: StickSettings {
                profile: 0,
                mode: Some(StickMode::Analog),
                side: Some(StickSide::Right),
                orientation: Some(Orientation::Default),
            },
            edit: StickAction::Orientation(Orientation::Rotated),
        };
        for fault in ["none", "key", "selector", "context", "disk"] {
            let dir = tempfile::tempdir().unwrap();
            let backups = dir.path().join("backups");
            if fault == "disk" {
                fs::write(&backups, b"not a directory").unwrap();
            }
            let keymap = Cell::new(2);
            let editing = Cell::new(2);
            let mut writes = Vec::new();
            let result = save_checked(
                &Config::new(dir.path()),
                change,
                |cmd| {
                    if !cmd.is_read() {
                        if writes.is_empty() {
                            let path = fs::read_dir(&backups).unwrap().next().unwrap().unwrap().path();
                            let backup: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
                            assert_eq!(backup["profile"], 1);
                            assert_eq!(backup["keymap"], 2);
                            assert_eq!(backup["orientation"], "Default");
                            assert_eq!(backup["side"], "Right");
                            let records = backup["keys"].as_array().unwrap();
                            assert_eq!(records.len(), 62);
                            for layer in [0, 1] {
                                assert!(records.iter().any(|r| r["record"][1] == 0xdb && r["record"][2] == layer));
                                assert!(
                                    records
                                        .iter()
                                        .any(|r| r["analog_points"] == json!([11, 9]) && r["record"][2] == layer)
                                );
                            }
                        }
                        writes.push(cmd.id);
                        return Some(vec![]);
                    }
                    let p = cmd.args.first().copied().unwrap_or_default();
                    Some(match (cmd.class, cmd.id) {
                        (5, 0x84) => vec![1],
                        (2, 0xb6) => vec![p, keymap.get()],
                        (2, 0xb7) => vec![editing.get()],
                        (2, 0xb2) => vec![p, 2, 1, 2],
                        (2, 0xb5) => return None,
                        (2, 0xb9 | 0xc4) => vec![p, 0],
                        (2, 0xc5) => vec![p, u8::from(writes.len() == 2)],
                        _ => panic!("unexpected request"),
                    })
                },
                |key, shift| {
                    if shift && fault == "key" {
                        return Err("unavailable".into());
                    }
                    if shift && fault == "context" {
                        editing.set(1);
                    }
                    if shift && fault == "selector" {
                        keymap.set(3);
                    }
                    let mut record = onboard::Record::default();
                    record[..3].copy_from_slice(&[1, key, u8::from(shift)]);
                    Ok((record, (key != 0xdb).then_some([11, 9])))
                },
            );
            if fault == "none" {
                result.unwrap();
                assert_eq!(writes, [0x37, 0x45]);
            } else {
                assert!(result.is_err() && writes.is_empty(), "{fault}");
                assert!(!backups.is_dir());
            }
        }
    }
    #[test]
    fn stale_context_is_backed_up_before_targeting_and_keys_are_read_only_afterwards() {
        let change = StickChange {
            profile: 1,
            keymap: 7,
            before: StickSettings {
                profile: 0,
                mode: Some(StickMode::Analog),
                side: Some(StickSide::Right),
                orientation: Some(Orientation::Default),
            },
            edit: StickAction::Mode(StickMode::FourWay),
        };
        for fault in ["none", "disk", "key", "selector"] {
            let dir = tempfile::tempdir().unwrap();
            let backups = dir.path().join("backups");
            if fault == "disk" {
                fs::write(&backups, b"not a directory").unwrap();
            }
            let context = Cell::new(2);
            let mut writes = vec![];
            let result = save_checked(
                &Config::new(dir.path()),
                change,
                |cmd| {
                    if !cmd.is_read() {
                        let saved: Vec<serde_json::Value> = fs::read_dir(&backups)
                            .unwrap()
                            .map(|f| serde_json::from_slice(&fs::read(f.unwrap().path()).unwrap()).unwrap())
                            .collect();
                        assert!(saved.iter().any(|b| b["editing_keymap"] == 2
                            && b["keymap"] == 7
                            && b["mode"] == "analog"
                            && b.get("keys").is_none()));
                        match cmd.id {
                            0x37 => {
                                assert_eq!(saved.len(), 1);
                                assert_eq!(cmd.args, [7]);
                                if fault != "selector" {
                                    context.set(7);
                                }
                            }
                            0x39 => {
                                assert_eq!(cmd.args, [1, 1]);
                                assert_eq!(context.get(), 7);
                                assert!(saved.iter().any(|b| b["keys"].as_array().is_some_and(|keys| keys.len()
                                    == 62
                                    && keys[0]["analog_points"] == json!([127, 121]))));
                            }
                            _ => panic!("unexpected write"),
                        }
                        writes.push(cmd.id);
                        return Some(vec![]);
                    }
                    let p = cmd.args.first().copied().unwrap_or_default();
                    Some(match (cmd.class, cmd.id) {
                        (5, 0x84) => vec![1],
                        (2, 0xb6) => vec![p, 7],
                        (2, 0xb7) => vec![context.get()],
                        (2, 0xb2) => vec![p, 2, 2, 7],
                        (2, 0xb5) => return None,
                        (2, 0xb9) => vec![p, u8::from(writes.contains(&0x39) || (p == 1 && context.get() == 2))],
                        (2, 0xc4 | 0xc5) => vec![p, 0],
                        _ => panic!("unexpected request"),
                    })
                },
                |_, _| {
                    assert_eq!(context.get(), 7);
                    if fault == "key" {
                        return Err("unavailable".into());
                    }
                    Ok((onboard::Record::default(), Some([127, 121])))
                },
            );
            assert_eq!(result.is_ok(), fault == "none");
            match fault {
                "none" => assert_eq!(writes, [0x37, 0x39]),
                "disk" => assert!(writes.is_empty()),
                _ => assert_eq!(writes, [0x37]),
            }
        }
    }
}
