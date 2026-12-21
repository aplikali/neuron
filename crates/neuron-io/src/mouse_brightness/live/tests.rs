use super::*;
use neuron_devices::razer::report::checksum;
use std::cell::Cell;

fn sample(plate: Option<u8>) -> LightingFrame {
    let (address, active) =
        if plate.is_some() { ("1532:00e8@0000002a", None) } else { ("1532:00ab@0000002a", Some(3)) };
    let mouse = LightingTarget { unit: "razer:NAGA123".into(), address: address.into(), active };
    let target = LiveTarget { mouse, profile: active.unwrap_or(5), plate };
    let count = target.leds().unwrap().len();
    let stored = vec![ZoneLight { level: 84, effect: [3, 1, 40, 1, 0, 255, 0, 0, 255, 0] }; count];
    let mut live = stored.clone();
    live[0].level = 21;
    LightingFrame { target, live, stored }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    None,
    NoAck,
    NoChange,
    OtherZone,
    Stored,
    Profile,
    Plate,
    Identity,
}

struct Fake {
    state: LightingFrame,
    writes: Vec<(u8, u8)>,
    fault: Fault,
    fail_at: usize,
}

impl Fake {
    fn call(&mut self, op: Transfer) -> Option<Reply> {
        let mut r = op.report();
        let s = &mut self.state;
        let mut fault = if self.writes.len() == self.fail_at { self.fault } else { Fault::None };
        r[0] = 2;
        match (r[6], r[7]) {
            (0, 0x82) => r[8..15].copy_from_slice(if fault == Fault::Identity { b"NAGA456" } else { b"NAGA123" }),
            (5, 0x84) => r[8] = if fault == Fault::Profile { 2 } else { s.target.profile },
            (0, 0xb9) => {
                r[8] = if fault == Fault::Plate {
                    if s.target.plate == Some(6) { 3 } else { 4 }
                } else {
                    match s.target.plate.unwrap() {
                        12 => 3,
                        6 => 4,
                        2 => 1,
                        0 => 0,
                        _ => unreachable!(),
                    }
                }
            }
            (15, id) => {
                let i = s.target.leds().unwrap().iter().position(|l| *l as u8 == r[9]).unwrap();
                let z = if r[8] == 0 {
                    s.live[i]
                } else {
                    assert_eq!(r[8], s.target.profile);
                    s.stored[i]
                };
                match id {
                    0x84 => r[10] = z.level,
                    0x82 => {
                        r[8] = 0;
                        r[10..20].copy_from_slice(&z.effect);
                    }
                    2 | 4 => {
                        assert_eq!(r[8], 0);
                        self.writes.push((id, r[9]));
                        fault = if self.writes.len() == self.fail_at { self.fault } else { Fault::None };
                        if fault != Fault::NoChange {
                            if id == 2 {
                                s.live[i].effect = fixed(r[14..17].try_into().unwrap())
                            } else {
                                s.live[i].level = r[10]
                            }
                        }
                        match fault {
                            Fault::NoAck => return None,
                            Fault::OtherZone => s.live[(i + 1) % 2].level += 1,
                            Fault::Stored => s.stored[i].level += 1,
                            _ => {}
                        }
                    }
                    _ => unreachable!(),
                }
            }
            _ => unreachable!(),
        }
        r[88] = checksum(&r);
        op.answer([r])
    }
}
fn edit(plate: Option<u8>) -> LightingEdit {
    let before = sample(plate);
    let changes =
        vec![ZoneEdit { color: Some([255, 0, 128]), level: plate.is_none().then_some(100) }; before.live.len()];
    LightingEdit { before, changes }
}
#[test]
fn live_lighting_rejects_unsupported_routes_and_shapes() {
    let mut e = edit(None);
    for address in ["1532:00aa@0000002a", "1532:00ab", "1532:00e8@0000002a", "068e:00ac"] {
        e.before.target.mouse.address = address.into();
        assert!(e.steps().is_none());
    }
    let mut naga = edit(Some(12));
    naga.changes[2].level = Some(85);
    assert!(naga.steps().is_none());
    let mut e = edit(Some(6));
    e.changes.push(ZoneEdit::default());
    assert!(e.steps().is_none());
    e.before.target.plate = None;
    assert!(!e.before.target.supported());
    e.before.target.plate = Some(9);
    assert!(!e.before.target.supported());
}
#[test]
fn live_lighting_touches_only_visible_changed_zones_and_only_after_backup() {
    for plate in [None, Some(12), Some(6), Some(2), Some(0)] {
        let mut e = edit(plate);
        e.changes[0].level = plate.is_none().then_some(21);
        e.changes[1] = ZoneEdit::default();
        let mut fake = Fake { state: e.before.clone(), writes: vec![], fault: Fault::None, fail_at: 0 };
        let saved = Cell::new(false);
        e.checked(
            &mut |q| {
                assert!(q.report()[7] & 128 != 0 || saved.get());
                fake.call(q)
            },
            || {
                assert!(!saved.replace(true));
                Ok(())
            },
        )
        .unwrap();
        let mut expected = vec![(2, 1)];
        if let Some(led) = match plate {
            None => Some(10),
            Some(12) => Some(5),
            _ => None,
        } {
            expected.push((2, led));
            if plate.is_none() {
                expected.push((4, led));
            }
        }
        assert_eq!(fake.writes, expected);
        assert_eq!(fake.state.stored, e.before.stored);
        e.before = fake.state;
        assert!(e.steps().is_none());
    }
}
#[test]
fn live_lighting_rechecks_after_backup_and_stops_on_first_mismatch() {
    for e in [edit(Some(12)), edit(Some(6)), edit(Some(2)), edit(Some(0)), edit(None)] {
        for fault in [
            Fault::NoAck,
            Fault::NoChange,
            Fault::OtherZone,
            Fault::Stored,
            Fault::Profile,
            Fault::Plate,
            Fault::Identity,
        ] {
            if fault == Fault::Plate && e.before.target.plate.is_none() {
                continue;
            }
            for fail_at in 1..=e.steps().unwrap().len() {
                let mut fake = Fake { state: e.before.clone(), writes: vec![], fault, fail_at };
                assert!(e.checked(&mut |q| fake.call(q), || Ok(())).is_err());
                assert_eq!(fake.writes.len(), fail_at);
            }
        }
    }
    let e = edit(Some(12));
    for failure in ["disk", "before", "after", "plate", "profile", "serial"] {
        let mut fake = Fake {
            state: e.before.clone(),
            writes: vec![],
            fault: match failure {
                "plate" => Fault::Plate,
                "profile" => Fault::Profile,
                "serial" => Fault::Identity,
                _ => Fault::None,
            },
            fail_at: 0,
        };
        let saved = Cell::new(false);
        assert!(
            e.checked(
                &mut |q| {
                    if failure == "before" || (failure == "after" && saved.get()) {
                        fake.state.live[1].level = 0
                    }
                    fake.call(q)
                },
                || {
                    saved.set(true);
                    if failure == "disk" { Err("disk".into()) } else { Ok(()) }
                }
            )
            .is_err()
        );
        assert_eq!(saved.get(), matches!(failure, "disk" | "after"));
        assert!(fake.writes.is_empty());
    }
}

#[test]
fn live_lighting_naga_levels_round_trip_independently_on_the_receiver() {
    // Measured on 00e8 with profile 5, one zone at a time.
    for (plate, index, led) in [(6, 0, 1), (6, 1, 4)] {
        let mut state = sample(Some(plate));
        state.live[0].level = 84;
        let mut fake = Fake { state: state.clone(), writes: vec![], fault: Fault::None, fail_at: 0 };
        for level in [128, 84] {
            let mut changes = vec![ZoneEdit::default(); state.live.len()];
            changes[index].level = Some(level);
            let e = LightingEdit { before: fake.state.clone(), changes };
            e.checked(&mut |q| fake.call(q), || Ok(())).unwrap();
            let mut expected = state.clone();
            expected.live[index].level = level;
            assert_eq!(fake.state, expected);
        }
        assert_eq!(fake.writes, [(4, led), (4, led)]);
    }
}
