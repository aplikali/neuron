//! One explicit keypad setting at a time. See the Synapse observations in docs/layers.md.
//! No transport here. In particular, never infer a second destination from Synapse's hybrid slot.
use neuron_core::Key;
use std::fmt;

use super::{Keymaps, Orientation, StickMode, StickSettings, StickSide};
use crate::razer::report::{Command, commands};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StickAction {
    Side(StickSide),
    Orientation(Orientation),
    Keymap(u8),
    Mode(StickMode),
    Click { from: Key, to: Key },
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
        if !matches!(self, Self::Side(_) | Self::Orientation(_)) {
            return Err("Only analog settings have a pair preview");
        }
        // USBPcap, Synapse 4, interface 3. 02/37 precedes each individual edit. 02/36
        // also appeared during *selection* and 02/38 during mode changes. Omit both.
        let (id, value) = match self {
            Self::Side(new) if new != side => (0x44, u8::from(new == StickSide::Left)),
            Self::Orientation(new) if new != orientation => (0x45, u8::from(new == Orientation::Rotated)),
            _ => return Ok(None),
        };
        Ok(Some(AnalogPreview([super::target_keymap(maps.active), Command::new(2, id, 2, &[active, value])])))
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

const STALE: &str = "Le profil, la disposition ou le stick a changé. Actualise le pavé avec ⌘R.";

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
                StickAction::Click { from, to } => {
                    active == 1
                        && self.before.mode == Some(StickMode::EightWay)
                        && maps.click == Some(from)
                        && from != to
                        && [from, to].iter().all(|k| k.name().is_some() && !k.is_modifier())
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
            StickAction::Click { .. } => self.before,
            StickAction::Mode(mode) => StickSettings { mode: Some(mode), ..Default::default() },
            StickAction::Side(side) => StickSettings { side: Some(side), ..self.before },
            StickAction::Orientation(orientation) => StickSettings { orientation: Some(orientation), ..self.before },
        }
    }

    fn selected(&self, keymap: u8, get: &mut impl FnMut(Command) -> Option<Vec<u8>>) -> bool {
        super::matches_live(self.profile, keymap, &mut *get)
            && get(super::selected(self.profile)).and_then(|a| super::selection(self.profile, &a)) == Some(keymap)
    }

    // Stored B9 and actuation points can describe the previous editing context
    // even when both B6 selectors agree. Never use equal settings as proof of B7.
    fn checked(&self, keymap: u8, get: &mut impl FnMut(Command) -> Option<Vec<u8>>) -> Option<StickSettings> {
        if !self.selected(keymap, get) || super::editing_keymap(&mut *get)? != keymap {
            return None;
        }
        let live = super::read_stick(commands::LIVE, get);
        let stored = super::read_stick(self.profile, get);
        (complete(live)
            && stored == (StickSettings { profile: self.profile, ..live })
            && super::editing_keymap(&mut *get)? == keymap
            && super::matches_live(self.profile, keymap, get))
        .then_some(live)
    }

    fn target(&self, keymap: u8, exchange: &mut impl FnMut(Command) -> Option<Vec<u8>>) -> Option<StickSettings> {
        let ack = exchange(super::target_keymap(keymap));
        let actual = self.checked(keymap, exchange)?;
        ack.map(|_| actual)
    }

    /// Call after backing up the selector, before reading context-dependent key data.
    /// No stick setting is sent here. A changed live value requires fresh confirmation.
    pub fn prepare(
        &self,
        maps: &Keymaps,
        context: u8,
        mut exchange: impl FnMut(Command) -> Option<Vec<u8>>,
    ) -> Result<(), &'static str> {
        if !self.matches(self.profile, maps) {
            return Err(STALE);
        }
        // An unknown or stale editing context makes the previous key ambiguous.
        if let StickAction::Click { from, .. } = self.edit
            && (context != self.keymap || super::read_center(self.profile, &mut exchange) != Some(from))
        {
            return Err(STALE);
        }
        if context == self.keymap {
            if self.checked(self.keymap, &mut exchange) != Some(self.before) {
                return Err(STALE);
            }
            if matches!(self.edit, StickAction::Keymap(_)) {
                return Ok(());
            }
        } else if !self.selected(self.keymap, &mut exchange)
            || super::read_stick(commands::LIVE, &mut exchange) != self.before
            || super::editing_keymap(&mut exchange) != Some(context)
            || !self.selected(self.keymap, &mut exchange)
        {
            return Err(STALE);
        }
        if self.target(self.keymap, &mut exchange) != Some(self.before) {
            return Err(
                "Disposition d’édition non confirmée. Aucun réglage du stick n’a été envoyé. Actualise avec ⌘R.",
            );
        }
        Ok(())
    }

    /// Recheck after the full backup. Never mirror the hybrid slot or retry a SET.
    pub fn apply(
        &self,
        maps: &Keymaps,
        mut exchange: impl FnMut(Command) -> Option<Vec<u8>>,
    ) -> Result<(), &'static str> {
        const UNCERTAIN: &str = "Modification non confirmée. Vérifie la disposition et le mode du stick avec ⌘R.";
        if !self.matches(self.profile, maps) || self.checked(self.keymap, &mut exchange) != Some(self.before) {
            return Err(STALE);
        }
        let command = match self.edit {
            StickAction::Click { from, to } => {
                if super::read_center(self.profile, &mut exchange) != Some(from)
                    || super::editing_keymap(&mut exchange) != Some(self.keymap)
                    || !self.selected(self.keymap, &mut exchange)
                {
                    return Err(STALE);
                }
                // Synapse submits exactly ten bytes for the eight-way Standard click.
                Command::new(2, 0x0d, 10, &[self.profile, super::CENTER, 0, 2, 2, 0, to.usage() as u8, 0, 0, 0])
            }
            StickAction::Keymap(k) => Command::new(2, 0x36, 2, &[self.profile, k]),
            StickAction::Mode(mode) => {
                let value = match mode {
                    StickMode::Analog => 0,
                    StickMode::FourWay => 1,
                    StickMode::EightWay => 2,
                };
                Command::new(2, 0x39, 2, &[self.profile, value])
            }
            _ => {
                let AnalogPreview([_, setting]) = self.edit.plan(self.profile, maps)?.ok_or(STALE)?;
                setting
            }
        };
        let acknowledged = exchange(command).is_some();
        if let StickAction::Keymap(k) = self.edit {
            // On K7 → K2, B6 changed before the live mode did. Only compare
            // settings after both selectors and the editing context have moved.
            if !self.selected(k, &mut exchange) || !acknowledged || self.target(k, &mut exchange).is_none() {
                return Err(UNCERTAIN);
            }
            return Ok(());
        }
        if let StickAction::Click { to, .. } = self.edit {
            let click = super::read_center(self.profile, &mut exchange);
            let mode = self.checked(self.keymap, &mut exchange);
            if click != Some(to) || mode != Some(self.before) || !acknowledged {
                return Err("Clic non confirmé. Vérifie la touche et la disposition avec ⌘R avant de réessayer.");
            }
            return Ok(());
        }
        let actual = self.checked(self.keymap, &mut exchange).ok_or(UNCERTAIN)?;
        let verified = match self.edit {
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

    fn edit_stick(
        change: StickChange,
        maps: &Keymaps,
        context: u8,
        mut exchange: impl FnMut(Command) -> Option<Vec<u8>>,
    ) -> Result<(), &'static str> {
        change.prepare(maps, context, &mut exchange)?;
        change.apply(maps, exchange)
    }

    fn analog() -> Keymaps {
        Keymaps {
            click: None,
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
    fn standard_click_matches_the_synapse_capture_and_requires_readback() {
        let mut maps = analog();
        maps.active = 1;
        maps.stick = StickSettings { mode: Some(StickMode::EightWay), ..Default::default() };
        maps.click = Some(Key::A);
        let change = StickChange {
            profile: 1,
            keymap: 1,
            before: maps.stick,
            edit: StickAction::Click { from: Key::A, to: Key(0x42) },
        };
        for fault in ["none", "stale", "context", "timeout", "wrong key", "other layer", "mode"] {
            let mut writes = vec![];
            let mut reads = 0;
            let result = edit_stick(change, &maps, 1, |cmd| {
                if !cmd.is_read() {
                    let lost = cmd.id == 0x0d && fault == "timeout";
                    writes.push(cmd);
                    return (!lost).then(Vec::new);
                }
                let sent = writes.len() == 2;
                Some(match (cmd.class, cmd.id) {
                    (5, 0x84) => vec![1],
                    (2, 0xb6) => vec![cmd.args[0], 1],
                    (2, 0xb7) => vec![if reads == 2 && fault == "context" { 2 } else { 1 }],
                    (2, 0xb9) => vec![cmd.args[0], if sent && fault == "mode" { 1 } else { 2 }],
                    (2, 0x8d) => {
                        let p = cmd.args[0];
                        if p == 1 {
                            reads += 1;
                        }
                        assert_eq!(cmd.args, [p, 0xdb, 0]);
                        let usage = if sent && (fault != "wrong key" || p == 1) {
                            0x42
                        } else if reads == 2 && fault == "stale" {
                            5
                        } else {
                            4
                        };
                        vec![p, 0xdb, u8::from(sent && fault == "other layer"), 2, 2, 0, usage]
                    }
                    _ => panic!(),
                })
            });
            assert_eq!(result.is_ok(), fault == "none", "{fault}");
            let mut expected = vec![Command::new(2, 0x37, 1, &[1])];
            if !matches!(fault, "stale" | "context") {
                expected.push(Command::new(2, 0x0d, 10, &[1, 0xdb, 0, 2, 2, 0, 0x42, 0, 0, 0]));
                assert_eq!(reads, 3);
            }
            assert_eq!(writes, expected);
        }
        for to in [Key::A, Key::LEFT_ALT, Key(0x142)] {
            let invalid = StickChange { edit: StickAction::Click { from: Key::A, to }, ..change };
            assert!(invalid.apply(&maps, |_| panic!()).is_err());
        }
        assert!(change.prepare(&maps, 2, |_| panic!()).is_err());
        assert!(!StickChange { profile: 4, ..change }.matches(4, &maps));
        maps.stick.mode = Some(StickMode::FourWay);
        assert!(!StickChange { before: maps.stick, ..change }.matches(1, &maps));
    }

    #[test]
    fn mode_edit_targets_keymap_seven_even_when_the_last_edit_was_on_two() {
        let mut maps = analog();
        maps.active = 7;
        maps.names.push((7, "Default".into()));
        let change =
            StickChange { profile: 1, keymap: 7, before: maps.stick, edit: StickAction::Mode(StickMode::FourWay) };
        for fault in [
            "none",
            "context timeout",
            "selector moved",
            "mode changed",
            "unchanged",
            "wrong context",
            "same mode",
            "missing context",
            "late context",
        ] {
            let mut context = 2;
            let mut modes = [0; 9];
            let previous = if fault == "same mode" { 0 } else { 2 };
            modes[2] = previous;
            let mut writes = vec![];
            let result = edit_stick(change, &maps, 2, |cmd| {
                if cmd == commands::active_profile() {
                    return Some(vec![1]);
                }
                let p = cmd.args[0];
                if !cmd.is_read() {
                    writes.push(cmd.clone());
                    match cmd.id {
                        0x37 => {
                            if fault == "context timeout" {
                                return None;
                            }
                            if !matches!(fault, "wrong context" | "same mode") {
                                context = p;
                            }
                        }
                        0x39 if fault != "unchanged" => modes[usize::from(context)] = cmd.args[1],
                        0x39 => {}
                        _ => panic!("unexpected write"),
                    }
                    return Some(vec![]);
                }
                let value = match cmd.id {
                    0xb6 if !writes.is_empty() && fault == "selector moved" => 2,
                    0xb6 => 7,
                    0xb9 if !writes.is_empty() && fault == "mode changed" => 2,
                    0xb9 => {
                        if p == 0 {
                            modes[7]
                        } else {
                            modes[usize::from(context)]
                        }
                    }
                    0xb7 if fault == "missing context" => return None,
                    0xb7 if fault == "late context" && writes.len() == 2 => return Some(vec![2]),
                    0xb7 => return Some(vec![context]),
                    0xc4 | 0xc5 => 0,
                    _ => panic!("unexpected GET"),
                };
                Some(vec![p, value])
            });
            assert_eq!(modes[2], previous);
            let mut expected = vec![];
            if fault != "missing context" {
                expected.push(Command::new(2, 0x37, 1, &[7]));
            }
            if matches!(fault, "none" | "unchanged" | "late context") {
                expected.push(Command::new(2, 0x39, 2, &[1, 1]));
            }
            assert_eq!(writes, expected);
            assert_eq!(result.is_ok(), fault == "none");
        }
    }

    #[test]
    fn one_setting_submission_per_change_after_targeting_the_keymap() {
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
            for fault in
                ["none", "stale", "timeout", "wrong profile", "old live", "old stored", "missing", "context lost"]
            {
                let mut writes = vec![];
                let mut verified = false;
                let result = edit_stick(change, &maps, k, |cmd| {
                    if !cmd.is_read() {
                        writes.push(cmd);
                        return (writes.last().unwrap().id != id || fault != "timeout").then(Vec::new);
                    }
                    let sent = writes.iter().any(|c| c.id == id);
                    if cmd == commands::active_profile() {
                        return Some(vec![if sent && fault == "wrong profile" { 2 } else { 1 }]);
                    }
                    if cmd.id == 0xb7 {
                        if sent && fault == "context lost" {
                            return Some(vec![8]);
                        }
                        return Some(vec![if id == 0x36 && writes.len() == 2 { value } else { k }]);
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
                        0xb9 if id == 0x36 && writes.len() == 2 => 1,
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
                    let mut expected = Vec::new();
                    if id == 0x39 {
                        expected.push(Command::new(2, 0x37, 1, &[k]));
                    }
                    expected.push(Command::new(2, id, 2, &[1, value]));
                    if id == 0x36 && matches!(fault, "none" | "missing" | "context lost") {
                        expected.push(Command::new(2, 0x37, 1, &[value]));
                    }
                    assert_eq!(writes, expected);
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
                let result = edit_stick(change, &maps, 2, |cmd| {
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
                        0xb7 => return Some(vec![2]),
                        0xc4 | 0xc5 if n < 2 => u8::from(fault == "stored mismatch" && p == 1),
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
