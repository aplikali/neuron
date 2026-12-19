//! On the Naga V3 Pro receiver (1532:00e8), the first argument is an observed
//! constant. The returned byte has no assumed scale or profile association.
//! [OpenSnek observations](https://github.com/gh123man/OpenSnek/blob/main/captures/usb/2026-10-17-naga-v3-pro/README.md#lighting)
//! and [probe log](https://github.com/gh123man/OpenSnek/blob/main/captures/usb/2026-10-17-naga-v3-pro/probe-log.txt#L337-L352).
//!
//! Basilisk V3 Pro 00aa/00ab uses the numbered bank and a different third LED.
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
    Other,
}

impl BasiliskZone {
    /// [Receiver observations](https://github.com/gh123man/OpenSnek/blob/9fc182bc7f5953020f9377523cdb5b2385e5149e/docs/protocol/USB_PROTOCOL.md#L591-L596).
    /// The zero in byte 0 is not a stored bank echo. Only query the effective bank.
    pub fn effect(self, reply: &Reply) -> Option<Effect> {
        if reply.transaction_id != TRANSACTION_ID
            || reply.status != Status::Ok
            || !reply.answers(&Query::ActiveEffect(self).command())
        {
            return None;
        }
        match *reply.payload()? {
            [0, led, 1, 0, 0, 1, r, g, b, 0, 0, 0] if led == self as u8 => Some(Effect::Static([r, g, b])),
            [0, led, kind, ..] if led == self as u8 && kind != 1 && reply.size == 12 => Some(Effect::Other),
            _ => None,
        }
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
    Basilisk { profile: u8, zone: BasiliskZone },
}

impl Query {
    fn command(self) -> Command {
        match self {
            Self::Serial => commands::serial(),
            Self::Plate => commands::naga_plate(),
            Self::ActiveProfile => commands::active_profile(),
            Self::ActiveEffect(zone) => Command::new(0x0f, 0x82, 12, &[0, zone as u8]),
            Self::Basilisk { profile, zone } => Command::new(0x0f, 0x84, 3, &[profile, zone as u8, 0]),
            Self::Brightness(zone) => Command::new(0x0f, 0x84, 3, &[1, zone as u8, 0]),
        }
    }

    pub fn report(self) -> [u8; REPORT_LEN] {
        self.command().to_report(TRANSACTION_ID)
    }

    /// One request can produce several intermediate or stale feature reports.
    /// Bound reads as in RazerControl::call, without ever resending the request.
    pub fn answer(self, reports: impl IntoIterator<Item = [u8; REPORT_LEN]>) -> Option<Reply> {
        let cmd = self.command();
        for report in reports.into_iter().take(20) {
            let reply = Reply::parse(&report)?;
            if report[2..5] != [0; 3] || report[89] != 0 {
                return None;
            }
            if reply.transaction_id != TRANSACTION_ID || !reply.answers(&cmd) {
                continue;
            }
            match reply.status {
                Status::New | Status::Busy => continue,
                Status::Ok if reply.size == cmd.size => {}
                _ => return None,
            }
            // Replies for different zones of the same kind share a command ID.
            if matches!(self, Self::Brightness(_) | Self::Basilisk { .. } | Self::ActiveEffect(_)) {
                if reply.args[0] != cmd.args[0] {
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
            packet[..11].copy_from_slice(&[0, 0x1f, 0, 0, 0, 3, 0x0f, 0x84, 1, led, 0]);
            packet[88] = checksum(&packet);
            assert_eq!(query.report(), packet);
            for byte in [0x55, 0, 0xff] {
                packet[0] = 2;
                packet[10] = byte;
                packet[88] = checksum(&packet);
                assert_eq!(query.answer([packet]).unwrap().payload(), Some([1, led, byte].as_slice()));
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
            (8, 0),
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
