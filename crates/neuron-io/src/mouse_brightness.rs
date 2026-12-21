//! Explicit lighting operations on one USB interface. Never use interface discovery
//! here: other interfaces can echo commands or return a late reply.
pub mod live;
use crate::{DeviceKind, DeviceStatus, razer::location, units};
use hidapi::{BusType, HidApi};
use neuron_devices::razer::{
    VENDOR_ID,
    brightness::{BasiliskZone, Effect, Query, Transfer, Zone},
    control_interface,
    pid::{BASILISK_V3_PRO_WIRED, BASILISK_V3_PRO_WIRELESS, NAGA_V3_PRO},
    report::{REPORT_LEN, Reply, commands, decode},
};
use std::time::Duration;

pub(crate) const STALE: &str = "Vérifie la connexion de la souris et actualise avec ⌘R.";
const NAGA_EFFECT_FAILED: &str = "Impossible de confirmer l’effet sur ce récepteur. Aucune couleur n’est affichée.";
const UNRECOGNIZED_EFFECT: &str = "Réponse d’éclairage non reconnue. Aucune couleur n’est affichée.";
const FAILED: &str = "Lecture impossible. Vérifie que la souris est connectée et réveillée.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LightingTarget {
    pub unit: String,
    pub address: String,
    /// Basilisk only. The Naga query uses a fixed selector independent of the preview.
    pub active: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightingRead {
    Brightness,
    StaticColors,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseLighting {
    NagaColors { wheel: Effect, logo: Effect, plate12: Option<Effect> },
    BasiliskColors { wheel: Effect, logo: Effect, underglow: Effect },
    Naga { wheel: u8, logo: u8, plate12: Option<u8> },
    Basilisk { wheel: u8, logo: u8, underglow: u8 },
}

impl LightingTarget {
    fn route(&self) -> Option<(u16, u32)> {
        let (connection, Some(port @ 1..)) = units::split_address(&self.address)? else { return None };
        let pid = match (connection, self.active) {
            ("1532:00e8", None) => NAGA_V3_PRO,
            ("1532:00aa", Some(1..=5)) => BASILISK_V3_PRO_WIRED,
            ("1532:00ab", Some(1..=5)) => BASILISK_V3_PRO_WIRELESS,
            _ => return None,
        };
        let serial = self.unit.strip_prefix("razer:")?;
        (serial.len() <= usize::from(commands::serial().size)
            && units::razer_unit(serial)? == self.unit
            && units::address(connection, Some(port)) == self.address)
            .then_some((pid, port))
    }

    pub fn supported(&self) -> bool {
        self.route().is_some()
    }

    pub fn allows(&self, kind: LightingRead) -> bool {
        match kind {
            LightingRead::Brightness => self.supported(),
            LightingRead::StaticColors => matches!(self.route(), Some((BASILISK_V3_PRO_WIRELESS | NAGA_V3_PRO, _))),
        }
    }

    pub(crate) fn matches(&self, present: Option<&str>, reading: Option<&DeviceStatus>) -> bool {
        let Some(d) = reading else { return false };
        let Some((pid, port)) = self.route() else { return false };
        present == Some(&self.address)
            && d.connection == units::connection(&self.address)
            && self.active.is_none_or(|active| {
                d.onboard.as_ref().is_some_and(|p| p.slots == 5 && p.active == active && p.profiles.contains(&active))
            })
            && d.location == Some(port)
            && d.id == self.unit
            && units::read_by_serial(d)
            && d.kind == Some(DeviceKind::Mouse)
            && (d.vendor_id, d.product_id) == (VENDOR_ID, pid)
            && !d.bluetooth
            && !d.asleep
            && d.error.is_none()
    }

    pub(crate) fn read(&self, api: &HidApi, kind: LightingRead) -> Result<MouseLighting, String> {
        if !self.allows(kind) {
            return Err(STALE.into());
        }
        let device = self.open(api)?;
        self.inspect(kind, |query| exchange(&device, query.into()))
    }

    fn open(&self, api: &HidApi) -> Result<hidapi::HidDevice, String> {
        let (pid, port) = self.route().ok_or(STALE)?;
        let mut paths = api
            .device_list()
            .filter(|d| {
                (d.vendor_id(), d.product_id()) == (VENDOR_ID, pid)
                    && matches!(d.bus_type(), BusType::Usb)
                    && Some(d.interface_number()) == control_interface(pid)
                    && location(d.path()) == Some(port)
            })
            .map(|d| d.path());
        let path = paths.next().ok_or(STALE)?;
        // hidapi may list several collections for the same interface.
        if paths.any(|other| other != path) {
            return Err(STALE.into());
        }
        api.open_path(path).map_err(|_| STALE.into())
    }

    fn verify_serial(&self, r: &Reply) -> Result<(), &'static str> {
        let serial = decode::serial(r);
        let payload = r.payload().ok_or(STALE)?;
        let padding = payload.strip_prefix(serial.as_bytes()).ok_or(STALE)?;
        if units::razer_unit(&serial).as_ref() != Some(&self.unit)
            || !padding.iter().skip_while(|&&b| b == b' ').all(|&b| b == 0)
        {
            return Err(STALE);
        }
        Ok(())
    }

    fn inspect(
        &self,
        kind: LightingRead,
        mut exchange: impl FnMut(Query) -> Option<Reply>,
    ) -> Result<MouseLighting, String> {
        use Query::Serial;
        if !self.allows(kind) {
            return Err(STALE.into());
        }
        let error = if matches!(self.route(), Some((BASILISK_V3_PRO_WIRED, _))) {
            FAILED
        } else {
            "Lecture impossible. Vérifie que la souris est réveillée et à portée du récepteur."
        };
        // An unexpected selector is indistinguishable from a missing response here.
        let mut read =
            |q: Query| exchange(q).ok_or(if matches!(q, Query::NagaEffect(_)) { NAGA_EFFECT_FAILED } else { error });
        self.verify_serial(&read(Serial)?)?;
        if let Some(profile) = self.active {
            let check_profile = |r: Reply| {
                if r.payload() == Some(&[profile][..]) {
                    Ok(())
                } else {
                    Err("Le profil actif a changé. Actualise avec ⌘R.")
                }
            };
            check_profile(read(Query::ActiveProfile)?)?;
            use BasiliskZone::{Logo, Underglow, Wheel};
            let result = match kind {
                LightingRead::Brightness => {
                    let mut zone = |zone| read(Query::Basilisk { profile, zone }).map(|r| r.args[2]);
                    MouseLighting::Basilisk { wheel: zone(Wheel)?, logo: zone(Logo)?, underglow: zone(Underglow)? }
                }
                LightingRead::StaticColors => {
                    let mut zone =
                        |z: BasiliskZone| z.effect(&read(Query::ActiveEffect(z))?).ok_or(UNRECOGNIZED_EFFECT);
                    MouseLighting::BasiliskColors {
                        wheel: zone(Wheel)?,
                        logo: zone(Logo)?,
                        underglow: zone(Underglow)?,
                    }
                }
            };
            check_profile(read(Query::ActiveProfile)?)?;
            self.verify_serial(&read(Serial)?)?;
            return Ok(result);
        }
        let result = match kind {
            LightingRead::Brightness => {
                let (wheel, logo, plate12) = naga_zones(&mut read, Query::Brightness, |_, r| Some(r.args[2]))?;
                MouseLighting::Naga { wheel, logo, plate12 }
            }
            LightingRead::StaticColors => {
                let (wheel, logo, plate12) = naga_zones(&mut read, Query::NagaEffect, Zone::effect)?;
                MouseLighting::NagaColors { wheel, logo, plate12 }
            }
        };
        self.verify_serial(&read(Serial)?)?;
        Ok(result)
    }
}

fn exchange(device: &hidapi::HidDevice, request: Transfer) -> Option<Reply> {
    // Send once. Pending or delayed responses only trigger another GET.
    let mut out = [0; REPORT_LEN + 1];
    out[1..].copy_from_slice(&request.report());
    device.send_feature_report(&out).ok()?;
    request.answer(std::iter::from_fn(|| {
        std::thread::sleep(Duration::from_millis(12));
        let mut buf = [0; REPORT_LEN + 1];
        let n = device.get_feature_report(&mut buf).ok()?;
        if n != buf.len() || buf[0] != 0 {
            return None;
        }
        buf[1..].try_into().ok()
    }))
}

// The plate can change without reconnecting the receiver. Both kinds of
// inspection check it immediately before and after querying the side zone.
fn naga_zones<T>(
    read: &mut impl FnMut(Query) -> Result<Reply, &'static str>,
    query: fn(Zone) -> Query,
    value: fn(Zone, &Reply) -> Option<T>,
) -> Result<(T, T, Option<T>), &'static str> {
    let wheel = value(Zone::Wheel, &read(query(Zone::Wheel))?).ok_or(UNRECOGNIZED_EFFECT)?;
    let logo = value(Zone::Logo, &read(query(Zone::Logo))?).ok_or(UNRECOGNIZED_EFFECT)?;
    let plate12 = if decode::naga_plate_buttons(&read(Query::Plate)?) == Some(12) {
        let side = value(Zone::Plate12, &read(query(Zone::Plate12))?).ok_or(UNRECOGNIZED_EFFECT)?;
        if decode::naga_plate_buttons(&read(Query::Plate)?) != Some(12) {
            return Err("La plaque a changé. Relis l’éclairage.");
        }
        Some(side)
    } else {
        None
    };
    Ok((wheel, logo, plate12))
}

#[cfg(test)]
mod tests {
    use super::*;
    use Query::{ActiveProfile, Basilisk, Brightness, NagaEffect, Plate, Serial};
    use Zone::{Logo, Plate12, Wheel};
    use neuron_devices::razer::report::checksum;

    fn target() -> LightingTarget {
        LightingTarget { unit: "razer:NAGA123".into(), address: "1532:00e8@0000002a".into(), active: None }
    }

    fn reply(q: Query, plate: u8) -> [u8; REPORT_LEN] {
        let mut r = q.report();
        assert_ne!(r[7] & 0x80, 0);
        r[0] = 2;
        match q {
            ActiveProfile | Basilisk { .. } | Query::ActiveEffect(_) => panic!("Basilisk query on a Naga"),
            Serial => r[8..15].copy_from_slice(b"NAGA123"),
            Plate => r[8] = plate,
            Brightness(Wheel) => r[10] = 0,
            Brightness(Logo) => r[10] = 0x55,
            Brightness(Plate12) => r[10] = 0xff,
            NagaEffect(zone) => {
                r[8] = 0;
                match zone {
                    Wheel => r[10..17].copy_from_slice(&[1, 0, 0, 1, 255, 0, 0]),
                    Logo => r[10] = 3,
                    Plate12 => r[10..17].copy_from_slice(&[1, 0, 0, 1, 0, 0, 255]),
                }
            }
        }
        r[88] = checksum(&r);
        r
    }

    #[test]
    fn basilisk_requires_the_same_active_slot_and_usb_route() {
        for (connection, pid) in [("1532:00aa", 0x00aa), ("1532:00ab", 0x00ab)] {
            let t = LightingTarget {
                unit: "razer:TEST123".into(),
                address: format!("{connection}@0000002a"),
                active: Some(3),
            };
            let mut d = DeviceStatus {
                id: t.unit.clone(),
                serial: Some("TEST123".into()),
                kind: Some(DeviceKind::Mouse),
                vendor_id: 0x1532,
                product_id: pid,
                connection: connection.into(),
                location: Some(42),
                onboard: Some(crate::OnboardStatus {
                    slots: 5,
                    profiles: vec![1, 3],
                    active: 3,
                    items: vec![],
                    buttons: vec![],
                }),
                ..Default::default()
            };
            assert_eq!(t.route(), Some((pid, 42)));
            let matches = |d: &DeviceStatus| t.matches(Some(&t.address), Some(d));
            assert!(matches(&d));
            for active in [None, Some(0), Some(6)] {
                assert!(!LightingTarget { active, ..t.clone() }.supported());
            }
            assert!(!LightingTarget { active: Some(3), ..target() }.supported());
            assert!(!matches(&DeviceStatus { bluetooth: true, ..d.clone() }));
            assert!(!matches(&DeviceStatus { product_id: 0x00e8, ..d.clone() }));
            assert!(!matches(&DeviceStatus { location: Some(43), ..d.clone() }));
            assert!(!matches(&DeviceStatus { onboard: None, ..d.clone() }));
            assert!(!matches(&DeviceStatus { asleep: true, ..d.clone() }));
            assert!(!matches(&DeviceStatus { error: Some("HID".into()), ..d.clone() }));
            d.onboard.as_mut().unwrap().slots = 4;
            assert!(!matches(&d));
            d.onboard.as_mut().unwrap().slots = 5;
            d.onboard.as_mut().unwrap().active = 1;
            assert!(!matches(&d));
            d.onboard.as_mut().unwrap().active = 3;
            d.onboard.as_mut().unwrap().profiles = vec![1, 5];
            assert!(!matches(&d));
        }
    }

    #[test]
    fn basilisk_rechecks_profile_and_identity_and_never_resends() {
        let t = LightingTarget { unit: "razer:TEST123".into(), address: "1532:00ab@0000002a".into(), active: Some(3) };
        let zone = |zone| Basilisk { profile: 3, zone };
        let expected = [
            Serial,
            ActiveProfile,
            zone(BasiliskZone::Wheel),
            zone(BasiliskZone::Logo),
            zone(BasiliskZone::Underglow),
            ActiveProfile,
            Serial,
        ];
        for fault in 0..=expected.len() {
            let mut sent = vec![];
            let result = t.inspect(LightingRead::Brightness, |q| {
                let fail = sent.len() == fault;
                sent.push(q);
                let mut packet = q.report();
                assert_ne!(packet[7] & 0x80, 0);
                packet[0] = 2;
                match q {
                    Serial => packet[8..15].copy_from_slice(if fail { b"TEST456" } else { b"TEST123" }),
                    ActiveProfile => packet[8] = if fail { 1 } else { 3 },
                    Basilisk { zone, .. } => {
                        packet[10] = match zone {
                            BasiliskZone::Wheel => 0,
                            BasiliskZone::Logo => 0x60,
                            BasiliskZone::Underglow => 0xff,
                        };
                        if fail {
                            packet[8] = 2;
                        }
                    }
                    _ => panic!("unexpected Naga query"),
                }
                packet[88] = checksum(&packet);
                q.answer([packet])
            });
            assert_eq!(sent, expected[..(fault + 1).min(expected.len())]);
            if fault == expected.len() {
                assert_eq!(result.unwrap(), MouseLighting::Basilisk { wheel: 0, logo: 0x60, underglow: 255 });
            } else {
                assert!(result.is_err());
            }
        }
    }

    #[test]
    fn basilisk_colors_are_receiver_only_and_fail_as_a_unit() {
        use BasiliskZone as Z;
        use Query::ActiveEffect;
        let t = LightingTarget { unit: "razer:TEST123".into(), address: "1532:00ab@0000002a".into(), active: Some(3) };
        let colors = LightingRead::StaticColors;
        for other in [
            LightingTarget { active: Some(3), ..target() },
            LightingTarget { address: "1532:00e7@0000002a".into(), ..target() },
            LightingTarget { address: "1532:00aa@0000002a".into(), ..t.clone() },
            LightingTarget { active: None, ..t.clone() },
        ] {
            assert!(other.inspect(colors, |_| panic!("unsupported route")).is_err());
        }
        let expected = [
            Serial,
            ActiveProfile,
            ActiveEffect(Z::Wheel),
            ActiveEffect(Z::Logo),
            ActiveEffect(Z::Underglow),
            ActiveProfile,
            Serial,
        ];
        for fault in 0..=expected.len() {
            let mut sent = vec![];
            let result = t.inspect(colors, |q| {
                let fail = sent.len() == fault;
                sent.push(q);
                let mut packet = q.report();
                assert_ne!(packet[7] & 0x80, 0);
                packet[0] = 2;
                match q {
                    Serial => packet[8..15].copy_from_slice(if fail { b"TEST456" } else { b"TEST123" }),
                    ActiveProfile => packet[8] = if fail { 1 } else { 3 },
                    ActiveEffect(zone) => {
                        packet[10] = if zone == Z::Logo && !fail { 4 } else { 1 };
                        packet[13] = u8::from(!fail);
                        packet[14..17].copy_from_slice(&[0x01, zone as u8, 0xff]);
                    }
                    _ => panic!("unexpected query"),
                }
                packet[88] = checksum(&packet);
                q.answer([packet])
            });
            assert_eq!(sent, expected[..(fault + 1).min(expected.len())]);
            if fault == expected.len() {
                assert_eq!(
                    result.unwrap(),
                    MouseLighting::BasiliskColors {
                        wheel: Effect::Static([1, 1, 255]),
                        logo: Effect::Other,
                        underglow: Effect::Static([1, 10, 255])
                    }
                );
            } else if matches!(expected[fault], ActiveEffect(_)) {
                assert_eq!(result.unwrap_err(), UNRECOGNIZED_EFFECT);
            } else {
                assert!(result.is_err());
            }
        }
    }

    #[test]
    fn only_a_current_identified_usb_receiver_matches() {
        let t = target();
        let d = DeviceStatus {
            id: t.unit.clone(),
            serial: Some("NAGA123".into()),
            kind: Some(DeviceKind::Mouse),
            vendor_id: 0x1532,
            product_id: 0x00e8,
            connection: "1532:00e8".into(),
            location: Some(42),
            ..Default::default()
        };
        let matches = |d: &DeviceStatus| t.matches(Some(&t.address), Some(d));
        assert!(matches(&d));
        assert!(!t.matches(None, Some(&d)));
        assert!(!t.matches(Some("1532:00e8@0000002b"), Some(&d)));
        assert!(!t.matches(Some(&t.address), None));
        for other in [
            DeviceStatus { serial: None, ..d.clone() },
            DeviceStatus { serial: Some("NAGA456".into()), ..d.clone() },
            DeviceStatus { id: "razer:NAGA456".into(), ..d.clone() },
            DeviceStatus { location: Some(43), ..d.clone() },
            DeviceStatus { product_id: 0x00ab, ..d.clone() },
            DeviceStatus { bluetooth: true, ..d.clone() },
            DeviceStatus { asleep: true, ..d.clone() },
            DeviceStatus { error: Some("HID".into()), ..d.clone() },
            DeviceStatus { kind: None, ..d },
        ] {
            assert!(!matches(&other));
        }
        for address in ["1532:00e8", "1532:00e8@00000000", "1532:00e8@2a", "1532:00ab@0000002a", "068e:00e8@0000002a"] {
            assert!(!LightingTarget { address: address.into(), ..target() }.supported());
        }
        for unit in ["1532:00e8", "razer:0000", "razer:ABC@", "razer:"] {
            assert!(!LightingTarget { unit: unit.into(), ..target() }.supported());
        }
    }

    #[test]
    fn side_read_requires_a_fresh_twelve_button_plate() {
        for plate in [0, 1, 2, 3, 4, 0xff] {
            let mut seen = vec![];
            let result = target()
                .inspect(LightingRead::Brightness, |q| {
                    seen.push(q);
                    q.answer([reply(q, plate)])
                })
                .unwrap();
            let mut expected = vec![Serial, Brightness(Wheel), Brightness(Logo), Plate];
            if plate == 3 {
                expected.extend([Brightness(Plate12), Plate]);
            }
            expected.push(Serial);
            assert_eq!(seen, expected);
            assert_eq!(result, MouseLighting::Naga { wheel: 0, logo: 0x55, plate12: (plate == 3).then_some(255) });
        }
    }

    #[test]
    fn busy_reports_never_resend_a_request_and_serial_padding_is_checked() {
        for (padding, valid) in [(*b"  \0", true), (*b"\0  ", false), (*b" X\0", false)] {
            let mut sent = vec![];
            let result = target().inspect(LightingRead::Brightness, |q| {
                sent.push(q);
                let mut r = reply(q, 4);
                if q == Serial {
                    r[15..18].copy_from_slice(&padding);
                    r[88] = checksum(&r);
                }
                let mut busy = q.report();
                busy[0] = 1;
                q.answer([busy, r])
            });
            assert_eq!(result.is_ok(), valid);
            if valid {
                assert_eq!(sent, [Serial, Brightness(Wheel), Brightness(Logo), Plate, Serial]);
            } else {
                assert_eq!(sent, [Serial]);
            }
        }
    }

    #[test]
    fn reject_swaps_and_incomplete_reads_without_retries() {
        for kind in [LightingRead::Brightness, LightingRead::StaticColors] {
            for index in 0..7 {
                for fault in ["missing", "timeout", "transaction", "size", "wrong"] {
                    let mut n = 0;
                    let result = target().inspect(kind, |q| {
                        let mut r = reply(q, 3);
                        n += 1;
                        if n == index + 1 {
                            match fault {
                                "missing" => return None,
                                "timeout" => r[0] = 4,
                                "transaction" => r[1] = 0,
                                "size" => r[5] -= 1,
                                "wrong" => match q {
                                    Serial if index == 0 => r[8] = b'Z',
                                    Serial => r[16] = b'Z',
                                    Plate if index == 3 => r[7] = 0x82,
                                    Plate => r[8] = 4,
                                    Brightness(_) | NagaEffect(_) => r[9] = 2,
                                    ActiveProfile | Basilisk { .. } | Query::ActiveEffect(_) => unreachable!(),
                                },
                                _ => unreachable!(),
                            }
                            r[88] = checksum(&r);
                        }
                        q.answer([r])
                    });
                    assert!(result.is_err());
                    assert_eq!(n, index + 1);
                }
            }
        }
    }

    #[test]
    fn naga_colors_only_query_a_confirmed_plate_and_never_resend() {
        for plate in [0, 1, 2, 3, 4, 0xff] {
            let mut seen = vec![];
            let result = target()
                .inspect(LightingRead::StaticColors, |q| {
                    seen.push(q);
                    let mut busy = q.report();
                    busy[0] = 1;
                    q.answer([busy, reply(q, plate)])
                })
                .unwrap();
            let mut expected = vec![Serial, NagaEffect(Wheel), NagaEffect(Logo), Plate];
            if plate == 3 {
                expected.extend([NagaEffect(Plate12), Plate]);
            }
            expected.push(Serial);
            assert_eq!(seen, expected);
            assert_eq!(
                result,
                MouseLighting::NagaColors {
                    wheel: Effect::Static([255, 0, 0]),
                    logo: Effect::Spectrum,
                    plate12: (plate == 3).then_some(Effect::Static([0, 0, 255])),
                }
            );
        }
    }

    #[test]
    fn naga_colors_do_not_diagnose_range_on_a_different_selector() {
        let result = target().inspect(LightingRead::StaticColors, |q| {
            let mut r = reply(q, 3);
            if q == NagaEffect(Wheel) {
                r[8] = 1;
                r[88] = checksum(&r);
            }
            q.answer([r])
        });
        assert_eq!(result.unwrap_err(), NAGA_EFFECT_FAILED);
    }

    #[test]
    fn naga_colors_stop_on_a_malformed_static_reply() {
        for (zone, count) in [(Wheel, 2), (Logo, 3), (Plate12, 5)] {
            let mut n = 0;
            let result = target().inspect(LightingRead::StaticColors, |q| {
                n += 1;
                let mut r = reply(q, 3);
                if q == NagaEffect(zone) {
                    r[10] = 1;
                    r[13] = 0;
                    r[88] = checksum(&r);
                }
                q.answer([r])
            });
            assert_eq!(result.unwrap_err(), UNRECOGNIZED_EFFECT);
            assert_eq!(n, count);
        }
    }
}
