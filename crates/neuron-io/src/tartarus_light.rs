//! One explicit global effect on the V2 Pro. No key matrix or device mode commands.
use crate::{DeviceKind, DeviceStatus, config::Config, razer, units};
use hidapi::HidApi;
use neuron_devices::razer::{
    VENDOR_ID,
    pid::TARTARUS_V2_PRO,
    report::{Reply, decode},
    tartarus::{
        self,
        lighting::{Effect, Transfer},
    },
};

const STALE: &str = "Vérifie le Tartarus, son profil et sa disposition, puis actualise avec ⌘R.";
const CHANGED: &str = "L’éclairage a changé. Relis le pavé avant de continuer.";
const FAILED: &str = "Lecture impossible ou effet non reconnu. Aucun changement envoyé.";
const UNCERTAIN: &str = "Éclairage non confirmé. L’effet a pu changer. Relis le pavé avant de réessayer.";
type Call<'a> = dyn FnMut(Transfer) -> Option<Reply> + 'a;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct PadTarget {
    pub unit: String,
    pub address: String,
    pub profile: u8,
    pub keymap: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct PadLight {
    pub effect: Effect,
    pub level: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct PadFrame {
    pub target: PadTarget,
    pub live: PadLight,
    pub stored: PadLight,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct PadEdit {
    pub before: PadFrame,
    pub effect: Effect,
}

impl PadTarget {
    fn port(&self) -> Option<u32> {
        let ("1532:02eb", Some(port @ 1..)) = units::split_address(&self.address)? else { return None };
        let serial = self.unit.strip_prefix("razer:")?;
        (serial.len() <= 22
            && units::razer_unit(serial)? == self.unit
            && units::address("1532:02eb", Some(port)) == self.address
            // Only bank one was observed staying on spectrum during a live change.
            && self.profile == 1
            && (1..=8).contains(&self.keymap))
        .then_some(port)
    }

    pub fn matches(&self, d: &DeviceStatus) -> bool {
        let Some(port) = self.port() else { return false };
        d.location == Some(port)
            && d.address() == self.address
            && d.id == self.unit
            && units::read_by_serial(d)
            && d.kind == Some(DeviceKind::Keypad)
            && (d.vendor_id, d.product_id) == (VENDOR_ID, TARTARUS_V2_PRO)
            && !d.bluetooth
            && !d.asleep
            && d.error.is_none()
            && d.firmware.as_deref() == Some("1.02")
            && d.onboard.as_ref().is_some_and(|o| {
                o.active == self.profile && o.slots == 4 && tartarus::valid_profiles(o.active, o.slots, &o.profiles)
            })
            && d.keymaps.as_ref().is_some_and(|m| m.active == self.keymap)
    }

    fn identity(&self, call: &mut Call<'_>) -> Result<(), &'static str> {
        if call(Transfer::Firmware).ok_or(STALE)?.payload() != Some(&[1, 2][..]) {
            return Err(STALE);
        }
        let reply = call(Transfer::Serial).ok_or(STALE)?;
        let serial = decode::serial(&reply);
        let padding = reply.payload().and_then(|p| p.strip_prefix(serial.as_bytes())).ok_or(STALE)?;
        if units::razer_unit(&serial).as_ref() != Some(&self.unit)
            || !padding.iter().skip_while(|&&b| b == b' ').all(|&b| b == 0)
            || call(Transfer::Profile).ok_or(STALE)?.payload() != Some(&[self.profile][..])
            || call(Transfer::Keymap).ok_or(STALE)?.payload() != Some(&[0, self.keymap][..])
            || call(Transfer::Editing).ok_or(STALE)?.payload() != Some(&[self.keymap][..])
        {
            return Err(STALE);
        }
        Ok(())
    }

    fn snapshot(&self, call: &mut Call<'_>) -> Result<PadFrame, &'static str> {
        self.port().ok_or(STALE)?;
        self.identity(call)?;
        let mut bank = |slot| -> Option<PadLight> {
            let level = call(Transfer::Level(slot))?.args[2];
            let effect = Effect::decode(slot, call(Transfer::Effect(slot))?.payload()?)?;
            Some(PadLight { level, effect })
        };
        let live = bank(0).ok_or(FAILED)?;
        let stored = bank(self.profile).ok_or(FAILED)?;
        self.identity(call)?;
        Ok(PadFrame { target: self.clone(), live, stored })
    }

    fn open(&self, api: &HidApi) -> Result<hidapi::HidDevice, &'static str> {
        razer::lighting_interface(api, TARTARUS_V2_PRO, self.port().ok_or(STALE)?).ok_or(STALE)
    }

    pub(crate) fn read(&self, api: &HidApi) -> Result<PadFrame, String> {
        let device = self.open(api)?;
        Ok(self.snapshot(&mut |q| q.answer(razer::lighting_replies(&device, q.report())?))?)
    }
}

impl PadEdit {
    fn checked(&self, call: &mut Call<'_>, backup: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        let target = &self.before.target;
        if self.before.live.effect == self.effect {
            return Err("Cet effet est déjà actif.".into());
        }
        if target.snapshot(call)? != self.before {
            return Err(CHANGED.into());
        }
        backup()?;
        if target.snapshot(call)? != self.before {
            return Err(CHANGED.into());
        }
        let ack = call(Transfer::SetLive(self.effect)).is_some();
        let mut expected = self.before.clone();
        expected.live.effect = self.effect;
        // A lost ACK can still mean the effect took. Verify both banks and never resend.
        if target.snapshot(call) != Ok(expected) || !ack {
            return Err(UNCERTAIN.into());
        }
        Ok(())
    }

    pub(crate) fn run(&self, api: &HidApi, config: &Config) -> Result<(), String> {
        let device = self.before.target.open(api)?;
        self.checked(&mut |q| q.answer(razer::lighting_replies(&device, q.report())?), || {
            let body = serde_json::to_string(self).map_err(|_| "Sauvegarde impossible.")?;
            config
                .save_backup("tartarus-lighting", &body)
                .map(drop)
                .map_err(|_| "Impossible de sauvegarder l’éclairage du pavé.".into())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use neuron_devices::razer::report::checksum;
    const PINK: Effect = Effect::Fixed([255, 0, 128]);
    fn frame() -> PadFrame {
        let target =
            PadTarget { unit: "razer:TESTPAD".into(), address: "1532:02eb@0000002a".into(), profile: 1, keymap: 1 };
        let live = PadLight { level: 255, effect: Effect::Spectrum };
        PadFrame { target, live, stored: live }
    }

    fn respond(f: &mut PadFrame, q: Transfer) -> Option<Reply> {
        let mut r = q.report();
        r[0] = 2;
        let bank = |slot| match slot {
            0 => f.live,
            1 => f.stored,
            _ => panic!("wrong selector"),
        };
        match q {
            Transfer::Firmware => r[8..10].copy_from_slice(&[1, 2]),
            Transfer::Serial => r[8..15].copy_from_slice(b"TESTPAD"),
            Transfer::Profile => r[8] = f.target.profile,
            Transfer::Keymap => {
                r[5] = 2;
                r[9] = f.target.keymap;
            }
            Transfer::Editing => r[8] = f.target.keymap,
            Transfer::Level(slot) => r[10] = bank(slot).level,
            Transfer::Effect(slot) => {
                let effect = Transfer::SetLive(bank(slot).effect).report();
                r[5] = effect[5];
                r[10..17].copy_from_slice(&effect[10..17]);
            }
            Transfer::SetLive(effect) => {
                assert_eq!(&r[6..10], &[15, 2, 0, 5]);
                f.live.effect = effect;
            }
        }
        r[88] = checksum(&r);
        q.answer([r])
    }

    #[test]
    fn tartarus_light_requires_the_scanned_usb_pad_and_active_selection() {
        let target = frame().target;
        let mut d = DeviceStatus {
            id: target.unit.clone(),
            serial: Some("TESTPAD".into()),
            location: Some(42),
            connection: "1532:02eb".into(),
            vendor_id: VENDOR_ID,
            product_id: TARTARUS_V2_PRO,
            kind: Some(DeviceKind::Keypad),
            firmware: Some("1.02".into()),
            onboard: Some(crate::OnboardStatus {
                slots: 4,
                profiles: vec![1, 2],
                active: 1,
                items: vec![],
                buttons: vec![],
            }),
            keymaps: Some(tartarus::Keymaps { active: 1, names: vec![], stick: Default::default(), click: None }),
            ..Default::default()
        };
        assert!(target.matches(&d));
        for other in [
            PadTarget { profile: 2, ..target.clone() },
            PadTarget { keymap: 2, ..target.clone() },
            PadTarget { unit: "razer:OTHER".into(), ..target.clone() },
            PadTarget { address: "1532:02eb@0000002b".into(), ..target.clone() },
        ] {
            assert!(!other.matches(&d))
        }
        for profile in 2..=4 {
            let other = PadTarget { profile, ..target.clone() };
            d.onboard.as_mut().unwrap().active = profile;
            d.onboard.as_mut().unwrap().profiles = vec![1, profile];
            assert!(!other.matches(&d));
            assert!(other.snapshot(&mut |_| panic!("unexpected IO")).is_err());
        }
        d.onboard.as_mut().unwrap().active = 1;
        d.bluetooth = true;
        assert!(!target.matches(&d));
        d.bluetooth = false;
        d.firmware = Some("1.03".into());
        assert!(!target.matches(&d));
        d.firmware = Some("1.02".into());
        d.serial = None;
        assert!(!target.matches(&d));
    }

    #[test]
    fn tartarus_light_changes_only_the_live_effect_and_verifies_both_banks() {
        let mut device = frame();
        for effect in [PINK, Effect::Spectrum] {
            let edit = PadEdit { before: device.clone(), effect };
            let saved = std::cell::Cell::new(false);
            let mut writes = 0;
            edit.checked(
                &mut |q| {
                    if !matches!(q, Transfer::SetLive(_)) {
                        assert_ne!(q.report()[7] & 128, 0)
                    } else {
                        assert!(saved.get());
                        writes += 1
                    }
                    respond(&mut device, q)
                },
                || {
                    saved.set(true);
                    Ok(())
                },
            )
            .unwrap();
            assert_eq!(writes, 1);
            assert_eq!(device.live.effect, effect);
            assert_eq!(device.live.level, 255);
            assert_eq!(device.stored, frame().stored);
        }
        assert_eq!(device, frame());
    }

    #[test]
    fn tartarus_light_aborts_on_every_dropped_reply_and_never_resends() {
        let edit = PadEdit { before: frame(), effect: PINK };
        // Two 14-read snapshots, a single write, then 14 verification reads.
        for fail in 1..=43 {
            let mut device = frame();
            let mut n = 0;
            let mut writes = 0;
            let result = edit.checked(
                &mut |q| {
                    n += 1;
                    if matches!(q, Transfer::SetLive(_)) {
                        writes += 1
                    }
                    let r = respond(&mut device, q);
                    if n == fail { None } else { r }
                },
                || Ok(()),
            );
            assert!(result.is_err());
            assert_eq!(writes, usize::from(fail >= 29));
            if fail >= 29 {
                assert_eq!(result, Err(UNCERTAIN.into()))
            }
            if fail == 29 {
                assert_eq!(n, 43)
            }
        }
    }

    #[test]
    fn tartarus_light_rejects_stale_frames_missing_backup_and_wrong_route() {
        let edit = PadEdit { before: frame(), effect: PINK };
        for fault in 0..7 {
            let mut device = frame();
            let saved = std::cell::Cell::new(false);
            let result = edit.checked(
                &mut |q| {
                    assert!(!matches!(q, Transfer::SetLive(_)));
                    if saved.get() {
                        match fault {
                            1 => device.live.level = 0,
                            2 => device.stored.effect = PINK,
                            3 => device.target.profile = 2,
                            4 => device.target.keymap = 2,
                            _ => {}
                        }
                    }
                    let mut r = respond(&mut device, q)?;
                    if fault == 5 && q == Transfer::Serial || fault == 6 && q == Transfer::Editing {
                        r.args[0] = 0;
                    }
                    Some(r)
                },
                || {
                    saved.set(true);
                    if fault == 0 { Err("backup".into()) } else { Ok(()) }
                },
            );
            assert!(result.is_err());
            assert_eq!(saved.get(), fault < 5);
        }
        for address in ["1532:0244@0000002a", "1532:02eb", "1532:02eb@0", "1532:02eb@2a"] {
            let target = PadTarget { address: address.into(), ..frame().target };
            assert!(target.snapshot(&mut |_| panic!("unexpected IO")).is_err());
        }
    }
}
