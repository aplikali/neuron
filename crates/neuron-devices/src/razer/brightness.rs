//! Receiver measurements on 2026-12-21 (00ab, 00e8). Selector zero addresses
//! the current lighting. Selector one on the Naga changed a separate bank
//! while profile five was active. Effect replies always start with zero.
//! The live zone IDs below were confirmed visually with static FF0080.
//! [OpenSnek observations](https://github.com/gh123man/OpenSnek/blob/9fc182bc7f5953020f9377523cdb5b2385e5149e/captures/usb/2026-10-17-naga-v3-pro/README.md#lighting)
//! and [probe log](https://github.com/gh123man/OpenSnek/blob/9fc182bc7f5953020f9377523cdb5b2385e5149e/captures/usb/2026-10-17-naga-v3-pro/probe-log.txt#L361-L384).
//!
//! Stored Basilisk V3 Pro 00aa/00ab brightness uses the numbered bank.
//! Brightness on 00ab differed between banks 1 and 3. Do not hardcode VARSTORE.
//! [Bank observations](https://github.com/gh123man/OpenSnek/blob/9fc182bc7f5953020f9377523cdb5b2385e5149e/docs/protocol/USB_PROTOCOL.md#L535-L563)
//! and [zone format](https://github.com/gh123man/OpenSnek/blob/9fc182bc7f5953020f9377523cdb5b2385e5149e/docs/protocol/USB_PROFILE_CRUD_SPEC.md#L340-L357).
use super::report::{Command, REPORT_LEN, Reply, Status, TRANSACTION_ID, commands};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Wheel = 0x01,
    Logo = 0x04,
    Plate12 = 0x05,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BasiliskZone {
    Wheel = 0x01,
    Logo = 0x04,
    Underglow = 0x0a,
}

/// Only a confirmed static effect has a single RGB color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Static([u8; 3]),
    Off,
    Breathing,
    Spectrum,
    Wave,
    Reactive,
    Other,
}

impl BasiliskZone {
    /// [Receiver observations](https://github.com/gh123man/OpenSnek/blob/9fc182bc7f5953020f9377523cdb5b2385e5149e/docs/protocol/USB_PROTOCOL.md#L591-L596).
    /// This helper displays the effective bank. The response has no bank echo.
    /// The separate review reads both banks and checks the full frame again.
    pub fn effect(self, reply: &Reply) -> Option<Effect> {
        effect(Query::ActiveEffect(self), reply)
    }
}

impl Zone {
    pub fn effect(self, reply: &Reply) -> Option<Effect> {
        effect(Query::NagaEffect(self), reply)
    }
}

/// Classify only the documented [effect layouts](https://github.com/gh123man/OpenSnek/blob/9fc182bc7f5953020f9377523cdb5b2385e5149e/docs/protocol/USB_PROTOCOL.md#L572-L596).
/// Animated effects never supply an importable color, even when they contain RGB bytes.
fn effect(query: Query, reply: &Reply) -> Option<Effect> {
    let cmd = query.command();
    if reply.transaction_id != TRANSACTION_ID
        || reply.status != Status::Ok
        || !reply.answers(&cmd)
        || reply.size != cmd.size
        || reply.args[0] != 0
        || reply.args[1] != cmd.args[1]
    {
        return None;
    }
    decode_effect(reply.payload()?[2..].try_into().ok()?)
}

pub fn decode_effect(params: [u8; 10]) -> Option<Effect> {
    match params {
        [1, 0, 0, 1, r, g, b, 0, 0, 0] => Some(Effect::Static([r, g, b])),
        [1, ..] => None,
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0] => Some(Effect::Off),
        [2, 0, 0, 0, 0, 0, 0, 0, 0, 0] | [2, 1, 0, 1, _, _, _, 0, 0, 0] | [2, 2, 0, 2, ..] => Some(Effect::Breathing),
        [3, 0, 0, 0, 0, 0, 0, 0, 0, 0] | [3, 1, 40, 1, 0, 255, 0, 0, 255, 0] => Some(Effect::Spectrum),
        [4, 1 | 2, 0x28, 0, 0, 0, 0, 0, 0, 0] => Some(Effect::Wave),
        [5, 0, 1..=4, 1, _, _, _, 0, 0, 0] => Some(Effect::Reactive),
        _ => Some(Effect::Other),
    }
}

/// The only requests used during an inspection, including identity checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Query {
    Serial,
    Plate,
    Brightness(Zone),
    ActiveProfile,
    ActiveEffect(BasiliskZone),
    NagaEffect(Zone),
    Basilisk { profile: u8, zone: BasiliskZone },
}

impl Query {
    fn command(self) -> Command {
        match self {
            Self::Serial => commands::serial(),
            Self::Plate => commands::naga_plate(),
            Self::ActiveProfile => commands::active_profile(),
            Self::NagaEffect(zone) => Command::new(0x0f, 0x82, 12, &[0, zone as u8]),
            Self::ActiveEffect(zone) => Command::new(0x0f, 0x82, 12, &[0, zone as u8]),
            Self::Basilisk { profile, zone } => Command::new(0x0f, 0x84, 3, &[profile, zone as u8, 0]),
            Self::Brightness(zone) => Command::new(0x0f, 0x84, 3, &[0, zone as u8, 0]),
        }
    }

    pub fn report(self) -> [u8; REPORT_LEN] {
        self.command().to_report(TRANSACTION_ID)
    }

    /// One request can produce several intermediate or stale feature reports.
    /// Bound reads as in RazerControl::call, without ever resending the request.
    pub fn answer(self, reports: impl IntoIterator<Item = [u8; REPORT_LEN]>) -> Option<Reply> {
        Transfer::from(self).answer(reports)
    }
}

/// A lighting transfer can only write the effective bank, never a numbered profile.
pub struct Transfer(Command);

impl From<Query> for Transfer {
    fn from(query: Query) -> Self {
        Self(query.command())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Led {
    Wheel = 1,
    Logo = 4,
    Plate = 5,
    Base = 10,
}

pub fn fixed([r, g, b]: [u8; 3]) -> [u8; 10] {
    [1, 0, 0, 1, r, g, b, 0, 0, 0]
}

impl Led {
    pub fn level(self, bank: u8) -> Transfer {
        Transfer(Command::new(15, 0x84, 3, &[bank, self as u8, 0]))
    }
    // 00ab profile 3 and 00e8 profile 5 still returned spectrum after the
    // same zones read back pink on bank 0. Both responses start with zero.
    pub fn effect(self, bank: u8) -> Transfer {
        Transfer(Command::new(15, 0x82, 12, &[bank, self as u8]))
    }
    pub fn set_level(self, value: u8) -> Transfer {
        Transfer(Command::new(15, 4, 3, &[0, self as u8, value]))
    }
    pub fn set_color(self, [r, g, b]: [u8; 3]) -> Transfer {
        Transfer(Command::new(15, 2, 9, &[0, self as u8, 1, 0, 0, 1, r, g, b]))
    }
}

impl Transfer {
    pub fn report(&self) -> [u8; REPORT_LEN] {
        self.0.to_report(TRANSACTION_ID)
    }
    pub fn answer(&self, reports: impl IntoIterator<Item = [u8; REPORT_LEN]>) -> Option<Reply> {
        let cmd = &self.0;
        for report in reports.into_iter().take(20) {
            let reply = Reply::parse(&report)?;
            if report[2..5] != [0; 3] || report[89] != 0 {
                return None;
            }
            if reply.transaction_id != TRANSACTION_ID || !reply.answers(cmd) {
                continue;
            }
            match reply.status {
                Status::New | Status::Busy => continue,
                Status::Ok if reply.size == cmd.size => {}
                _ => return None,
            }
            // Replies for different zones of the same kind share a command ID.
            if !cmd.is_read() {
                return (reply.payload()? == cmd.args).then_some(reply);
            }
            if cmd.class == 15 {
                let echo = if cmd.id == 0x82 { 0 } else { cmd.args[0] };
                if reply.args[0] != echo {
                    return None;
                }
                if reply.args[1] != cmd.args[1] {
                    continue;
                }
            }
            return Some(reply);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::super::report::checksum;
    use super::*;

    #[test]
    fn receiver_effects_differ_by_requested_bank_despite_identical_zero_prefixes() {
        // Dec 21 receiver probes, after the visually confirmed live edits.
        for (led, slot, saved, live) in [
            (Led::Wheel, 3, 0, 84),
            (Led::Logo, 3, 0, 84),
            (Led::Base, 3, 0, 84),
            (Led::Wheel, 5, 84, 84),
            (Led::Logo, 5, 84, 84),
            (Led::Plate, 5, 84, 21),
        ] {
            let id = led as u8;
            for (bank, level, payload, expected) in [
                (slot, saved, [0, id, 3, 1, 40, 1, 0, 255, 0, 0, 255, 0], Effect::Spectrum),
                (0, live, [0, id, 1, 0, 0, 1, 255, 0, 128, 0, 0, 0], Effect::Static([255, 0, 128])),
            ] {
                let op = led.effect(bank);
                assert_eq!(&op.report()[5..10], &[12, 15, 0x82, bank, id]);
                let mut reply = [0; REPORT_LEN];
                reply[..8].copy_from_slice(&[2, 31, 0, 0, 0, 12, 15, 0x82]);
                reply[8..20].copy_from_slice(&payload);
                reply[88] = checksum(&reply);
                let read = op.answer([reply]).unwrap();
                assert_eq!(decode_effect(read.args[2..12].try_into().unwrap()), Some(expected));
                let op = led.level(bank);
                let mut reply = op.report();
                reply[0] = 2;
                reply[8..11].copy_from_slice(&[bank, id, level]);
                reply[88] = checksum(&reply);
                assert_eq!(op.answer([reply]).unwrap().args[2], level);
            }
        }
    }

    #[test]
    fn measured_live_writes_require_exact_echoes_and_never_target_a_slot() {
        for (led, id) in [(Led::Wheel, 1), (Led::Logo, 4), (Led::Plate, 5), (Led::Base, 10)] {
            for (op, bytes) in [
                (led.set_color([255, 0, 128]), vec![9, 15, 2, 0, id, 1, 0, 0, 1, 255, 0, 128]),
                (led.set_level(84), vec![3, 15, 4, 0, id, 84]),
            ] {
                let mut packet = op.report();
                assert_eq!(&packet[5..5 + bytes.len()], bytes);
                packet[0] = 2;
                assert!(op.answer([packet]).is_some());
                for i in 0..5 + bytes.len() {
                    let mut bad = packet;
                    bad[i] ^= 1;
                    bad[88] = checksum(&bad);
                    assert!(op.answer([bad]).is_none());
                }
            }
        }
        assert_eq!(decode_effect([3, 1, 40, 1, 0, 255, 0, 0, 255, 0]), Some(Effect::Spectrum));
    }

    #[test]
    fn basilisk_colors_read_only_the_effective_bank_and_exact_static_shape() {
        use BasiliskZone::*;
        for (zone, id) in [(Wheel, 1), (Logo, 4), (Underglow, 10)] {
            let query = Query::ActiveEffect(zone);
            let mut r = query.report();
            assert_eq!(r[..10], [0, 0x1f, 0, 0, 0, 12, 0x0f, 0x82, 0, id]);
            assert_eq!(r[10..88], [0; 78]);
            r[0] = 2;
            r[10] = 1;
            r[13] = 1;
            for rgb in [[0, 0, 0], [255, 255, 255], [3, 213, 127]] {
                r[14..17].copy_from_slice(&rgb);
                r[88] = checksum(&r);
                assert_eq!(zone.effect(&query.answer([r]).unwrap()), Some(Effect::Static(rgb)));
            }
            for i in [0, 1, 5, 6, 7, 8, 9, 11, 12, 13, 17, 18, 19, 88, 89] {
                let mut bad = r;
                bad[i] ^= 1;
                if i != 88 {
                    bad[88] = checksum(&bad);
                }
                assert_eq!(query.answer([bad]).and_then(|v| zone.effect(&v)), None, "index {i}");
            }
            for kind in [0, 2, 3, 4, 5, 0xff] {
                r[10] = kind;
                r[88] = checksum(&r);
                assert_eq!(zone.effect(&query.answer([r]).unwrap()), Some(Effect::Other));
            }
        }
    }

    #[test]
    fn naga_effect_requires_the_expected_reply_selector_zone_and_exact_static_shape() {
        for (zone, id) in [(Zone::Wheel, 1), (Zone::Logo, 4), (Zone::Plate12, 5)] {
            let query = Query::NagaEffect(zone);
            let request = query.report();
            assert_eq!(request[..10], [0, 0x1f, 0, 0, 0, 12, 0x0f, 0x82, 0, id]);
            assert_eq!(request[10..88], [0; 78]);
            let mut good = [0; REPORT_LEN];
            good[..20].copy_from_slice(&[2, 0x1f, 0, 0, 0, 12, 0x0f, 0x82, 0, id, 1, 0, 0, 1, 0x20, 0, 255, 0, 0, 0]);
            good[88] = checksum(&good);
            let mut delayed = good;
            delayed[9] = if id == 1 { 4 } else { 1 };
            delayed[88] = checksum(&delayed);
            let r = query.answer([request, delayed, good]).unwrap();
            assert_eq!(zone.effect(&r), Some(Effect::Static([0x20, 0, 255])));
            assert_eq!(zone.effect(&Reply::parse(&delayed).unwrap()), None);
            for i in [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 11, 12, 13, 17, 18, 19, 88, 89] {
                let mut bad = good;
                bad[i] ^= 1;
                if i != 88 {
                    bad[88] = checksum(&bad);
                }
                assert_eq!(query.answer([bad]).and_then(|v| zone.effect(&v)), None, "index {i}");
            }
        }
    }

    #[test]
    fn known_effects_require_matching_parameters_and_never_expose_animated_colors() {
        use Effect::*;
        for (params, expected) in [
            ([0, 0, 0, 0, 0, 0, 0, 0, 0, 0], Off),
            ([2, 0, 0, 0, 0, 0, 0, 0, 0, 0], Breathing),
            ([2, 1, 0, 1, 0, 240, 2, 0, 0, 0], Breathing),
            ([2, 2, 0, 2, 255, 0, 0, 0, 0, 255], Breathing),
            ([3, 0, 0, 0, 0, 0, 0, 0, 0, 0], Spectrum),
            ([4, 1, 0x28, 0, 0, 0, 0, 0, 0, 0], Wave),
            ([4, 2, 0x28, 0, 0, 0, 0, 0, 0, 0], Wave),
            ([5, 0, 4, 1, 42, 18, 255, 0, 0, 0], Reactive),
            ([0, 0, 0, 0, 1, 2, 3, 4, 5, 6], Other),
            ([2, 1, 0, 2, 1, 2, 3, 0, 0, 0], Other),
            ([3, 0, 0, 1, 0, 0, 0, 0, 0, 0], Other),
            ([4, 3, 0x28, 0, 0, 0, 0, 0, 0, 0], Other),
            ([5, 0, 5, 1, 1, 2, 3, 0, 0, 0], Other),
            ([0xff, 0, 0, 0, 0, 0, 0, 0, 0, 0], Other),
        ] {
            for q in [Query::NagaEffect(Zone::Plate12), Query::ActiveEffect(BasiliskZone::Underglow)] {
                let mut packet = q.report();
                packet[0] = 2;
                packet[8] = 0;
                packet[10..20].copy_from_slice(&params);
                packet[88] = checksum(&packet);
                assert_eq!(effect(q, &q.answer([packet]).unwrap()), Some(expected));
            }
        }
    }

    #[test]
    fn basilisk_brightness_requires_the_numbered_bank_and_zone() {
        use BasiliskZone::*;
        for profile in 1..=5 {
            for (zone, led) in [(Wheel, 1), (Logo, 4), (Underglow, 10)] {
                let q = Query::Basilisk { profile, zone };
                let mut packet = q.report();
                assert_eq!(&packet[..11], &[0, 0x1f, 0, 0, 0, 3, 0x0f, 0x84, profile, led, 0]);
                packet[0] = 2;
                packet[10] = 0x60;
                packet[88] = checksum(&packet);
                assert_eq!(q.answer([packet]).unwrap().args[2], 0x60);
                for (i, bad) in [(8, 0), (8, profile % 5 + 1), (9, 5)] {
                    let mut other = packet;
                    other[i] = bad;
                    other[88] = checksum(&other);
                    assert!(q.answer([other]).is_none());
                }
            }
        }
    }

    #[test]
    fn naga_brightness_receiver_examples() {
        for (zone, led) in [(Zone::Wheel, 1), (Zone::Logo, 4), (Zone::Plate12, 5)] {
            let query = Query::Brightness(zone);
            let mut packet = [0; REPORT_LEN];
            packet[..11].copy_from_slice(&[0, 0x1f, 0, 0, 0, 3, 0x0f, 0x84, 0, led, 0]);
            packet[88] = checksum(&packet);
            assert_eq!(query.report(), packet);
            for byte in [0x55, 0, 0xff] {
                packet[0] = 2;
                packet[10] = byte;
                packet[88] = checksum(&packet);
                assert_eq!(query.answer([packet]).unwrap().payload(), Some([0, led, byte].as_slice()));
            }
        }
    }

    #[test]
    fn naga_brightness_waits_for_the_requested_zone_without_accepting_stale_values() {
        let logo = Query::Brightness(Zone::Logo);
        let new = logo.report();
        let mut busy = new;
        busy[0] = 1;
        let mut previous = Query::Plate.report();
        previous[0] = 2;
        let mut wheel = Query::Brightness(Zone::Wheel).report();
        wheel[0] = 2;
        let mut good = new;
        good[0] = 2;
        good[10] = 85;
        good[88] = checksum(&good);
        let mut reports = [new, busy, previous, wheel, good, busy].into_iter();
        assert_eq!(logo.answer(&mut reports).unwrap().args[2], 85);
        assert_eq!(reports.len(), 1);
        let mut delayed = [busy; 21];
        delayed[20] = good;
        let mut reports = delayed.into_iter();
        assert!(logo.answer(&mut reports).is_none());
        assert_eq!(reports.len(), 1);
        delayed[19] = good;
        assert!(logo.answer(delayed).is_some());
        for status in [3, 4, 5, 0xff] {
            let mut failed = busy;
            failed[0] = status;
            let mut reports = [failed, good].into_iter();
            assert!(logo.answer(&mut reports).is_none());
            assert_eq!(reports.len(), 1);
        }
    }

    #[test]
    fn naga_brightness_rejects_late_or_malformed_replies() {
        let query = Query::Brightness(Zone::Wheel);
        let mut good = query.report();
        good[0] = 2;
        assert!(Query::Brightness(Zone::Logo).answer([good]).is_none());
        for (i, byte) in [
            (0, 0),
            (0, 1),
            (0, 3),
            (0, 4),
            (0, 5),
            (1, 0),
            (2, 1),
            (3, 1),
            (4, 1),
            (5, 2),
            (5, 4),
            (5, 81),
            (6, 0),
            (7, 4),
            (8, 1),
            (9, 5),
            (89, 1),
        ] {
            let mut bad = good;
            bad[i] = byte;
            bad[88] = checksum(&bad);
            assert!(query.answer([bad]).is_none(), "{i}: {byte}");
        }
        good[88] ^= 1;
        assert!(query.answer([good]).is_none());
    }
}
