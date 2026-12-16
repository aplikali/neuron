//! One explicit keypad setting at a time. See the Synapse observations in docs/layers.md.
//! No transport here. In particular, never infer a second destination from Synapse's hybrid slot.
use std::fmt;

use super::{Keymaps, Orientation, StickMode, StickSettings, StickSide};
use crate::razer::report::{Command, commands};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StickAction {
    Side(StickSide),
    Orientation(Orientation),
    Keymap(u8),
    Mode(StickMode),
}

/// Display-only preview. The checked transaction below owns the underlying requests.
#[derive(Debug, PartialEq, Eq)]
pub struct AnalogPreview([Command; 2]);

impl fmt::Display for AnalogPreview {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, cmd) in self.0.iter().enumerate() {
            if i != 0 {
                writeln!(f)?;
            }
            write!(f, "  {:02X}/{:02X} size {:02X} {:02X?}", cmd.class, cmd.id, cmd.size, cmd.args)?;
        }
        Ok(())
    }
}

impl StickAction {
    /// Compare a live scan with the active slot's readings. The stored GETs take only
    /// a profile number. Matching values cannot establish which keymap they describe.
    pub fn preview(
        self,
        active: u8,
        maps: &Keymaps,
        stored: &[StickSettings],
    ) -> Result<Option<AnalogPreview>, &'static str> {
        let mut rows = stored.iter().filter(|row| row.profile == active);
        let expected = StickSettings { profile: active, ..maps.stick };
        if rows.next() != Some(&expected) || rows.next().is_some() {
            return Err("Missing, ambiguous or different stored settings for the active profile");
        }
        self.plan(active, maps)
    }

    fn plan(self, active: u8, maps: &Keymaps) -> Result<Option<AnalogPreview>, &'static str> {
        if !(1..=4).contains(&active)
            || !(1..=8).contains(&maps.active)
            || !maps.names.iter().any(|(n, _)| *n == maps.active)
        {
            return Err("Unknown profile or keymap");
        }
        let StickSettings {
            profile: commands::LIVE,
            mode: Some(StickMode::Analog),
            side: Some(side),
            orientation: Some(orientation),
        } = maps.stick
        else {
            return Err("Both live analog settings are required");
        };
        if matches!(self, Self::Keymap(_) | Self::Mode(_)) {
            return Err("Only analog settings have a pair preview");
        }
        // USBPcap, Synapse 4, interface 3. 02/37 precedes each individual edit. 02/36
        // also appeared during *selection* and 02/38 during mode changes. Omit both.
        let (id, value) = match self {
            Self::Side(new) if new != side => (0x44, u8::from(new == StickSide::Left)),
            Self::Orientation(new) if new != orientation => (0x45, u8::from(new == Orientation::Rotated)),
            _ => return Ok(None),
        };
        Ok(Some(AnalogPreview([Command::new(2, 0x37, 1, &[maps.active]), Command::new(2, id, 2, &[active, value])])))
    }
}

/// The exact live reading the user confirmed, including the field that must stay unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StickChange {
    pub profile: u8,
    pub keymap: u8,
    pub before: StickSettings,
    pub edit: StickAction,
}

fn complete(stick: StickSettings) -> bool {
    match stick.mode {
        Some(StickMode::Analog) => stick.side.is_some() && stick.orientation.is_some(),
        Some(_) => stick.side.is_none() && stick.orientation.is_none(),
        None => false,
    }
}

impl StickChange {
    pub fn matches(&self, active: u8, maps: &Keymaps) -> bool {
        self.profile == active
            && self.keymap == maps.active
            && self.before == maps.stick
            && (1..=4).contains(&active)
            && (1..=8).contains(&self.keymap)
            && maps.names.iter().any(|(k, _)| *k == self.keymap)
            && self.before.profile == commands::LIVE
            && complete(self.before)
            && match self.edit {
                StickAction::Keymap(k) => {
                    k != self.keymap && (1..=8).contains(&k) && maps.names.iter().any(|(n, _)| *n == k)
                }
                // The only observed input-mode destination was the hybrid slot.
                StickAction::Mode(m) => active == 1 && self.before.mode != Some(m),
                _ => self.edit.plan(active, maps).is_ok_and(|pair| pair.is_some()),
            }
    }

    /// For display only. A different keymap has no known settings until read back.
    pub fn after(&self) -> StickSettings {
        match self.edit {
            StickAction::Keymap(_) => StickSettings::default(),
            StickAction::Mode(mode) => StickSettings { mode: Some(mode), ..Default::default() },
            StickAction::Side(side) => StickSettings { side: Some(side), ..self.before },
            StickAction::Orientation(orientation) => StickSettings { orientation: Some(orientation), ..self.before },
        }
    }

    /// Re-read both selectors around the settings. Stored stick GETs do not echo the keymap.
    fn checked(&self, keymap: u8, mut get: impl FnMut(Command) -> Option<Vec<u8>>) -> Option<StickSettings> {
        let p = self.profile;
        if !super::matches_live(p, keymap, &mut get) {
            return None;
        }
        let live = super::read_stick(commands::LIVE, &mut get);
        (complete(live)
            && super::read_stick(p, &mut get) == StickSettings { profile: p, ..live }
            && super::selection(p, &get(super::selected(p))?) == Some(keymap)
            && super::matches_live(p, keymap, get))
        .then_some(live)
    }

    /// Never mirror the Synapse hybrid slot or retry a SET, even on timeout.
    pub fn apply(
        &self,
        maps: &Keymaps,
        mut exchange: impl FnMut(Command) -> Option<Vec<u8>>,
    ) -> Result<(), &'static str> {
        const STALE: &str = "Le profil, la disposition ou le stick a changé. Actualise le pavé avec ⌘R.";
        const UNCERTAIN: &str = "Modification non confirmée. Vérifie la disposition et le mode du stick avec ⌘R.";
        if !self.matches(self.profile, maps) || self.checked(self.keymap, &mut exchange) != Some(self.before) {
            return Err(STALE);
        }
        let select = |k| Command::new(2, 0x36, 2, &[self.profile, k]);
        let mut prepare = |cmd| {
            let ack = exchange(cmd).is_some();
            if self.checked(self.keymap, &mut exchange) != Some(self.before) || !ack {
                return Err(UNCERTAIN);
            }
            Ok(())
        };
        let (keymap, command) = match self.edit {
            StickAction::Keymap(k) => (k, select(k)),
            StickAction::Mode(mode) => {
                // Only change the active slot. Synapse also sent a flag (38) with
                // no slot number and reselected two keymaps. Neither is requested here.
                let value = match mode {
                    StickMode::Analog => 0,
                    StickMode::FourWay => 1,
                    StickMode::EightWay => 2,
                };
                (self.keymap, Command::new(2, 0x39, 2, &[self.profile, value]))
            }
            _ => {
                let AnalogPreview([context, setting]) = self.edit.plan(self.profile, maps)?.ok_or(STALE)?;
                prepare(context)?;
                (self.keymap, setting)
            }
        };
        let acknowledged = exchange(command).is_some();
        let actual = self.checked(keymap, exchange).ok_or(UNCERTAIN)?;
        let verified = match self.edit {
            StickAction::Keymap(_) => true, // A newly selected keymap can have different settings.
            StickAction::Mode(mode) => actual.mode == Some(mode),
            _ => actual == self.after(),
        };
        if !acknowledged || !verified {
            return Err(UNCERTAIN);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::razer::report::TRANSACTION_ID;

    fn analog() -> Keymaps {
        Keymaps {
            active: 2,
            names: vec![(1, String::new()), (2, String::new())],
            stick: StickSettings {
                profile: 0,
                mode: Some(StickMode::Analog),
                side: Some(StickSide::Right),
                orientation: Some(Orientation::Default),
            },
        }
    }

    #[test]
    fn one_target_and_one_submission_for_each_observed_selector_change() {
        use StickAction::{Keymap, Mode};
        use StickMode::{Analog, EightWay, FourWay};
        // Firmware 1.02, slot 1. Reconstruct the observed GET payloads around
        // each SET and exercise failures independently of the USB transport.
        for (k, from, edit, id, value) in [
            (2, 0, Keymap(3), 0x36, 3),
            (3, 0, Keymap(2), 0x36, 2),
            (2, 0, Mode(FourWay), 0x39, 1),
            (2, 1, Mode(EightWay), 0x39, 2),
            (2, 2, Mode(Analog), 0x39, 0),
        ] {
            let mut maps = analog();
            maps.names.push((3, String::new()));
            maps.active = k;
            if from != 0 {
                maps.stick =
                    StickSettings { mode: Some(if from == 1 { FourWay } else { EightWay }), ..Default::default() };
            }
            let change = StickChange { profile: 1, keymap: k, before: maps.stick, edit };
            for fault in ["none", "stale", "timeout", "wrong profile", "old live", "old stored", "missing"] {
                let mut writes = vec![];
                let mut verified = false;
                let result = change.apply(&maps, |cmd| {
                    if !cmd.is_read() {
                        writes.push(cmd);
                        return (fault != "timeout").then(Vec::new);
                    }
                    let sent = !writes.is_empty();
                    if cmd == commands::active_profile() {
                        return Some(vec![if sent && fault == "wrong profile" { 2 } else { 1 }]);
                    }
                    let p = cmd.args[0];
                    assert!(p <= 1);
                    let updated = sent && !matches!((fault, p), ("old live", 0) | ("old stored", 1));
                    let byte = match cmd.id {
                        0xb6 if !sent && fault == "stale" => 8,
                        0xb6 if updated && id == 0x36 => value,
                        0xb6 => k,
                        0xb9 if sent && fault == "missing" => return None,
                        0xb9 if updated && id == 0x39 => value,
                        0xb9 => from,
                        0xc4 | 0xc5 => 0,
                        _ => panic!("unexpected GET"),
                    };
                    verified |= sent;
                    Some(vec![p, byte])
                });
                assert_eq!(result.is_ok(), fault == "none", "{edit:?} {fault}");
                if fault == "stale" {
                    assert!(writes.is_empty());
                } else {
                    assert_eq!(writes, [Command::new(2, id, 2, &[1, value])]);
                    assert!(verified || fault == "wrong profile");
                }
            }
        }
    }

    #[test]
    fn refuse_absent_or_unchanged_choices_and_unknown_mode_destinations() {
        let maps = analog();
        for (profile, edit) in [
            (1, StickAction::Keymap(0)),
            (1, StickAction::Keymap(2)),
            (1, StickAction::Keymap(3)),
            (1, StickAction::Mode(StickMode::Analog)),
            (4, StickAction::Mode(StickMode::EightWay)),
        ] {
            let change = StickChange { profile, keymap: maps.active, before: maps.stick, edit };
            assert!(change.apply(&maps, |_| panic!("unexpected request")).is_err());
        }
    }

    #[test]
    fn guarded_edit_checks_both_readings_and_never_resends() {
        for (edit, id) in
            [(StickAction::Side(StickSide::Left), 0x44), (StickAction::Orientation(Orientation::Rotated), 0x45)]
        {
            let maps = analog();
            let change = StickChange { profile: 1, keymap: 2, before: maps.stick, edit };
            for (fault, count) in [
                ("ok", 2),
                ("stored mismatch", 0),
                ("profile change", 0),
                ("context timeout", 1),
                ("selector moved", 1),
                ("mode changed", 1),
                ("write timeout", 2),
                ("live unchanged", 2),
                ("stored unchanged", 2),
                ("other field changed", 2),
                ("selector moved after write", 2),
            ] {
                let mut writes = vec![];
                let mut checked_after = false;
                let result = change.apply(&maps, |cmd| {
                    let n = writes.len();
                    if !cmd.is_read() {
                        writes.push(cmd);
                        return if matches!((n, fault), (0, "context timeout") | (1, "write timeout")) {
                            None
                        } else {
                            Some(vec![])
                        };
                    }
                    if n == 2 {
                        checked_after = true
                    }
                    if cmd == commands::active_profile() {
                        return Some(vec![if fault == "profile change" { 4 } else { 1 }]);
                    }
                    let p = cmd.args[0];
                    let value = match cmd.id {
                        0xb6 if (n == 1 && fault == "selector moved")
                            || (n == 2 && fault == "selector moved after write") =>
                        {
                            3
                        }
                        0xb6 => 2,
                        0xb9 => u8::from(n == 1 && fault == "mode changed"),
                        0xc4 | 0xc5 if n == 0 => u8::from(fault == "stored mismatch" && p == 1),
                        0xc4 | 0xc5 if n == 1 => 0,
                        0xc4 | 0xc5 if cmd.id == (id | 0x80) => {
                            u8::from(!matches!((fault, p), ("live unchanged", 0) | ("stored unchanged", 1)))
                        }
                        0xc4 | 0xc5 => u8::from(fault == "other field changed"),
                        _ => panic!("unexpected GET"),
                    };
                    Some(vec![p, value])
                });
                assert_eq!(result.is_ok(), fault == "ok", "{fault}");
                assert_eq!(writes.len(), count, "{fault}");
                if count > 0 {
                    assert_eq!(writes[0], Command::new(2, 0x37, 1, &[2]))
                }
                if count == 2 {
                    assert_eq!(writes[1], Command::new(2, id, 2, &[1, 1]));
                    assert!(checked_after);
                }
            }
        }
    }

    #[test]
    fn analog_preview_matches_individual_synapse_edits_without_mirroring() {
        // Observed sizes and payloads, not raw reports. The first pair in each capture
        // addressed the hybrid copy (1), the other pair the saved copy (4).
        let mut maps = analog();
        let rows = |maps: &Keymaps| [1, 4].map(|profile| StickSettings { profile, ..maps.stick });
        let check = |maps: &Keymaps, edit: StickAction, id, value| {
            for active in [1, 4] {
                let AnalogPreview([select, setting]) = edit.preview(active, maps, &rows(maps)).unwrap().unwrap();
                assert_eq!(&select.to_report(TRANSACTION_ID)[5..9], &[1, 2, 0x37, maps.active]);
                assert_eq!(&setting.to_report(TRANSACTION_ID)[5..10], &[2, 2, id, active, value]);
            }
        };
        for n in [1, 2] {
            maps.active = n;
            check(&maps, StickAction::Orientation(Orientation::Rotated), 0x45, 1);
            maps.stick.orientation = Some(Orientation::Rotated);
            check(&maps, StickAction::Orientation(Orientation::Default), 0x45, 0);
            maps.stick.orientation = Some(Orientation::Default);
        }
        check(&maps, StickAction::Side(StickSide::Left), 0x44, 1);
        maps.stick.side = Some(StickSide::Left);
        check(&maps, StickAction::Side(StickSide::Right), 0x44, 0);
    }

    #[test]
    fn preview_shows_only_the_selected_destination() {
        let maps = analog();
        let rows = [1, 4].map(|profile| StickSettings { profile, ..maps.stick });
        let preview = StickAction::Side(StickSide::Left).preview(4, &maps, &rows).unwrap().unwrap();
        assert_eq!(preview.to_string(), "  02/37 size 01 [02]\n  02/44 size 02 [04, 01]");
    }

    #[test]
    fn analog_preview_skips_unchanged_values_and_refuses_uncertain_targets() {
        let maps = analog();
        let row = StickSettings { profile: 4, ..maps.stick };
        let edit = StickAction::Side(StickSide::Left);
        assert_eq!(StickAction::Side(StickSide::Right).preview(4, &maps, &[row]), Ok(None));
        assert_eq!(StickAction::Orientation(Orientation::Default).preview(4, &maps, &[row]), Ok(None));
        assert!(edit.preview(4, &maps, &[]).is_err());
        assert!(edit.preview(4, &maps, &[row, row]).is_err());
        assert!(edit.preview(1, &maps, &[row]).is_err());
        assert!(edit.preview(4, &maps, &[StickSettings { side: Some(StickSide::Left), ..row }]).is_err());
        for profile in [0, 5] {
            assert!(edit.preview(profile, &maps, &[StickSettings { profile, ..row }]).is_err());
        }
        for active in [0, 3, 9] {
            assert!(edit.preview(4, &Keymaps { active, ..maps.clone() }, &[row]).is_err());
        }
        for stick in [
            StickSettings { profile: 1, ..maps.stick },
            StickSettings { orientation: None, ..maps.stick },
            StickSettings { side: None, ..maps.stick },
            StickSettings { mode: Some(StickMode::FourWay), ..maps.stick },
            StickSettings { mode: Some(StickMode::EightWay), ..maps.stick },
            StickSettings { mode: None, ..maps.stick },
        ] {
            let stored = StickSettings { profile: 4, ..stick };
            assert!(edit.preview(4, &Keymaps { stick, ..maps.clone() }, &[stored]).is_err());
        }
    }
}
