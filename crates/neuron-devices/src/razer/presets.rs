//! Saved mouse DPI stages. Profile zero is the independent, volatile table.
//! On a Basilisk V3 Pro (firmware bytes 02 32) the stored selector was 5 while live was 4.

use super::report::{Command, commands};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Presets(Vec<u8>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetEdit {
    before: Presets,
    after: Presets,
}

/// Validate a volatile reply and strip only zero padding. Use the same
/// checks for discovery, selection and readback.
pub fn live_table(payload: &[u8]) -> Option<&[u8]> {
    checked_table(commands::LIVE, payload)
}

/// Build only a volatile stage selection. Keep the saved-profile editor
/// closed to slot zero, even though the two tables share a wire format.
pub fn select_live_stage(payload: &[u8], stage: u8) -> Option<(Command, (u16, u16))> {
    let mut table = Presets(live_table(payload)?.to_vec());
    let axes = table.axes().nth(usize::from(stage.checked_sub(1)?))?;
    table.0[1] = stage;
    Some((commands::set_dpi_stages(table.bytes()), axes))
}

fn checked_table(profile: u8, payload: &[u8]) -> Option<&[u8]> {
    let &[slot, selected, count, first, ..] = payload else { return None };
    let len = 3 + usize::from(count) * 7;
    if slot != profile
        || !(1..=5).contains(&count)
        || !(1..=count).contains(&selected)
        || first > 1
        || payload.len() > 38
        || payload.get(len..)?.iter().any(|&v| v != 0)
    {
        return None;
    }
    let table = &payload[..len];
    if table[3..]
        .as_chunks::<7>()
        .0
        .iter()
        .enumerate()
        .any(|(i, r)| r[0] != first + i as u8 || r[1..3] == [0, 0] || r[3..5] == [0, 0])
    {
        return None;
    }
    Some(table)
}

impl Presets {
    /// 04/86 uses seven bytes per stage. Keep the two opaque bytes and the
    /// device's index convention. Reject incomplete or ambiguous records.
    pub fn parse(profile: u8, payload: &[u8]) -> Option<Self> {
        if !(1..=5).contains(&profile) {
            return None;
        }
        Some(Self(checked_table(profile, payload)?.to_vec()))
    }

    pub fn profile(&self) -> u8 {
        self.0[0]
    }
    pub fn selected(&self) -> u8 {
        self.0[1]
    }
    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn axes(&self) -> impl ExactSizeIterator<Item = (u16, u16)> + '_ {
        self.0[3..]
            .as_chunks::<7>()
            .0
            .iter()
            .map(|r| (u16::from_be_bytes([r[1], r[2]]), u16::from_be_bytes([r[3], r[4]])))
    }

    /// Keep the saved selector unless its stage was removed. Never normalize
    /// unrelated values, even if they lie outside the editor's range.
    pub fn edit(&self, axes: &[(u16, u16)]) -> Option<PresetEdit> {
        if !(1..=5).contains(&axes.len()) {
            return None;
        }
        let mut bytes = self.0.clone();
        bytes.resize(3 + 7 * axes.len(), 0);
        bytes[2] = axes.len() as u8;
        bytes[1] = self.selected().min(bytes[2]);
        for (i, (&(x, y), row)) in axes.iter().zip(bytes[3..].as_chunks_mut::<7>().0.iter_mut()).enumerate() {
            let old = self.axes().nth(i);
            let valid = |d: u16| (100..=30_000).contains(&d) && d.is_multiple_of(50);
            if (!valid(x) && old.map(|a| a.0) != Some(x)) || (!valid(y) && old.map(|a| a.1) != Some(y)) {
                return None;
            }
            row[0] = self.0[3] + i as u8;
            row[1..3].copy_from_slice(&x.to_be_bytes());
            row[3..5].copy_from_slice(&y.to_be_bytes());
        }
        let after = Self(bytes);
        (after != *self).then(|| PresetEdit { before: self.clone(), after })
    }
}

impl PresetEdit {
    pub fn before(&self) -> &Presets {
        &self.before
    }
    pub fn after(&self) -> &Presets {
        &self.after
    }
    pub fn command(&self) -> Command {
        commands::set_dpi_stages(self.after.bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basilisk_saved_table_edits_only_one_axis_and_round_trips() {
        // Profile 5, firmware bytes 02 32. The saved selector is independent of the live one.
        let raw = [
            5, 5, 5, 1, 1, 144, 1, 144, 0, 0, 2, 3, 32, 3, 32, 0, 0, 3, 6, 64, 6, 64, 0, 0, 4, 12, 128, 12, 128, 0, 0,
            5, 25, 0, 25, 0, 0, 0,
        ];
        let table = Presets::parse(5, &raw).unwrap();
        let original: Vec<_> = table.axes().collect();
        assert_eq!(original[0], (400, 400));
        assert!(table.edit(&original).is_none());
        let mut axes = original.clone();
        axes[0] = (450, 400);
        let change = table.edit(&axes).unwrap();
        let mut expected = raw;
        expected[5] = 194;
        assert_eq!(change.command(), Command::new(4, 6, 38, &expected));
        assert_eq!(change.after().edit(&original).unwrap().after(), &table);
    }

    #[test]
    fn only_changed_axes_must_match_the_step() {
        let table = Presets::parse(5, &[5, 1, 1, 1, 1, 144, 1, 169, 7, 9]).unwrap();
        let change = table.edit(&[(450, 425)]).unwrap();
        assert_eq!(change.after().bytes(), &[5, 1, 1, 1, 1, 194, 1, 169, 7, 9]);
        assert!(table.edit(&[(450, 475)]).is_none());
        assert!(table.edit(&[(425, 425)]).is_none());
    }

    #[test]
    fn bounds_indices_padding_and_reserved_bytes() {
        let mut raw = [3, 2, 2, 0, 1, 144, 1, 144, 7, 9, 1, 3, 32, 3, 32, 0, 0];
        assert!(Presets::parse(0, &raw).is_none());
        assert!(Presets::parse(2, &raw).is_none());
        for len in 0..raw.len() {
            assert!(Presets::parse(3, &raw[..len]).is_none());
        }
        for (i, bad) in [(0, 0), (1, 0), (1, 3), (2, 1), (2, 6), (3, 2), (10, 0)] {
            let mut invalid = raw;
            invalid[i] = bad;
            assert!(Presets::parse(3, &invalid).is_none());
        }
        let table = Presets::parse(3, &raw).unwrap();
        for bad in [vec![], vec![(400, 400); 6], vec![(99, 400)], vec![(400, 30050)], vec![(101, 400)]] {
            assert!(table.edit(&bad).is_none());
        }
        let short = table.edit(&[(100, 30_000)]).unwrap();
        assert_eq!(short.after().bytes(), &[3, 1, 1, 0, 0, 100, 117, 48, 7, 9]);
        let long = table.edit(&[(400, 400); 5]).unwrap();
        assert_eq!(&long.after().bytes()[31..], &[4, 1, 144, 1, 144, 0, 0]);
        assert_eq!(long.after().selected(), 2);
        raw[4..6].fill(0);
        assert!(Presets::parse(3, &raw).is_none());
    }
}
