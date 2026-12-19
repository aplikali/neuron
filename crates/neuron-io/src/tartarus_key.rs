//! An explicit inspection of one key. The keypad does not echo the keymap in 02/92.
use crate::{DeviceKind, DeviceStatus, onboard, razer::Error, tartarus_stick, units};
use hidapi::HidApi;
use neuron_devices::razer::{
    report::{Command, Reply},
    tartarus,
};

const STALE: &str = "Le pavé, le profil ou la disposition a changé. Actualise avec ⌘R.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TartarusKey {
    pub unit: String,
    pub address: String,
    pub profile: u8,
    pub keymap: u8,
    /// Firmware key number from the model, not the printed legend.
    pub key: u8,
    pub hypershift: bool,
}

impl TartarusKey {
    pub(crate) fn matches(&self, present: Option<&str>, reading: Option<&DeviceStatus>) -> bool {
        let Some(d) = reading else { return false };
        present == Some(self.address.as_str())
            && d.connection == "1532:02eb"
            && d.kind == Some(DeviceKind::Keypad)
            && d.id == self.unit
            && units::read_by_serial(d)
            && d.location.is_some()
            && d.address() == self.address
            && !d.bluetooth
            && !d.asleep
            && d.error.is_none()
            && d.keymaps.as_ref().is_some_and(|m| m.active == self.keymap)
            && d.onboard
                .as_ref()
                .is_some_and(|o| o.active == self.profile && o.buttons.iter().any(|b| b.button == self.key))
    }

    pub(crate) fn read(&self, api: &HidApi) -> Result<Option<[u8; 2]>, String> {
        let (control, active, _) = tartarus_stick::open(api, &self.address, &self.unit)?;
        self.checked(active, |cmd| control.call(cmd, 0))
    }

    fn check_selection(&self, call: &mut impl FnMut(&Command) -> Result<Reply, Error>) -> Result<(), String> {
        let mut get = |cmd| Some(call(&cmd).ok()?.payload()?.to_vec());
        if !tartarus::matches_live(self.profile, self.keymap, &mut get)
            || get(tartarus::selected(self.profile)).and_then(|a| tartarus::selection(self.profile, &a))
                != Some(self.keymap)
        {
            return Err(STALE.into());
        }
        if tartarus::editing_keymap(get) != Some(self.keymap) {
            return Err("La disposition d’édition ne correspond pas à la disposition active ou reste inconnue.".into());
        }
        Ok(())
    }

    fn checked(
        &self,
        active: u8,
        mut call: impl FnMut(&Command) -> Result<Reply, Error>,
    ) -> Result<Option<[u8; 2]>, String> {
        if active != self.profile {
            return Err(STALE.into());
        }
        self.check_selection(&mut call)?;
        let header = [self.profile, self.key, u8::from(self.hypershift)];
        let points = onboard::read_analog_points(header, |cmd| {
            let reply = call(cmd)?;
            // Never display the fixed report's padding as a zero reading.
            reply.payload().filter(|p| p.len() >= 5).ok_or(Error::NoReply)?;
            Ok(reply)
        })
        .map_err(|_| "Lecture des seuils impossible.")?;
        self.check_selection(&mut call)?;
        Ok(points)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use neuron_devices::razer::report::{ARGS_LEN, Status};

    fn target() -> TartarusKey {
        TartarusKey {
            unit: "razer:TESTPAD".into(),
            address: "1532:02eb@0000002a".into(),
            profile: 4,
            keymap: 7,
            key: 0x31,
            hypershift: true,
        }
    }

    fn reply(cmd: &Command) -> Reply {
        assert!(cmd.is_read());
        let data: &[u8] = match (cmd.class, cmd.id, cmd.args.as_slice()) {
            (5, 0x84, []) => &[4],
            (2, 0xb6, [p @ (0 | 4)]) => &[*p, 7],
            (2, 0xb7, [0]) => &[7],
            (2, 0x92, [4, 0x31, layer @ 0..=1]) => &[4, 0x31, *layer, 127, 121, 2, 2, 0, 0x19],
            _ => panic!("unexpected command {cmd:?}"),
        };
        let mut args = [0; ARGS_LEN];
        args[..data.len()].copy_from_slice(data);
        Reply { status: Status::Ok, transaction_id: 0x1f, class: cmd.class, id: cmd.id, size: data.len() as u8, args }
    }

    #[test]
    fn only_a_connected_identified_pad_and_its_active_scanned_keys_match() {
        use crate::{ButtonActions, OnboardStatus};
        use neuron_devices::razer::mapping::Action;
        let key = target();
        let mut d = DeviceStatus {
            id: key.unit.clone(),
            serial: Some("TESTPAD".into()),
            location: Some(42),
            connection: "1532:02eb".into(),
            kind: Some(DeviceKind::Keypad),
            firmware: Some("1.02".into()),
            onboard: Some(OnboardStatus {
                slots: 4,
                profiles: vec![1, 4],
                active: 4,
                items: vec![],
                buttons: vec![ButtonActions {
                    button: key.key,
                    normal: Action::Disabled,
                    hypershift: Action::Disabled,
                }],
            }),
            keymaps: Some(tartarus::Keymaps {
                active: 7,
                names: vec![(7, String::new())],
                stick: Default::default(),
                click: None,
            }),
            ..Default::default()
        };
        assert!(key.matches(Some(&key.address), Some(&d)));
        assert!(!key.matches(None, Some(&d)));
        assert!(!key.matches(Some(&key.address), None));
        assert!(!key.matches(Some("1532:02eb@0000002b"), Some(&d)));
        let maps = d.keymaps.take();
        assert!(!key.matches(Some(&key.address), Some(&d)));
        d.keymaps = maps;
        for other in [
            TartarusKey { profile: 1, ..target() },
            TartarusKey { keymap: 2, ..target() },
            TartarusKey { key: tartarus::CENTER, ..target() },
            TartarusKey { address: "1532:02eb@0000002b".into(), ..target() },
            TartarusKey { unit: "razer:OTHER".into(), ..target() },
        ] {
            assert!(!other.matches(Some(&other.address), Some(&d)));
        }
        d.asleep = true;
        assert!(!key.matches(Some(&key.address), Some(&d)));
        d.asleep = false;
        d.serial = None;
        assert!(!key.matches(Some(&key.address), Some(&d)));
    }

    #[test]
    fn changed_profile_at_open_stops_before_querying_the_keypad() {
        let result = target().checked(1, |_| panic!("unexpected query after a profile change"));
        assert_eq!(result, Err(STALE.into()));
    }

    #[test]
    fn one_selected_key_and_layer_between_matching_selectors() {
        for hypershift in [false, true] {
            let key = TartarusKey { hypershift, ..target() };
            let mut reads = Vec::new();
            let result = key.checked(4, |cmd| {
                reads.push(cmd.id);
                if cmd.id == 0x92 {
                    assert_eq!(cmd.args, [4, 0x31, u8::from(hypershift)]);
                }
                Ok(reply(cmd))
            });
            assert_eq!(result.unwrap(), Some([127, 121]));
            assert_eq!(reads, [0x84, 0xb6, 0xb6, 0xb7, 0x92, 0x84, 0xb6, 0xb6, 0xb7]);
        }
    }

    #[test]
    fn refuse_changed_or_unreadable_selectors_at_either_end() {
        for (id, arg) in [(0x84, None), (0xb6, Some(0)), (0xb6, Some(4)), (0xb7, Some(0))] {
            for after in [false, true] {
                for missing in [false, true] {
                    let mut read = false;
                    let result = target().checked(4, |cmd| {
                        let mut r = reply(cmd);
                        if read == after && cmd.id == id && cmd.args.first().copied() == arg {
                            if missing {
                                return Err(Error::NoReply);
                            }
                            r.args[usize::from(id == 0xb6)] = 2;
                        }
                        read |= cmd.id == 0x92;
                        Ok(r)
                    });
                    assert!(result.is_err());
                    assert_eq!(read, after);
                }
            }
        }
    }

    #[test]
    fn no_points_differ_from_zero_short_late_and_failed_reads() {
        for fault in ["none", "zero", "short", "profile", "key", "layer", "timeout"] {
            let result = target().checked(4, |cmd| {
                let mut r = reply(cmd);
                if cmd.id == 0x92 {
                    match fault {
                        "none" => return Err(Error::Status(Status::Failed)),
                        "zero" => r.args[3..5].fill(0),
                        "short" => r.size = 4,
                        "profile" => r.args[0] = 1,
                        "key" => r.args[1] = 1,
                        "layer" => r.args[2] = 0,
                        _ => return Err(Error::NoReply),
                    }
                }
                Ok(r)
            });
            match fault {
                "none" => assert_eq!(result.unwrap(), None),
                "zero" => assert_eq!(result.unwrap(), Some([0, 0])),
                _ => assert!(result.is_err()),
            }
        }
    }
}
