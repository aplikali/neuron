//! Global backlight, measured on USB 02eb firmware 1.02 (2026-12-21).
//! See also https://github.com/openrazer/openrazer/pull/2980 for the two LED IDs.
//! Unlike the mice, 0F/82 echoes the bank and returns a variable length payload.
use super::{Command, commands, selected};
use crate::razer::report::{REPORT_LEN, Reply, Status, TRANSACTION_ID};

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize)]
pub enum Effect {
    Spectrum,
    Fixed([u8; 3]),
}

impl Effect {
    fn payload(self, bank: u8) -> Vec<u8> {
        match self {
            Self::Spectrum => vec![bank, 5, 3, 0, 0, 0],
            Self::Fixed([r, g, b]) => vec![bank, 5, 1, 0, 0, 1, r, g, b],
        }
    }

    pub fn decode(bank: u8, payload: &[u8]) -> Option<Self> {
        match payload {
            [p, 5, 3, 0, 0, 0] if *p == bank => Some(Self::Spectrum),
            [p, 5, 1, 0, 0, 1, r, g, b] if *p == bank => Some(Self::Fixed([*r, *g, *b])),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transfer {
    Firmware,
    Serial,
    Profile,
    Keymap,
    Editing,
    Level(u8),
    Effect(u8),
    SetLive(Effect),
}

impl Transfer {
    fn command(self) -> Command {
        match self {
            Self::Firmware => commands::firmware(),
            Self::Serial => commands::serial(),
            Self::Profile => commands::active_profile(),
            Self::Keymap => selected(commands::LIVE),
            Self::Editing => Command::new(2, 0xb7, 1, &[0]),
            Self::Level(bank) => Command::new(15, 0x84, 3, &[bank, 0, 0]),
            Self::Effect(bank) => Command::new(15, 0x82, 12, &[bank, 5]),
            Self::SetLive(effect) => {
                let args = effect.payload(commands::LIVE);
                Command::new(15, 2, args.len() as u8, &args)
            }
        }
    }

    pub fn report(self) -> [u8; REPORT_LEN] {
        self.command().to_report(TRANSACTION_ID)
    }

    pub fn answer(self, reports: impl IntoIterator<Item = [u8; REPORT_LEN]>) -> Option<Reply> {
        let cmd = self.command();
        for r in reports.into_iter().take(20) {
            let reply = Reply::parse(&r)?;
            if r[2..5] != [0; 3] || r[89] != 0 {
                return None;
            }
            if reply.transaction_id != TRANSACTION_ID || !reply.answers(&cmd) {
                continue;
            }
            match reply.status {
                Status::New | Status::Busy => continue,
                Status::Ok => {}
                _ => return None,
            }
            let bytes = reply.payload()?;
            let valid = match self {
                Self::SetLive(_) => bytes == cmd.args,
                Self::Effect(bank) => Effect::decode(bank, bytes).is_some(),
                Self::Level(bank) => matches!(bytes,[p,0,_] if *p==bank),
                Self::Keymap => super::selection(commands::LIVE, bytes).is_some(),
                _ => reply.size == cmd.size,
            };
            return valid.then_some(reply);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::razer::report::checksum;

    // Measured with profile and keymap 1. Only bank zero turned pink.
    fn captured(prefix: &[u8], xor: u8) -> [u8; REPORT_LEN] {
        let mut r = [0; REPORT_LEN];
        r[..prefix.len()].copy_from_slice(prefix);
        r[88] = xor;
        r
    }

    #[test]
    fn tartarus_light_round_trip() {
        let pink = Effect::Fixed([255, 0, 128]);
        for (request, prefix, xor) in [
            (Transfer::Level(0), &[2, 31, 0, 0, 0, 3, 15, 132, 0, 0, 255][..], 119),
            (Transfer::Level(1), &[2, 31, 0, 0, 0, 3, 15, 132, 1, 0, 255], 118),
            (Transfer::Effect(1), &[2, 31, 0, 0, 0, 6, 15, 130, 1, 5, 3, 0, 0, 0], 140),
            (Transfer::Effect(0), &[2, 31, 0, 0, 0, 6, 15, 130, 0, 5, 3, 0, 0, 0], 141),
            (Transfer::Effect(0), &[2, 31, 0, 0, 0, 9, 15, 130, 0, 5, 1, 0, 0, 1, 255, 0, 128], 254),
            (Transfer::SetLive(pink), &[2, 31, 0, 0, 0, 9, 15, 2, 0, 5, 1, 0, 0, 1, 255, 0, 128], 126),
            (Transfer::SetLive(Effect::Spectrum), &[2, 31, 0, 0, 0, 6, 15, 2, 0, 5, 3, 0, 0, 0], 13),
        ] {
            let mut r = captured(prefix, xor);
            assert!(request.answer([r]).is_some());
            if let Transfer::SetLive(_) = request {
                r[0] = 0;
                assert_eq!(request.report(), r);
            } else {
                assert_ne!(request.report()[7] & 128, 0);
            }
        }
    }

    #[test]
    fn tartarus_light_rejects_bad_frames_and_bounds_pending_reads() {
        let q = Transfer::Effect(0);
        let good = captured(&[2, 31, 0, 0, 0, 6, 15, 130, 0, 5, 3, 0, 0, 0], 141);
        for i in [0, 1, 2, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 88, 89] {
            let mut r = good;
            r[i] ^= 1;
            if i != 88 {
                r[88] = checksum(&r)
            }
            assert!(q.answer([r]).is_none());
        }
        let mut busy = good;
        busy[0] = 1;
        assert!(q.answer([busy, good]).is_some());
        assert!(q.answer(std::iter::repeat_n(busy, 20).chain([good])).is_none());
        let mut ack = Transfer::SetLive(Effect::Spectrum).report();
        ack[0] = 2;
        assert!(Transfer::SetLive(Effect::Fixed([0; 3])).answer([ack]).is_none());
    }
}
