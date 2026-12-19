//! HyperSpeed round trips on 2026-12-18, Basilisk 00ab and Naga 00e8.
//! Mode is live (selector 0). Changing it left selector 1 untouched.
//! Smart-Reel and acceleration use selector 1. Power settings have no selector.
use super::{
    pid,
    report::{Command, Reply, Status},
};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Setting {
    Wheel,
    SmartReel,
    Acceleration,
    IdleMinutes,
    LowPowerPercent,
}
pub type Settings = BTreeMap<Setting, u16>;

impl Setting {
    pub const ALL: [Self; 5] =
        [Self::Wheel, Self::SmartReel, Self::Acceleration, Self::IdleMinutes, Self::LowPowerPercent];

    pub fn choices(self) -> &'static [u16] {
        match self {
            Self::IdleMinutes => &[1, 2, 3, 5, 10, 15],
            Self::LowPowerPercent => &[5, 10, 15, 20, 25, 30],
            _ => &[0, 1],
        }
    }

    /// A valid reading need not be a safe starting point for an edit. Power
    /// settings can also report values between the presets offered in the UI.
    pub fn can_change_from(self, before: u16) -> bool {
        match self {
            Self::Wheel | Self::SmartReel | Self::Acceleration => matches!(before, 0 | 1),
            Self::IdleMinutes | Self::LowPowerPercent => true,
        }
    }

    pub fn can_change(self, settings: &Settings) -> bool {
        settings.get(&self).is_some_and(|&n| self.can_change_from(n))
            && (self != Self::SmartReel || settings.get(&Self::Wheel) == Some(&0))
    }

    pub fn get(self, pid: u16) -> Option<Command> {
        if !matches!(pid, pid::BASILISK_V3_PRO_WIRELESS | pid::BASILISK_V3_PRO_WIRED | pid::NAGA_V3_PRO) {
            return None;
        }
        Some(match self {
            Self::Wheel => Command::new(2, if pid == pid::NAGA_V3_PRO { 0xb0 } else { 0x94 }, 2, &[0]),
            Self::SmartReel => Command::new(2, 0x97, 2, &[1]),
            Self::Acceleration => Command::new(2, 0x96, 2, &[1]),
            Self::IdleMinutes => Command::new(7, 0x83, 2, &[]),
            Self::LowPowerPercent => Command::new(7, 0x81, 1, &[]),
        })
    }

    pub fn decode(self, pid: u16, reply: &Reply) -> Option<u16> {
        let get = self.get(pid)?;
        if reply.status != Status::Ok || !reply.answers(&get) {
            return None;
        }
        match (self, reply.payload()?) {
            (Self::IdleMinutes, &[hi, lo]) => {
                let seconds = u16::from_be_bytes([hi, lo]);
                (seconds > 0 && seconds.is_multiple_of(60)).then_some(seconds / 60)
            }
            // Synapse Web Set Battery Critical Level rounds up to a byte.
            // Only accept exact round trips so a backup can reproduce the original.
            (Self::LowPowerPercent, &[raw]) => {
                let percent = u16::from(raw) * 100 / 255;
                (percent > 0 && threshold(percent) == raw).then_some(percent)
            }
            // OpenRazer #2904 (comment 5645847015) tested precision tactile
            // on selector 1. Its meaning on our independent live selector 0
            // is unconfirmed. Keep this receiver-only reading out of choices.
            (Self::Wheel, &[0, 2]) if pid == pid::NAGA_V3_PRO => Some(2),
            (Self::Wheel | Self::SmartReel | Self::Acceleration, &[selector, value @ 0..=1])
                if selector == get.args[0] =>
            {
                Some(value.into())
            }
            _ => None,
        }
    }

    pub fn set(self, pid: u16, value: u16) -> Option<Command> {
        if !self.choices().contains(&value) {
            return None;
        }
        let mut cmd = self.get(pid)?;
        cmd.id &= 0x7f;
        match self {
            Self::IdleMinutes => cmd.args = (value * 60).to_be_bytes().to_vec(),
            Self::LowPowerPercent => cmd.args.push(threshold(value)),
            _ => cmd.args.push(value as u8),
        }
        Some(cmd)
    }
}
fn threshold(percent: u16) -> u8 {
    (percent * 255).div_ceil(100) as u8
}

#[cfg(test)]
mod tests {
    use super::{Setting::*, *};
    use crate::razer::report::ARGS_LEN;

    #[test]
    fn mouse_settings_only_the_naga_live_wheel_accepts_two_as_read_only() {
        // Synthetic reply, deliberately separate from measured round trips.
        let mut r = Reply { class: 2, id: 0xb0, status: Status::Ok, size: 2, transaction_id: 31, args: [0; ARGS_LEN] };
        for pid in [0xe8, 0xaa, 0xab] {
            for setting in [Wheel, SmartReel, Acceleration] {
                let get = setting.get(pid).unwrap();
                r.id = get.id;
                r.args[0] = get.args[0];
                for n in 0..=u8::MAX {
                    r.args[1] = n;
                    let readable = n <= 1 || (pid == 0xe8 && setting == Wheel && n == 2);
                    assert_eq!(setting.decode(pid, &r), readable.then_some(n.into()));
                    assert_eq!(setting.set(pid, n.into()).is_some(), n <= 1);
                    assert_eq!(setting.can_change_from(n.into()), n <= 1);
                }
            }
        }
        for (class, id, size, selector, status) in [
            (2, 0xb0, 2, 1, Status::Ok),
            (2, 0xb0, 1, 0, Status::Ok),
            (2, 0xb0, 3, 0, Status::Ok),
            (2, 0x94, 2, 0, Status::Ok),
            (7, 0xb0, 2, 0, Status::Ok),
            (2, 0xb0, 2, 0, Status::Timeout),
        ] {
            r.args[..2].copy_from_slice(&[selector, 2]);
            assert_eq!(Wheel.decode(0xe8, &Reply { class, id, size, status, ..r }), None);
        }
    }

    #[test]
    fn mouse_settings_round_trip_measured_reports() {
        for (setting, pid, id, bytes, n) in [
            (Wheel, 0xab, 0x94, &[0, 1][..], 1),
            (Wheel, 0xe8, 0xb0, &[0, 0], 0),
            (SmartReel, 0xe8, 0x97, &[1, 1], 1),
            (Acceleration, 0xab, 0x96, &[1, 0], 0),
            (IdleMinutes, 0xab, 0x83, &[3, 132], 15),
            (IdleMinutes, 0xe8, 0x83, &[1, 44], 5),
            (LowPowerPercent, 0xab, 0x81, &[77], 30),
            (LowPowerPercent, 0xe8, 0x81, &[13], 5),
            (LowPowerPercent, 0xab, 0x81, &[64], 25),
            (LowPowerPercent, 0xe8, 0x81, &[26], 10),
        ] {
            let class = if matches!(setting, IdleMinutes | LowPowerPercent) { 7 } else { 2 };
            let mut r = Reply {
                class,
                id,
                status: Status::Ok,
                size: bytes.len() as u8,
                transaction_id: 31,
                args: [0; ARGS_LEN],
            };
            r.args[..bytes.len()].copy_from_slice(bytes);
            assert_eq!(setting.decode(pid, &r), Some(n));
            assert_eq!(setting.set(pid, n), Some(Command::new(class, id - 128, r.size, bytes)));
            r.size += 1;
            assert_eq!(setting.decode(pid, &r), None);
            r.size -= 1;
            r.args[0] = 0xff;
            r.args[1] = 0xff;
            if setting != LowPowerPercent {
                assert_eq!(setting.decode(pid, &r), None);
            }
            r.status = Status::Timeout;
            assert_eq!(setting.decode(pid, &r), None);
        }
        for setting in Setting::ALL {
            assert!(setting.get(0x02eb).is_none());
            assert!(setting.set(0xac, 1).is_none());
            assert!(setting.set(0xab, 65535).is_none());
        }
    }
}
