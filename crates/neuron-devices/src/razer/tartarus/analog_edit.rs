//! Offline preview of one analog setting. See the Synapse observations in docs/layers.md.
//! No transport here. In particular, never infer a second destination from Synapse's hybrid slot.
use std::fmt;

use super::{Keymaps, Orientation, StickMode, StickSettings, StickSide};
use crate::razer::report::{Command, commands};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnalogEdit {
    Side(StickSide),
    Orientation(Orientation),
}

/// Display only. Keep the unverified pair private so it cannot be passed to a transport.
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
        let mut rows = stored.iter().filter(|row| row.profile == active);
        let expected = StickSettings { profile: active, ..maps.stick };
        if rows.next() != Some(&expected) || rows.next().is_some() {
            return Err("Missing, ambiguous or different stored settings for the active profile");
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
