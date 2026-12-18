//! Absolute stage selection for bindings and HTTP. Never rebuild a live table
//! from a scan: the active profile and both axes can change between presses.
use super::*;
use crate::{
    scan::{DeviceKind, DeviceStatus},
    units,
};
use neuron_devices::razer::presets::{live_table, select_live_stage};

const UNAVAILABLE: &str = "Palier DPI indisponible. Vérifie la souris, son profil et ses paliers.";
const UNCERTAIN: &str = "Changement de palier non confirmé. Vérifie les DPI avec ⌘R.";

fn supported(address: &str) -> bool {
    matches!(units::split_address(address), Some(("1532:00aa" | "1532:00ab" | "1532:00e8", Some(1..))))
}

impl DeviceStatus {
    /// A stored fallback table has no live Y values. Don't offer it as a target.
    pub fn can_select_dpi_stage(&self) -> bool {
        self.kind == Some(DeviceKind::Mouse)
            && !self.bluetooth
            && !self.asleep
            && self.error.is_none()
            && supported(&self.address())
            && units::read_by_serial(self)
            && (1..=5).contains(&self.dpi_stages.len())
            && self.dpi_stages.len() == self.live_stage_y.len()
            && self.dpi_stage.is_some_and(|s| (1..=self.dpi_stages.len()).contains(&usize::from(s)))
            && !self.dpi_stages.contains(&0)
            && !self.live_stage_y.contains(&0)
    }
}

pub(crate) fn select_stage(
    api: Result<&HidApi, String>,
    holds: &Holds,
    unit: &str,
    address: &str,
    stage: u8,
) -> Result<(), String> {
    if holds.pending(unit) {
        return Err("Termine le maintien des DPI avant de changer de palier.".into());
    }
    if !supported(address) || !unit.starts_with("razer:") || !(1..=5).contains(&stage) {
        return Err(UNAVAILABLE.into());
    }
    let control = open(api?, address)?;
    select(unit, stage, |cmd| control.call(&cmd, u32::from(cmd.is_read())).map_err(onboard::text))
}

fn active(call: &mut impl FnMut(Command) -> Result<Reply, String>) -> Result<u8, String> {
    match call(commands::active_profile())?.payload() {
        Some(&[n @ 1..=5]) => Ok(n),
        _ => Err(UNAVAILABLE.into()),
    }
}

fn axes(call: &mut impl FnMut(Command) -> Result<Reply, String>) -> Result<(u16, u16), String> {
    let reply = call(commands::dpi())?;
    if !matches!(reply.payload(), Some([LIVE, _, _, _, _, ..])) {
        return Err(UNAVAILABLE.into());
    }
    Ok(decode::dpi(&reply))
}

fn select(unit: &str, stage: u8, mut call: impl FnMut(Command) -> Result<Reply, String>) -> Result<(), String> {
    let serial = call(commands::serial())?;
    let id = decode::serial(&serial);
    if serial.payload().is_none_or(|p| !p.starts_with(id.as_bytes())) || units::razer_unit(&id).as_deref() != Some(unit)
    {
        return Err(UNAVAILABLE.into());
    }
    let profile = active(&mut call)?;
    let table = call(commands::dpi_stages(LIVE))?;
    let (cmd, target) = select_live_stage(table.payload().ok_or(UNAVAILABLE)?, stage).ok_or(UNAVAILABLE)?;
    let already_selected = table.args[1] == stage && axes(&mut call)? == target;
    if active(&mut call)? != profile {
        return Err(UNAVAILABLE.into());
    }
    if already_selected {
        return Ok(());
    }
    // Even a lost acknowledgement may mean the selector changed. Never retry a write.
    let acknowledged = call(cmd.clone()).is_ok();
    let actual = call(commands::dpi_stages(LIVE)).map_err(|_| UNCERTAIN)?;
    if actual.payload().and_then(live_table) != Some(cmd.args.as_slice())
        || axes(&mut call).ok() != Some(target)
        || active(&mut call).ok() != Some(profile)
        || !acknowledged
    {
        return Err(UNCERTAIN.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use neuron_devices::razer::report::{ARGS_LEN, Status};

    const TABLE: [u8; 17] = [0, 1, 2, 1, 1, 144, 1, 144, 42, 99, 2, 3, 32, 3, 82, 17, 18];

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
    fn dpi_stage_preserves_split_axes_and_opaque_bytes_and_verifies_each_write_once() {
        for fault in ["none", "wrong unit", "changed profile", "ack", "axes", "readback", "trailing", "profile after"] {
            let mut writes = 0;
            let mut profiles = 0;
            let mut expected = TABLE;
            expected[1] = 2;
            let result = select("razer:TEST", 2, |cmd| {
                Ok(if cmd == commands::serial() {
                    reply(&cmd, if fault == "wrong unit" { b"TWIN" } else { b"TEST" })
                } else if cmd == commands::active_profile() {
                    profiles += 1;
                    let switched =
                        (fault == "changed profile" && profiles >= 2) || (fault == "profile after" && writes > 0);
                    reply(&cmd, &[if switched { 4 } else { 3 }])
                } else if cmd == commands::dpi_stages(LIVE) {
                    let mut payload = if writes == 0 || fault == "readback" { TABLE } else { expected }.to_vec();
                    payload.resize(38, 0);
                    if writes > 0 && fault == "trailing" {
                        payload[37] = 1;
                    }
                    reply(&cmd, &payload)
                } else if cmd == commands::dpi() {
                    reply(&cmd, &[0, 3, 32, 3, if fault == "axes" { 32 } else { 82 }])
                } else {
                    assert_eq!(cmd, commands::set_dpi_stages(&expected));
                    writes += 1;
                    if fault == "ack" {
                        return Err("timeout".into());
                    }
                    reply(&cmd, &[])
                })
            });
            assert_eq!(writes, usize::from(!matches!(fault, "wrong unit" | "changed profile")), "{fault}");
            assert_eq!(result.is_ok(), fault == "none", "{fault}");
        }
    }

    #[test]
    fn dpi_stage_refuses_invalid_or_stored_tables_and_skips_an_exact_match() {
        for n in [0, 3, 255] {
            assert!(select_live_stage(&TABLE, n).is_none());
        }
        for (i, b) in [(0, 1), (1, 3), (2, 6), (10, 1), (11, 0)] {
            let mut bad = TABLE;
            bad[i] = b;
            if i == 11 {
                bad[12] = 0;
            }
            assert!(select_live_stage(&bad, 2).is_none());
        }
        assert!(select_live_stage(&TABLE[..16], 2).is_none());
        select("razer:TEST", 1, |cmd| {
            assert!(cmd.is_read());
            Ok(match (cmd.class, cmd.id) {
                (0, 0x82) => reply(&cmd, b"TEST"),
                (5, 0x84) => reply(&cmd, &[3]),
                (4, 0x86) => reply(&cmd, &TABLE),
                (4, 0x85) => reply(&cmd, &[0, 1, 144, 1, 144]),
                _ => panic!(),
            })
        })
        .unwrap();
    }

    #[test]
    fn dpi_stage_respects_physical_holds_and_pending_restoration_before_opening_usb() {
        let mut holds = Holds::default();
        for held in [
            Held { dpis: vec![Press::Input(400)], before: None },
            Held { dpis: vec![], before: Some((1, TABLE.to_vec())) },
        ] {
            holds.0.insert("razer:TEST".into(), held);
            assert!(
                select_stage(Err("USB".into()), &holds, "razer:TEST", "1532:00ab@12345678", 2)
                    .unwrap_err()
                    .contains("maintien")
            );
        }
    }
}
