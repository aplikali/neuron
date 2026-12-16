//! One explicit analog setting at a time. See the Synapse observations in docs/layers.md.
//! No transport here. In particular, never infer a second destination from Synapse's hybrid slot.
use std::fmt;

use super::{Keymaps, Orientation, StickMode, StickSettings, StickSide};
use crate::razer::report::{Command, commands};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnalogEdit {
    Side(StickSide),
    Orientation(Orientation),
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

impl AnalogEdit {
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
pub struct AnalogChange {
    pub profile: u8,
    pub keymap: u8,
    pub before: StickSettings,
    pub edit: AnalogEdit,
}

impl AnalogChange {
    pub fn matches(&self, active: u8, maps: &Keymaps) -> bool {
        self.profile == active
            && self.keymap == maps.active
            && self.before == maps.stick
            && self.edit.plan(active, maps).is_ok_and(|pair| pair.is_some())
    }

    pub fn after(&self) -> StickSettings {
        match self.edit {
            AnalogEdit::Side(side) => StickSettings { side: Some(side), ..self.before },
            AnalogEdit::Orientation(orientation) => StickSettings { orientation: Some(orientation), ..self.before },
        }
    }

    /// Issue only the confirmed pair, with a second check between requests. Compare both
    /// readings because the stored GET does not echo the keymap. Never mirror another slot.
    pub fn apply(
        &self,
        maps: &Keymaps,
        mut exchange: impl FnMut(Command) -> Option<Vec<u8>>,
    ) -> Result<(), &'static str> {
        const STALE: &str = "Le profil, la disposition ou le stick a changé. Actualise le pavé avec ⌘R.";
        const UNCERTAIN: &str = "Écriture du stick non confirmée. Vérifie le réglage sur le pavé avant de réessayer.";
        if !self.matches(self.profile, maps) {
            return Err(STALE);
        }
        let check = |expected: StickSettings, get: &mut dyn FnMut(Command) -> Option<Vec<u8>>| {
            let mut read = |cmd| get(cmd);
            super::matches_live(self.profile, self.keymap, &mut read)
                && super::read_stick(commands::LIVE, &mut read) == expected
                && super::read_stick(self.profile, &mut read) == StickSettings { profile: self.profile, ..expected }
                && read(super::selected(self.profile)).and_then(|a| super::selection(self.profile, &a))
                    == Some(self.keymap)
                && super::matches_live(self.profile, self.keymap, &mut read)
        };
        if !check(self.before, &mut exchange) {
            return Err(STALE);
        }
        let AnalogPreview([context, setting]) = self.edit.plan(self.profile, maps)?.ok_or(STALE)?;
        let selected = exchange(context).is_some();
        if !check(self.before, &mut exchange) || !selected {
            return Err(UNCERTAIN);
        }
        let acknowledged = exchange(setting).is_some();
        if !check(self.after(), &mut exchange) || !acknowledged {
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
    fn guarded_edit_checks_both_readings_and_never_resends() {
        for (edit, id) in
            [(AnalogEdit::Side(StickSide::Left), 0x44), (AnalogEdit::Orientation(Orientation::Rotated), 0x45)]
        {
            let maps = analog();
            let change = AnalogChange { profile: 1, keymap: 2, before: maps.stick, edit };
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
        let check = |maps: &Keymaps, edit: AnalogEdit, id, value| {
            for active in [1, 4] {
                let AnalogPreview([select, setting]) = edit.preview(active, maps, &rows(maps)).unwrap().unwrap();
                assert_eq!(&select.to_report(TRANSACTION_ID)[5..9], &[1, 2, 0x37, maps.active]);
                assert_eq!(&setting.to_report(TRANSACTION_ID)[5..10], &[2, 2, id, active, value]);
            }
        };
        for n in [1, 2] {
            maps.active = n;
            check(&maps, AnalogEdit::Orientation(Orientation::Rotated), 0x45, 1);
            maps.stick.orientation = Some(Orientation::Rotated);
            check(&maps, AnalogEdit::Orientation(Orientation::Default), 0x45, 0);
            maps.stick.orientation = Some(Orientation::Default);
        }
        check(&maps, AnalogEdit::Side(StickSide::Left), 0x44, 1);
        maps.stick.side = Some(StickSide::Left);
        check(&maps, AnalogEdit::Side(StickSide::Right), 0x44, 0);
    }

    #[test]
    fn preview_shows_only_the_selected_destination() {
        let maps = analog();
        let rows = [1, 4].map(|profile| StickSettings { profile, ..maps.stick });
        let preview = AnalogEdit::Side(StickSide::Left).preview(4, &maps, &rows).unwrap().unwrap();
        assert_eq!(preview.to_string(), "  02/37 size 01 [02]\n  02/44 size 02 [04, 01]");
    }

    #[test]
    fn analog_preview_skips_unchanged_values_and_refuses_uncertain_targets() {
        let maps = analog();
        let row = StickSettings { profile: 4, ..maps.stick };
        let edit = AnalogEdit::Side(StickSide::Left);
        assert_eq!(AnalogEdit::Side(StickSide::Right).preview(4, &maps, &[row]), Ok(None));
        assert_eq!(AnalogEdit::Orientation(Orientation::Default).preview(4, &maps, &[row]), Ok(None));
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
