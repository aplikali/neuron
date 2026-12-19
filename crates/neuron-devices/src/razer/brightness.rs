//! Naga V3 Pro receiver (1532:00e8) only. The first argument is an observed
//! constant. The returned byte has no assumed scale or profile association.
//! [OpenSnek observations](https://github.com/gh123man/OpenSnek/blob/main/captures/usb/2026-10-17-naga-v3-pro/README.md#lighting)
//! and [probe log](https://github.com/gh123man/OpenSnek/blob/main/captures/usb/2026-10-17-naga-v3-pro/probe-log.txt#L337-L352).
use super::report::{Command, REPORT_LEN, Reply, Status, TRANSACTION_ID, commands};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Wheel = 0x01,
    Logo = 0x04,
    Plate12 = 0x05,
}

/// The only requests used during an inspection, including identity checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Query {
    Serial,
    Plate,
    Brightness(Zone),
}

impl Query {
    fn command(self) -> Command {
        match self {
            Self::Serial => commands::serial(),
            Self::Plate => commands::naga_plate(),
            Self::Brightness(zone) => Command::new(0x0f, 0x84, 3, &[1, zone as u8, 0]),
        }
    }

    pub fn report(self) -> [u8; REPORT_LEN] {
        self.command().to_report(TRANSACTION_ID)
    }

    pub fn answer(self, report: &[u8]) -> Option<Reply> {
        if report.len() != REPORT_LEN || report[2..5] != [0; 3] || report[89] != 0 {
            return None;
        }
        let reply = Reply::parse(report)?;
        let cmd = self.command();
        if reply.transaction_id != TRANSACTION_ID
            || reply.status != Status::Ok
            || !reply.answers(&cmd)
            || reply.size != cmd.size
        {
            return None;
        }
        // All three reads share a command ID. A late reply can belong to another zone.
        if let Self::Brightness(_) = self
            && reply.args[..2] != cmd.args[..2]
        {
            return None;
        }
        Some(reply)
    }
}

#[cfg(test)]
mod tests {
    use super::super::report::checksum;
    use super::*;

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
                assert_eq!(query.answer(&packet).unwrap().payload(), Some([1, led, byte].as_slice()));
            }
        }
    }

    #[test]
    fn naga_brightness_rejects_late_or_malformed_replies() {
        let query = Query::Brightness(Zone::Wheel);
        let mut good = query.report();
        good[0] = 2;
        assert!(query.answer(&good[..89]).is_none());
        assert!(Query::Brightness(Zone::Logo).answer(&good).is_none());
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
            assert!(query.answer(&bad).is_none(), "{i}: {byte}");
        }
        good[88] ^= 1;
        assert!(query.answer(&good).is_none());
    }
}
