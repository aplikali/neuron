//! Global settings and live wheel actions use the same checked exchange.
//! Only the settings panel can change the stored preferences.
use crate::{DeviceKind, DeviceStatus, config::Config, onboard, units};
use hidapi::HidApi;
use neuron_core::WheelMode;
use neuron_devices::razer::{
    mouse::Setting,
    report::{Command, Reply, commands, decode},
};

const STALE: &str = "La souris ou ses réglages ont changé. Actualise avec ⌘R.";
const UNCERTAIN: &str = "Réglage non confirmé. Vérifie la souris avec ⌘R avant de réessayer.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MouseEdit {
    pub unit: String,
    pub address: String,
    pub active: u8,
    pub setting: Setting,
    pub before: u16,
    pub after: u16,
}

fn product(address: &str) -> Option<u16> {
    match units::split_address(address)? {
        ("1532:00ab", Some(1..)) => Some(0xab),
        ("1532:00aa", Some(1..)) => Some(0xaa),
        ("1532:00e8", Some(1..)) => Some(0xe8),
        _ => None,
    }
}

impl DeviceStatus {
    pub fn can_edit_mouse(&self) -> bool {
        self.kind == Some(DeviceKind::Mouse)
            && !self.bluetooth
            && !self.asleep
            && self.error.is_none()
            && units::read_by_serial(self)
            && product(&self.address()).is_some()
    }

    pub fn can_set_wheel(&self) -> bool {
        self.can_edit_mouse() && self.mouse_settings.contains_key(&Setting::Wheel)
    }
}

type Call<'a> = dyn FnMut(Command) -> Result<Reply, String> + 'a;

fn read(call: &mut Call<'_>, unit: &str, pid: u16, setting: Setting) -> Result<(u8, u16), String> {
    let reply = call(commands::serial())?;
    let serial = decode::serial(&reply);
    if reply.payload().is_none_or(|p| !p.starts_with(serial.as_bytes()))
        || units::razer_unit(&serial).as_deref() != Some(unit)
    {
        return Err(STALE.into());
    }
    let profile = call(commands::active_profile())?;
    let Some(&[active @ 1..=5]) = profile.payload() else { return Err(STALE.into()) };
    let mut get = |key: Setting| -> Result<u16, String> {
        key.decode(pid, &call(key.get(pid).ok_or(STALE)?)?).ok_or_else(|| STALE.into())
    };
    if setting == Setting::SmartReel && get(Setting::Wheel)? != 0 {
        return Err("Repasse en mode cranté avant de régler Smart-Reel.".into());
    }
    Ok((active, get(setting)?))
}

impl MouseEdit {
    pub fn valid(&self) -> bool {
        self.unit.starts_with("razer:")
            && (1..=5).contains(&self.active)
            && self.before != self.after
            && product(&self.address).and_then(|pid| self.setting.set(pid, self.after)).is_some()
    }

    pub(crate) fn run(&self, api: &HidApi, config: &Config) -> Result<(), String> {
        if !self.valid() {
            return Err(STALE.into());
        }
        let control = onboard::open(api, &self.address)?;
        self.checked(&mut |cmd| control.call(&cmd, u32::from(cmd.is_read())).map_err(onboard::text), || {
            let body = serde_json::json!({"device":self.unit,"address":self.address,"active_profile":self.active,
                 "setting":self.setting,"before":self.before,"requested":self.after});
            config
                .save_backup("razer-mouse", &body.to_string())
                .map(drop)
                .map_err(|e| format!("Sauvegarde du réglage impossible. {e}"))
        })
    }

    fn checked(&self, call: &mut Call<'_>, backup: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        let pid = product(&self.address).ok_or(STALE)?;
        let current = |call: &mut Call<'_>| read(call, &self.unit, pid, self.setting);
        if !self.valid() || current(call)? != (self.active, self.before) {
            return Err(STALE.into());
        }
        backup()?;
        if current(call)? != (self.active, self.before) {
            return Err(STALE.into());
        }
        self.write_verified(call, pid, |_| {})
    }

    fn write_verified(&self, call: &mut Call<'_>, pid: u16, observed: impl FnOnce(u16)) -> Result<(), String> {
        let command = self.setting.set(pid, self.after).ok_or(STALE)?;
        // A Naga can acknowledge a rapid switch without applying it. Never replay a write.
        let ack = call(command).is_ok();
        let actual = read(call, &self.unit, pid, self.setting).map_err(|_| UNCERTAIN)?;
        // The reply to the fresh read is useful even when the acknowledgement was lost.
        observed(actual.1);
        if !ack || actual != (self.active, self.after) {
            return Err(UNCERTAIN.into());
        }
        Ok(())
    }
}

pub(crate) fn wheel(
    api: &HidApi,
    unit: &str,
    address: &str,
    mode: WheelMode,
    observed: impl FnOnce(u16),
) -> Result<(), String> {
    if product(address).is_none() || !unit.starts_with("razer:") {
        return Err(STALE.into());
    }
    let control = onboard::open(api, address)?;
    live_mode(
        &mut |cmd| control.call(&cmd, u32::from(cmd.is_read())).map_err(onboard::text),
        unit,
        address,
        mode,
        observed,
    )
}

fn live_mode(
    call: &mut Call<'_>,
    unit: &str,
    address: &str,
    mode: WheelMode,
    observed: impl FnOnce(u16),
) -> Result<(), String> {
    let setting = Setting::Wheel;
    let pid = product(address).ok_or(STALE)?;
    let (active, before) = read(call, unit, pid, setting)?;
    let after = match mode {
        WheelMode::Tactile => 0,
        WheelMode::FreeSpin => 1,
        WheelMode::Toggle => 1 - before,
    };
    if after == before {
        observed(before);
        return Ok(());
    }
    // Like a DPI step, this only touches selector 0. No profile write or disk I/O per press.
    MouseEdit { unit: unit.into(), address: address.into(), active, setting, before, after }
        .write_verified(call, pid, observed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use neuron_devices::razer::report::{ARGS_LEN, Status};
    use std::cell::Cell;

    fn reply(command: Command, bytes: &[u8]) -> Result<Reply, String> {
        let mut args = [0; ARGS_LEN];
        args[..bytes.len()].copy_from_slice(bytes);
        Ok(Reply {
            class: command.class,
            id: command.id,
            args,
            size: bytes.len() as u8,
            status: Status::Ok,
            transaction_id: 31,
        })
    }

    #[test]
    fn mouse_settings_back_up_once_and_verify_even_after_a_lost_ack() {
        for failure in ["none", "changed", "backup", "serial", "profile", "ack", "ignored"] {
            let saved = Cell::new(false);
            let mut writes = 0;
            let mut verified = false;
            let edit = MouseEdit {
                unit: "razer:MOUSE".into(),
                address: "1532:00ab@a".into(),
                active: 3,
                setting: Setting::IdleMinutes,
                before: 15,
                after: 10,
            };
            let result = edit.checked(
                &mut |q| {
                    let data: &[u8] = match (q.class, q.id) {
                        (0, 0x82) if saved.get() && failure == "serial" => b"OTHER",
                        (0, 0x82) => b"MOUSE",
                        (5, 0x84) if saved.get() && failure == "profile" => &[1],
                        (5, 0x84) => &[3],
                        (7, 0x83) if writes > 0 => {
                            verified = true;
                            if failure == "ignored" { &[3, 132] } else { &[2, 88] }
                        }
                        (7, 0x83) if saved.get() && failure == "changed" => &[1, 44],
                        (7, 0x83) => &[3, 132],
                        (7, 3) => {
                            assert!(saved.get());
                            writes += 1;
                            assert_eq!(q.args, [2, 88]);
                            if failure == "ack" {
                                return Err("timeout".into());
                            }
                            &[]
                        }
                        _ => panic!(),
                    };
                    reply(q, data)
                },
                || {
                    assert!(!saved.replace(true));
                    if failure == "backup" { Err("disk full".into()) } else { Ok(()) }
                },
            );
            assert_eq!(result.is_ok(), failure == "none");
            let sent = matches!(failure, "none" | "ack" | "ignored");
            assert_eq!(writes, usize::from(sent));
            assert_eq!(verified, sent);
        }
    }

    #[test]
    fn mouse_settings_wheel_preserves_the_observation_on_lost_ack() {
        for readable in [true, false] {
            let mut sent = false;
            let mut observed = None;
            let result = live_mode(
                &mut |q| match (q.class, q.id) {
                    (0, 0x82) => reply(q, b"MOUSE"),
                    (5, 0x84) => reply(q, &[5]),
                    (2, 0xb0) if sent && !readable => Err("timeout".into()),
                    (2, 0xb0) => reply(q, &[0, u8::from(sent)]),
                    (2, 0x30) => {
                        assert!(!sent);
                        sent = true;
                        Err("timeout".into())
                    }
                    _ => panic!(),
                },
                "razer:MOUSE",
                "1532:00e8@2",
                WheelMode::Toggle,
                |v| observed = Some(v),
            );
            assert_eq!(result, Err(UNCERTAIN.into()));
            assert_eq!(observed, readable.then_some(1));
        }
    }

    #[test]
    fn mouse_settings_wheel_uses_the_live_selector_and_only_writes_a_change() {
        for (port, id) in [("1532:00e8@2", 0xb0), ("1532:00ab@1", 0x94)] {
            let mut actual = 0;
            let mut writes = vec![];
            for mode in [WheelMode::Tactile, WheelMode::Toggle, WheelMode::FreeSpin, WheelMode::Tactile] {
                live_mode(
                    &mut |q| match (q.class, q.id) {
                        (0, 0x82) => reply(q, b"MOUSE"),
                        (5, 0x84) => reply(q, &[5]),
                        (2, n) if n == id => {
                            assert_eq!(q.args, [0]);
                            reply(q, &[0, actual])
                        }
                        (2, n) if n == id - 128 => {
                            assert_eq!(q.args[0], 0);
                            actual = q.args[1];
                            writes.push(actual);
                            reply(q, &[])
                        }
                        _ => panic!(),
                    },
                    "razer:MOUSE",
                    port,
                    mode,
                    |n| assert_eq!(n, u16::from(mode != WheelMode::Tactile)),
                )
                .unwrap();
            }
            assert_eq!(writes, [1, 0]);
        }
    }
}
