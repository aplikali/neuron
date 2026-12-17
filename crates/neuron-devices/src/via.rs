//! VIA dynamic keymaps. Only the Raw HID interface handles these 32-byte reports.
pub type Report = [u8; 32];
pub const AIR75: &str = "19f5:3246";
pub const ROWS: usize = 6;
pub const COLS: usize = 17;
pub const CELLS: usize = ROWS * COLS;

/// Physical order from NuPhy's Air75 V2 VIA v3 definition, indexed from zero.
/// The electrical matrix differs from the printed rows, especially at the right edge.
#[rustfmt::skip]
pub const POSITIONS: [(u8, u8); 84] = [
    (0,0),(0,1),(0,2),(0,3),(0,4),(0,5),(0,6),(0,7),(0,8),(0,9),(0,10),(0,11),(0,12),(2,14),(0,15),(0,14),
    (1,0),(1,1),(1,2),(1,3),(1,4),(1,5),(1,6),(1,7),(1,8),(1,9),(1,10),(1,11),(1,12),(1,13),(1,16),
    (2,0),(2,1),(2,2),(2,3),(2,4),(2,5),(2,6),(2,7),(2,8),(2,9),(2,10),(2,11),(2,12),(2,13),(2,16),
    (3,0),(3,1),(3,2),(3,3),(3,4),(3,5),(3,6),(3,7),(3,8),(3,9),(3,10),(3,11),(3,13),(1,15),
    (4,0),(4,2),(4,3),(4,4),(4,5),(4,6),(4,7),(4,8),(4,9),(4,10),(4,11),(4,13),(4,14),(2,15),
    (5,0),(5,1),(5,2),(5,6),(5,9),(5,10),(3,14),(5,13),(5,14),(5,15),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keymap {
    pub version: u16,
    pub layers: Vec<[u16; CELLS]>,
}

impl Keymap {
    pub fn code(&self, layer: usize, position: usize) -> Option<u16> {
        let &(row, col) = POSITIONS.get(position)?;
        Some(self.layers.get(layer)?[row as usize * COLS + col as usize])
    }
}

fn request(prefix: &[u8], exchange: &mut impl FnMut(Report) -> Result<Report, String>) -> Result<Report, String> {
    let mut packet = [0; 32];
    packet[..prefix.len()].copy_from_slice(prefix);
    let response = exchange(packet)?;
    if !response.starts_with(prefix) {
        return Err("Réponse VIA inattendue. Ferme VIA et réessaie.".into());
    }
    Ok(response)
}

/// Capture only the stored keycodes. No matrix state, macro text or configuration changes.
pub fn read(mut exchange: impl FnMut(Report) -> Result<Report, String>) -> Result<Keymap, String> {
    let protocol = request(&[1], &mut exchange)?;
    let version = u16::from_be_bytes([protocol[1], protocol[2]]);
    if !(9..=13).contains(&version) {
        return Err(format!("Version VIA non prise en charge ({version})."));
    }
    let count = request(&[0x11], &mut exchange)?[1];
    if !(1..=16).contains(&count) {
        return Err("Nombre de couches VIA incohérent.".into());
    }
    let mut layers = vec![[0; CELLS]; count as usize];
    for (index, chunk) in layers.as_flattened_mut().chunks_mut(14).enumerate() {
        let [hi, lo] = ((index * 28) as u16).to_be_bytes();
        let reply = request(&[0x12, hi, lo, std::mem::size_of_val(chunk) as u8], &mut exchange)?;
        for (cell, pair) in chunk.iter_mut().zip(reply[4..].as_chunks::<2>().0) {
            *cell = u16::from_be_bytes(*pair);
        }
    }
    let map = Keymap { version, layers };
    // Compare the buffer stride against an independent single-key read on each layer.
    let (row, col) = POSITIONS[FN];
    for layer in 0..count {
        let reply = request(&[4, layer, row, col], &mut exchange)?;
        if Some(u16::from_be_bytes([reply[4], reply[5]])) != map.code(layer as usize, FN) {
            return Err("La matrice VIA ne correspond pas au clavier.".into());
        }
    }
    Ok(map)
}

pub const FN: usize = 79;
/// QMK MO(1), observed on the Air75 V2 Mac base layer and its Fn overlay.
pub const FN1: u16 = 0x5221;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Change {
    pub layer: usize,
    pub position: usize,
    pub to: u16,
}

/// Only codes the Air75 picker can also restore. Keep other keyboards' usages,
/// special QMK actions and vendor codes intact even when they have known names.
pub fn assignable(layer: usize, code: u16) -> bool {
    matches!(code, 0 | 0x04..=0x31 | 0x33..=0x46 | 0x49..=0x52 | 0x68..=0x73 | 0xe0..=0xe7
        | 0xa8..=0xae | 0xbd | 0xbe)
        || (code == 1 && layer != 0)
        || (code == FN1 && layer == 0)
}

impl Keymap {
    pub fn editable(&self, layer: usize, position: usize) -> bool {
        self.version == 12
            && self.layers.len() == 8
            && (position != FN || layer == 0)
            && !(layer == 1 && self.code(0, position) == Some(FN1) && self.fn_target(position))
            // Preserve a custom MO(1) if the picker could not put it back.
            && self.code(layer, position).is_some_and(|c| assignable(layer, c) && (c != FN1 || self.fn_target(position)))
    }

    // MO(1) must still resolve to the same action after the layer switch.
    pub fn fn_target(&self, position: usize) -> bool {
        matches!(self.code(1, position), Some(1 | FN1))
    }

    pub fn last_fn(&self, position: usize) -> bool {
        self.code(0, position) == Some(FN1)
            && !(0..POSITIONS.len()).any(|i| i != position && self.code(0, i) == Some(FN1) && self.fn_target(i))
    }

    pub fn accepts(&self, edit: Change) -> bool {
        self.editable(edit.layer, edit.position)
            && self.code(edit.layer, edit.position) != Some(edit.to)
            && assignable(edit.layer, edit.to)
            && (edit.to != FN1 || self.fn_target(edit.position))
            && !(edit.layer == 1 && self.code(0, edit.position) == Some(FN1) && edit.to != 1)
    }
}

/// One explicit assignment, guarded by a complete backup and a fresh single-cell read.
/// The caller keeps the same open interface throughout. Never retry a write.
pub fn save(
    before: &Keymap,
    edit: Change,
    mut exchange: impl FnMut(Report) -> Result<Report, String>,
    backup: impl FnOnce(&Keymap) -> Result<(), String>,
) -> Result<Keymap, String> {
    if !before.accepts(edit) {
        return Err("Affectation VIA indisponible.".into());
    }
    let mut expected = read(&mut exchange)?;
    let stale = "Les affectations du clavier ont changé. Relis les couches.";
    if &expected != before {
        return Err(stale.into());
    }
    backup(&expected)?;
    let (row, col) = POSITIONS[edit.position];
    let layer = edit.layer as u8;
    let reply = request(&[4, layer, row, col], &mut exchange)?;
    let cell = &mut expected.layers[edit.layer][row as usize * COLS + col as usize];
    if reply[4..6] != cell.to_be_bytes() {
        return Err(stale.into());
    }
    *cell = edit.to;
    let [hi, lo] = edit.to.to_be_bytes();
    let uncertain = "Écriture VIA non confirmée. Relis le clavier avant toute autre modification.";
    let ack = request(&[5, layer, row, col, hi, lo], &mut exchange);
    // Even a lost acknowledgement may have changed the keyboard.
    let actual = read(&mut exchange).map_err(|_| uncertain.to_owned())?;
    if ack.is_err() || actual != expected {
        return Err(uncertain.into());
    }
    Ok(actual)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EDIT: Change = Change { layer: 7, position: 47, to: 0x68 };

    fn fixture() -> Keymap {
        let mut layers = vec![[1; CELLS]; 8];
        for (i, code) in [0x5221, 0x5221, 0x5223, 0x5223, 0x5224, 1, 1, 1].into_iter().enumerate() {
            layers[i][5 * COLS + 10] = code;
        }
        layers[0][0] = 0x29;
        layers[0][3 * COLS + 13] = 0x28;
        layers[0][2 * COLS + 14] = 0x7e0b;
        layers[7][CELLS - 1] = 0x1234;
        Keymap { version: 12, layers }
    }

    fn answer(map: &mut Keymap, mut r: Report) -> Result<Report, String> {
        match r[0] {
            1 => r[1..3].copy_from_slice(&map.version.to_be_bytes()),
            0x11 => r[1] = map.layers.len() as u8,
            0x12 => {
                let offset = u16::from_be_bytes([r[1], r[2]]) as usize;
                let n = r[3] as usize;
                assert!(n <= 28 && n.is_multiple_of(2) && offset.is_multiple_of(2));
                for (bytes, c) in
                    r[4..4 + n].as_chunks_mut::<2>().0.iter_mut().zip(&map.layers.as_flattened()[offset / 2..])
                {
                    bytes.copy_from_slice(&c.to_be_bytes());
                }
            }
            4 | 5 => {
                let cell = &mut map.layers[r[1] as usize][r[2] as usize * COLS + r[3] as usize];
                if r[0] == 4 {
                    r[4..6].copy_from_slice(&cell.to_be_bytes());
                } else {
                    *cell = u16::from_be_bytes([r[4], r[5]]);
                }
            }
            _ => panic!("unexpected command"),
        }
        Ok(r)
    }

    #[test]
    fn via_reads_big_endian_layers_including_last_short_chunk_without_writing() {
        let mut map = fixture();
        let mut chunks = vec![];
        let result = read(|r| {
            assert!(matches!(r[0], 1 | 0x11 | 0x12 | 4));
            if r[0] == 0x12 {
                chunks.push(r[..4].to_vec());
            }
            let response = answer(&mut map, r)?;
            match r[0] {
                1 => assert_eq!(&response[..3], &[1, 0, 12]),
                0x11 => assert_eq!(&response[..2], &[0x11, 8]),
                4 if r[1] == 0 => assert_eq!(&response[..6], &[4, 0, 5, 10, 0x52, 0x21]),
                _ => {}
            }
            Ok(response)
        })
        .unwrap();
        assert_eq!(result, map);
        assert_eq!(chunks.len(), 59);
        assert_eq!(chunks[58], [0x12, 6, 0x58, 8]);
        assert_eq!(result.code(0, 58), Some(0x28));
        assert_eq!(result.code(0, 13), Some(0x7e0b));
        assert_eq!(POSITIONS.iter().collect::<std::collections::HashSet<_>>().len(), 84);
        assert!(POSITIONS.iter().all(|&(r, c)| r < 6 && c < 17));
    }

    #[test]
    fn via_preserves_fn_when_a_custom_overlay_prevents_restoration() {
        let mut map = fixture();
        let change = Change { layer: 0, position: FN, to: 0x68 };
        for overlay in [0, 4] {
            map.layers[1][5 * COLS + 10] = overlay;
            assert!(!map.editable(0, FN));
            assert!(!map.accepts(change));
            assert!(save(&map, change, |_| panic!("unexpected USB access"), |_| panic!("unexpected backup")).is_err());
        }
    }

    #[test]
    fn via_moves_fn_on_base_in_two_verified_single_key_edits() {
        let mut current = fixture();
        let target = Change { layer: 0, position: 47, to: FN1 };
        let replace = Change { layer: 0, position: FN, to: 0x68 };
        current.layers[0][3 * COLS + 1] = 4;
        assert!(current.last_fn(FN));
        current.layers[1][3 * COLS + 1] = 5;
        assert!(!current.accepts(target));
        current.layers[1][3 * COLS + 1] = 1;
        let mut writes = vec![];
        for change in [target, replace] {
            let before = current.clone();
            let saved = save(
                &before,
                change,
                |r| {
                    if r[0] == 5 {
                        writes.push(r[..6].to_vec());
                    }
                    answer(&mut current, r)
                },
                |_| Ok(()),
            )
            .unwrap();
            assert_eq!(saved, current);
            assert!(!current.last_fn(FN));
            assert!(!current.editable(1, 47));
        }
        assert_eq!(writes, [vec![5, 0, 3, 1, 0x52, 0x21], vec![5, 0, 5, 10, 0, 0x68]]);
        assert!(current.last_fn(47));
        assert!(current.accepts(Change { position: FN, ..target }));
        assert!(!current.accepts(Change { layer: 2, ..target }));
        assert!(!current.accepts(Change { to: 0x5222, ..replace }));
        assert!(!current.editable(2, FN));
    }

    #[test]
    fn via_rejects_bad_echo_stride_and_counts() {
        for (cmd, byte) in [(1, 2), (0x11, 1), (0x12, 2), (4, 4)] {
            let mut map = fixture();
            assert!(
                read(|r| {
                    let mut out = answer(&mut map, r)?;
                    if r[0] == cmd {
                        out[byte] ^= 0xff;
                    }
                    Ok(out)
                })
                .is_err()
            );
        }
    }

    #[test]
    fn via_protects_function_and_custom_keys_and_rejects_invalid_edits_before_io() {
        let mut map = fixture();
        for edit in [
            Change { position: FN, ..EDIT },
            Change { layer: 0, position: 13, ..EDIT },
            Change { layer: 8, ..EDIT },
            Change { position: 84, ..EDIT },
            Change { to: 0x7e12, ..EDIT },
            Change { to: 1, layer: 0, position: 0 },
            Change { to: 1, ..EDIT },
        ] {
            assert!(save(&map, edit, |_| unreachable!(), |_| unreachable!()).is_err());
        }
        assert!(map.accepts(Change { to: 0, ..EDIT }));
        for code in [1, 0x47, 0x48, 0x53, 0x64, 0x67] {
            map.layers[0][0] = code;
            assert!(!map.editable(0, 0));
        }
        map.version = 11;
        assert!(!map.accepts(EDIT));
        map.version = 12;
        map.layers.pop();
        assert!(!map.accepts(Change { layer: 2, ..EDIT }));
    }

    #[test]
    fn via_never_writes_on_stale_map_failed_backup_or_last_second_change() {
        for reason in 0..3 {
            let before = fixture();
            let mut current = before.clone();
            if reason == 0 {
                current.layers[1][12] = 99;
            }
            let result = save(
                &before,
                EDIT,
                |r| {
                    assert_ne!(r[0], 5);
                    if r[..4] == [4, 7, 3, 1] {
                        current.layers[7][3 * COLS + 1] = 42;
                    }
                    answer(&mut current, r)
                },
                |_| {
                    assert_ne!(reason, 0);
                    if reason == 1 { Err("disk full".into()) } else { Ok(()) }
                },
            );
            assert!(result.is_err());
        }
    }

    #[test]
    fn via_backs_up_once_then_verifies_all_cells_even_after_a_lost_reply() {
        for fault in 0..3 {
            let before = fixture();
            let mut current = before.clone();
            let backed_up = std::cell::Cell::new(false);
            let mut writes = 0;
            let mut verified = false;
            let result = save(
                &before,
                EDIT,
                |r| {
                    let out = answer(&mut current, r)?;
                    if r[0] == 5 {
                        assert!(backed_up.get());
                        assert_eq!(&r[..6], &[5, 7, 3, 1, 0, 0x68]);
                        writes += 1;
                        if fault == 1 {
                            return Err("timeout".into());
                        }
                        if fault == 2 {
                            current.layers[0][0] = 42;
                        }
                    } else if writes == 1 && r[..4] == [4, 7, 5, 10] {
                        verified = true;
                    }
                    Ok(out)
                },
                |map| {
                    assert_eq!(map, &before);
                    backed_up.set(true);
                    Ok(())
                },
            );
            assert_eq!(writes, 1);
            assert!(verified);
            assert_eq!(result.is_ok(), fault == 0);
            assert_eq!(current.code(7, 47), Some(0x68));
        }
    }
}
