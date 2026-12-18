//! Change only a known standard polling rate on the mouse shown in settings.
//! A receiver can stay on the same port when the paired mouse changes.
use crate::{config::Config, onboard, units};
use hidapi::HidApi;
use neuron_devices::razer::report::{Command, Reply, commands, decode};

const STALE: &str = "La souris, le profil ou la fréquence a changé. Actualise avec ⌘R avant de réessayer.";
const UNCERTAIN: &str = "Fréquence non confirmée. Vérifie la valeur avec ⌘R avant de réessayer.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PollingTarget {
    pub unit: String,
    pub address: String,
    pub active: u8,
    pub hz: u16,
}

impl PollingTarget {
    pub fn supported(&self) -> bool {
        matches!(units::split_address(&self.address), Some(("1532:00aa" | "1532:00ab" | "1532:00e8", Some(1..))))
            && self.unit.starts_with("razer:")
            && (1..=5).contains(&self.active)
            && commands::set_polling_rate(self.hz).is_some()
    }

    pub(crate) fn run(&self, api: &HidApi, hz: u16, config: &Config) -> Result<(), String> {
        let control = onboard::open(api, &self.address)?;
        self.checked(
            hz,
            |cmd| control.call(&cmd, u32::from(cmd.is_read())).map_err(onboard::text),
            || {
                let name = format!("razer-{}-polling", units::connection(&self.address).replace(':', "-"));
                let body = serde_json::json!({
                    "device": self.unit, "address": self.address, "active_profile": self.active,
                    "polling_hz": self.hz, "requested_hz": hz
                });
                config
                    .save_backup(&name, &body.to_string())
                    .map(drop)
                    .map_err(|e| format!("Sauvegarde de la fréquence impossible. {e}"))
            },
        )
    }

    fn read(&self, call: &mut impl FnMut(Command) -> Result<Reply, String>) -> Result<u16, String> {
        let serial = call(commands::serial())?;
        let id = decode::serial(&serial);
        if serial.payload().is_none_or(|p| !p.starts_with(id.as_bytes()))
            || units::razer_unit(&id).as_deref() != Some(&self.unit)
            || call(commands::active_profile())?.payload() != Some(&[self.active][..])
        {
            return Err(STALE.into());
        }
        decode::polling_rate_hz(&call(commands::polling_rate())?).ok_or(STALE.into())
    }

    fn checked(
        &self,
        hz: u16,
        mut call: impl FnMut(Command) -> Result<Reply, String>,
        backup: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        let command = commands::set_polling_rate(hz).ok_or(STALE)?;
        if !self.supported() || hz == self.hz || self.read(&mut call)? != self.hz {
            return Err(STALE.into());
        }
        backup()?;
        if self.read(&mut call)? != self.hz {
            return Err(STALE.into());
        }
        // The mouse may have applied the change even if the acknowledgement was lost.
        let acknowledged = call(command).is_ok();
        let actual = self.read(&mut call).map_err(|_| UNCERTAIN)?;
        if !acknowledged || actual != hz {
            return Err(UNCERTAIN.into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use neuron_devices::razer::report::{ARGS_LEN, Status};
    use std::cell::Cell;

    fn target() -> PollingTarget {
        PollingTarget { unit: "razer:MOUSE123".into(), address: "1532:00ab@02144140".into(), active: 3, hz: 1000 }
    }

    fn reply(command: &Command, bytes: &[u8]) -> Reply {
        let mut args = [0; ARGS_LEN];
        args[..bytes.len()].copy_from_slice(bytes);
        Reply {
            class: command.class,
            id: command.id,
            status: Status::Ok,
            transaction_id: 0x1f,
            size: bytes.len() as u8,
            args,
        }
    }

    #[test]
    fn polling_never_writes_with_stale_state_or_failed_backup() {
        for failure in ["first", "unit", "active", "rate", "missing", "backup"] {
            let backed = Cell::new(false);
            let result = target().checked(
                500,
                |cmd| {
                    assert!(cmd.is_read());
                    let fault = backed.get();
                    let data: &[u8] = match (cmd.class, cmd.id) {
                        (0, 0x82) if fault && failure == "unit" => b"OTHER456",
                        (0, 0x82) => b"MOUSE123",
                        (5, 0x84) if fault && failure == "active" => &[1],
                        (5, 0x84) => &[3],
                        (0, 0x85) if (fault && failure == "rate") || failure == "first" => &[8],
                        (0, 0x85) if fault && failure == "missing" => &[],
                        (0, 0x85) => &[1],
                        _ => panic!(),
                    };
                    Ok(reply(&cmd, data))
                },
                || {
                    assert_ne!(failure, "first");
                    backed.set(true);
                    if failure == "backup" { Err("disk full".into()) } else { Ok(()) }
                },
            );
            assert!(result.is_err());
            assert_eq!(backed.get(), failure != "first");
        }
    }

    #[test]
    fn polling_always_verifies_and_never_resends() {
        for failure in ["none", "timeout", "unchanged", "unit", "active"] {
            let mut reads = 0;
            let mut writes = 0;
            let backed = Cell::new(false);
            let result = target().checked(
                500,
                |cmd| {
                    let data: &[u8] = match (cmd.class, cmd.id) {
                        (0, 0x82) if writes == 1 && failure == "unit" => b"OTHER456",
                        (5, 0x84) if writes == 1 && failure == "active" => &[1],
                        (0, 0x82) => b"MOUSE123",
                        (5, 0x84) => &[3],
                        (0, 0x85) => {
                            reads += 1;
                            if writes == 1 && failure != "unchanged" { &[2] } else { &[1] }
                        }
                        (0, 5) => {
                            assert!(backed.get());
                            assert_eq!(reads, 2);
                            writes += 1;
                            assert_eq!(cmd, Command::new(0, 5, 1, &[2]));
                            if failure == "timeout" {
                                return Err("Timeout".into());
                            }
                            &[]
                        }
                        _ => panic!(),
                    };
                    Ok(reply(&cmd, data))
                },
                || {
                    backed.set(true);
                    Ok(())
                },
            );
            assert_eq!(result.is_ok(), failure == "none");
            assert_eq!(writes, 1);
            // Reject the new target before asking for its frequency.
            assert_eq!(reads, if matches!(failure, "unit" | "active") { 2 } else { 3 });
        }
    }

    #[test]
    fn polling_refuses_unsupported_connections_and_rates() {
        for address in ["1532:00e8", "1532:00aa@00000000", "1532:02eb@00000001", "068e:00ac@00000001"] {
            let mut t = target();
            t.address = address.into();
            assert!(!t.supported());
        }
        for hz in [0, 250, 1000, 2000, 8000] {
            assert!(target().checked(hz, |_| panic!(), || panic!()).is_err());
        }
    }
}
