//! An editor request always names a stored profile, even while previewing
//! an inactive one. Never write the live table or switch profiles here.
#[cfg(unix)]
mod history;
#[cfg(unix)]
mod snapshots;

use crate::{ButtonActions, config::Config, dpi::Holds, onboard, units};
use hidapi::HidApi;
use neuron_devices::razer::{
    presets::{PresetEdit, Presets},
    report::{Command, Reply, commands, decode},
};

const STALE: &str = "La souris, le profil ou les paliers ont changé. Actualise avec ⌘R puis rouvre les paliers.";
const UNCERTAIN: &str = "Écriture non confirmée. Rouvre les paliers du profil avant de réessayer.";

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresetTarget {
    pub unit: String,
    pub address: String,
    pub active: u8,
    pub profile: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetBackup {
    pub timestamp: String,
    pub axes: Vec<(u16, u16)>,
}

/// A local profile for comparison only. Unknown actions carry no device data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MouseSnapshot {
    /// Original VID:PID, independent of the current port and transport.
    pub connection: String,
    /// Validated UTC filename component including its optional collision suffix.
    pub stamp_id: String,
    pub timestamp: String,
    pub buttons: Vec<ButtonActions>,
    /// Reconstructed from the stored selector and axes. Never use as an edit baseline.
    pub dpi: Presets,
}

// Local history requires directory-relative file opens without following links.
#[cfg(not(unix))]
impl Config {
    pub fn save_mouse_snapshot(&self, _: &PresetTarget, _: &[ButtonActions], _: &Presets) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    pub fn mouse_snapshots(&self, _: &PresetTarget, _: &[ButtonActions]) -> std::io::Result<Vec<MouseSnapshot>> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    pub fn preset_backups(&self, _: &PresetTarget, _: &Presets) -> std::io::Result<Vec<PresetBackup>> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
}

fn backup_name(connection: &str, profile: u8) -> String {
    format!("razer-{}-profile-{profile}-dpi", connection.replace(':', "-"))
}

impl PresetTarget {
    fn connections(&self) -> &'static [&'static str] {
        match units::connection(&self.address) {
            "1532:00aa" | "1532:00ab" => &["1532:00aa", "1532:00ab"],
            "1532:00e8" => &["1532:00e8"],
            _ => &[],
        }
    }

    pub fn supported(&self) -> bool {
        let Some((connection, Some(port @ 1..))) = units::split_address(&self.address) else { return false };
        !self.connections().is_empty()
            && units::address(connection, Some(port)) == self.address
            && self.unit.strip_prefix("razer:").and_then(units::razer_unit).as_ref() == Some(&self.unit)
            && (1..=5).contains(&self.profile)
            && (1..=5).contains(&self.active)
    }

    fn backup_name(&self) -> String {
        backup_name(units::connection(&self.address), self.profile)
    }

    pub(crate) fn run(
        &self,
        api: &HidApi,
        holds: &Holds,
        save: Option<(PresetEdit, Config)>,
    ) -> Result<Presets, String> {
        if !self.supported() {
            return Err(STALE.into());
        }
        if save.is_some() && holds.pending(&self.unit) {
            return Err("Termine le maintien des DPI et vérifie la sensibilité avant d’écrire.".into());
        }
        let control = onboard::open(api, &self.address)?;
        self.checked(
            save.as_ref().map(|(edit, _)| edit),
            |cmd| control.call(&cmd, 0).map_err(onboard::text),
            |table| {
                let body = serde_json::json!({
                    "device": self.unit, "address": self.address, "profile": self.profile,
                    "active_profile": self.active, "selected": table.selected(),
                    "dpi": table.axes().collect::<Vec<_>>(), "table": table.bytes()
                });
                save.as_ref()
                    .ok_or(STALE)?
                    .1
                    .save_backup(&self.backup_name(), &body.to_string())
                    .map(drop)
                    .map_err(|e| format!("Sauvegarde des paliers impossible. {e}"))
            },
        )
    }

    fn read(&self, call: &mut impl FnMut(Command) -> Result<Reply, String>) -> Result<Presets, String> {
        let serial = call(commands::serial())?;
        if serial.payload().is_none_or(|p| p.len() < decode::serial(&serial).len())
            || units::razer_unit(&decode::serial(&serial)).as_deref() != Some(&self.unit)
        {
            return Err(STALE.into());
        }
        let list = call(commands::profiles())?;
        // The Basilisk reports capacity 5 but only four bytes for slots 1, 3 and 5.
        let (capacity, slots) = decode::profiles(&list);
        if capacity != 5
            || list
                .payload()
                .is_none_or(|p| p.is_empty() || p[1..].iter().copied().filter(|n| *n != 0).ne(slots.iter().copied()))
            || !slots.contains(&self.profile)
            || !slots.contains(&self.active)
            || slots.iter().enumerate().any(|(i, n)| *n > capacity || slots[..i].contains(n))
        {
            return Err(STALE.into());
        }
        let reply = call(commands::dpi_stages(self.profile))?;
        let table = Presets::parse(self.profile, reply.payload().ok_or(STALE)?).ok_or(STALE)?;
        if call(commands::active_profile())?.payload().and_then(|p| p.first()) != Some(&self.active) {
            return Err(STALE.into());
        }
        Ok(table)
    }

    fn checked(
        &self,
        edit: Option<&PresetEdit>,
        mut call: impl FnMut(Command) -> Result<Reply, String>,
        backup: impl FnOnce(&Presets) -> Result<(), String>,
    ) -> Result<Presets, String> {
        let current = self.read(&mut call)?;
        let Some(edit) = edit else { return Ok(current) };
        if &current != edit.before() {
            return Err(STALE.into());
        }
        backup(&current)?;
        if self.read(&mut call)? != current {
            return Err(STALE.into());
        }
        // A timeout may already have committed the write. Never resend it.
        let acknowledged = call(edit.command()).is_ok();
        let actual = self.read(&mut call).map_err(|_| UNCERTAIN)?;
        if !acknowledged || &actual != edit.after() {
            return Err(UNCERTAIN.into());
        }
        Ok(actual)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use neuron_devices::razer::report::{ARGS_LEN, Status};
    use std::cell::Cell;

    fn target() -> PresetTarget {
        PresetTarget { unit: "razer:TEST123".into(), address: "1532:00ab@12345678".into(), active: 3, profile: 5 }
    }

    fn table() -> Presets {
        Presets::parse(5, &[5, 2, 2, 1, 1, 144, 1, 144, 0, 0, 2, 3, 32, 3, 32, 0, 0]).unwrap()
    }

    fn response(cmd: &Command, saved: &Presets) -> Reply {
        let data: &[u8] = match (cmd.class, cmd.id) {
            (0, 0x82) => b"TEST123",
            (5, 0x81) => &[5, 1, 3, 5],
            (5, 0x84) => &[3],
            (4, 0x86) => {
                assert_eq!(cmd.args, [5]);
                saved.bytes()
            }
            (4, 6) => &[],
            _ => panic!("unexpected command {cmd:?}"),
        };
        let mut args = [0; ARGS_LEN];
        args[..data.len()].copy_from_slice(data);
        Reply { status: Status::Ok, transaction_id: 1, class: cmd.class, id: cmd.id, size: data.len() as u8, args }
    }

    #[test]
    fn presets_preview_is_read_only_and_save_rechecks_after_backup() {
        let mut saved = table();
        let base = target()
            .checked(
                None,
                |cmd| {
                    assert!(cmd.is_read());
                    Ok(response(&cmd, &saved))
                },
                |_| panic!(),
            )
            .unwrap();
        let edit = base.edit(&[(450, 400), (800, 800)]).unwrap();
        let backed = Cell::new(false);
        let mut writes = 0;
        let result = target()
            .checked(
                Some(&edit),
                |cmd| {
                    if !cmd.is_read() {
                        assert!(backed.get());
                        writes += 1;
                        assert_eq!(cmd, edit.command());
                        saved = Presets::parse(5, &cmd.args).unwrap();
                    }
                    Ok(response(&cmd, &saved))
                },
                |before| {
                    assert_eq!(before, &base);
                    backed.set(true);
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(result, *edit.after());
        assert_eq!(writes, 1);
    }

    #[test]
    fn presets_fail_closed_on_stale_or_incomplete_reads_and_backup_failure() {
        let edit = table().edit(&[(450, 400), (800, 800)]).unwrap();
        for bad in [0x82, 0x81, 0x84, 0x86, 0] {
            let backed = Cell::new(false);
            let result = target().checked(
                Some(&edit),
                |cmd| {
                    assert!(cmd.is_read());
                    let mut reply = response(&cmd, &table());
                    if backed.get() && cmd.id == bad {
                        match bad {
                            0x82 => reply.args[0] = b'Z',
                            0x81 => reply.size = 3,
                            0x84 => reply.args[0] = 1,
                            0x86 => reply.args[8] = 42,
                            _ => unreachable!(),
                        }
                    }
                    Ok(reply)
                },
                |_| {
                    backed.set(true);
                    if bad == 0 { Err("disk full".into()) } else { Ok(()) }
                },
            );
            assert!(result.is_err() && backed.get());
        }
        let result = target().checked(
            Some(&edit),
            |cmd| {
                assert!(cmd.is_read());
                Ok(response(&cmd, edit.after()))
            },
            |_| panic!(),
        );
        assert!(result.is_err());
    }

    #[test]
    fn presets_do_not_retry_an_ambiguous_write_or_accept_a_mismatched_readback() {
        let edit = table().edit(&[(450, 400), (800, 800)]).unwrap();
        for timeout in [true, false] {
            let mut writes = 0;
            let mut verified = false;
            let result = target().checked(
                Some(&edit),
                |cmd| {
                    if !cmd.is_read() {
                        writes += 1;
                        if timeout {
                            return Err("timeout".into());
                        }
                    }
                    if cmd.id == 0x86 && writes == 1 {
                        verified = true;
                    }
                    Ok(response(&cmd, &table()))
                },
                |_| Ok(()),
            );
            assert_eq!(writes, 1);
            assert!(verified && result.is_err());
        }
    }
}
