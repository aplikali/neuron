//! A single explicit inspection on one receiver. Never use interface discovery
//! here: other interfaces can echo commands or return a late reply.
use crate::{DeviceKind, DeviceStatus, razer::location, units};
use hidapi::{BusType, HidApi};
use neuron_devices::razer::{
    VENDOR_ID,
    brightness::{Query, Zone},
    control_interface,
    pid::NAGA_V3_PRO,
    report::{REPORT_LEN, Reply, commands, decode},
};
use std::time::Duration;

pub(crate) const STALE: &str = "Vérifie la connexion de la Naga et actualise avec ⌘R.";
const FAILED: &str = "Lecture impossible. Vérifie que la souris est réveillée et à portée du récepteur.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrightnessTarget {
    pub unit: String,
    pub address: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NagaBrightness {
    pub wheel: u8,
    pub logo: u8,
    pub plate12: Option<u8>,
}

impl BrightnessTarget {
    fn port(&self) -> Option<u32> {
        let ("1532:00e8", Some(port @ 1..)) = units::split_address(&self.address)? else { return None };
        let serial = self.unit.strip_prefix("razer:")?;
        (serial.len() <= usize::from(commands::serial().size)
            && units::razer_unit(serial)? == self.unit
            && units::address("1532:00e8", Some(port)) == self.address)
            .then_some(port)
    }

    pub fn supported(&self) -> bool {
        self.port().is_some()
    }

    pub(crate) fn matches(&self, present: Option<&str>, reading: Option<&DeviceStatus>) -> bool {
        let Some(d) = reading else { return false };
        let Some(port) = self.port() else { return false };
        present == Some(&self.address)
            && d.connection == "1532:00e8"
            && d.location == Some(port)
            && d.id == self.unit
            && units::read_by_serial(d)
            && d.kind == Some(DeviceKind::Mouse)
            && (d.vendor_id, d.product_id) == (VENDOR_ID, NAGA_V3_PRO)
            && !d.bluetooth
            && !d.asleep
            && d.error.is_none()
    }

    pub(crate) fn read(&self, api: &HidApi) -> Result<NagaBrightness, String> {
        let port = self.port().ok_or(STALE)?;
        let mut paths = api
            .device_list()
            .filter(|d| {
                (d.vendor_id(), d.product_id()) == (VENDOR_ID, NAGA_V3_PRO)
                    && matches!(d.bus_type(), BusType::Usb)
                    && Some(d.interface_number()) == control_interface(NAGA_V3_PRO)
                    && location(d.path()) == Some(port)
            })
            .map(|d| d.path());
        let path = paths.next().ok_or(STALE)?;
        // hidapi may list several collections for the same interface.
        if paths.any(|other| other != path) {
            return Err(STALE.into());
        }
        let device = api.open_path(path).map_err(|_| STALE)?;
        self.inspect(|query| {
            // Send once. Pending or delayed responses only trigger another GET.
            let mut out = [0; REPORT_LEN + 1];
            out[1..].copy_from_slice(&query.report());
            device.send_feature_report(&out).ok()?;
            query.answer(std::iter::from_fn(|| {
                std::thread::sleep(Duration::from_millis(12));
                let mut buf = [0; REPORT_LEN + 1];
                let n = device.get_feature_report(&mut buf).ok()?;
                if n != buf.len() || buf[0] != 0 {
                    return None;
                }
                buf[1..].try_into().ok()
            }))
        })
    }

    fn inspect(&self, mut exchange: impl FnMut(Query) -> Option<Reply>) -> Result<NagaBrightness, String> {
        use Query::{Brightness, Plate, Serial};
        let mut read = |q: Query| exchange(q).ok_or(FAILED);
        let verify = |r: &Reply| {
            let serial = decode::serial(r);
            let payload = r.payload().ok_or(STALE)?;
            let padding = payload.strip_prefix(serial.as_bytes()).ok_or(STALE)?;
            if units::razer_unit(&serial).as_ref() != Some(&self.unit)
                || !padding.iter().skip_while(|&&b| b == b' ').all(|&b| b == 0)
            {
                return Err(STALE);
            }
            Ok(())
        };
        verify(&read(Serial)?)?;
        let wheel = read(Brightness(Zone::Wheel))?.args[2];
        let logo = read(Brightness(Zone::Logo))?.args[2];
        // The user can swap plates without reconnecting the receiver.
        let plate12 = if decode::naga_plate_buttons(&read(Plate)?) == Some(12) {
            let byte = read(Brightness(Zone::Plate12))?.args[2];
            if decode::naga_plate_buttons(&read(Plate)?) != Some(12) {
                return Err("La plaque a changé. Relis la luminosité.".into());
            }
            Some(byte)
        } else {
            None
        };
        verify(&read(Serial)?)?;
        Ok(NagaBrightness { wheel, logo, plate12 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Query::{ActiveProfile, Basilisk, Brightness, Plate, Serial};
    use Zone::{Logo, Plate12, Wheel};
    use neuron_devices::razer::report::checksum;

    fn target() -> BrightnessTarget {
        BrightnessTarget { unit: "razer:NAGA123".into(), address: "1532:00e8@0000002a".into() }
    }

    fn reply(q: Query, plate: u8) -> [u8; REPORT_LEN] {
        let mut r = q.report();
        assert_ne!(r[7] & 0x80, 0);
        r[0] = 2;
        match q {
            ActiveProfile | Basilisk { .. } => panic!("Basilisk query on a Naga"),
            Serial => r[8..15].copy_from_slice(b"NAGA123"),
            Plate => r[8] = plate,
            Brightness(Wheel) => r[10] = 0,
            Brightness(Logo) => r[10] = 0x55,
            Brightness(Plate12) => r[10] = 0xff,
        }
        r[88] = checksum(&r);
        r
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
            assert!(!BrightnessTarget { address: address.into(), ..target() }.supported());
        }
        for unit in ["1532:00e8", "razer:0000", "razer:ABC@", "razer:"] {
            assert!(!BrightnessTarget { unit: unit.into(), ..target() }.supported());
        }
    }

    #[test]
    fn side_read_requires_a_fresh_twelve_button_plate() {
        for plate in [0, 1, 2, 3, 4, 0xff] {
            let mut seen = vec![];
            let result = target()
                .inspect(|q| {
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
            assert_eq!(result, NagaBrightness { wheel: 0, logo: 0x55, plate12: (plate == 3).then_some(255) });
        }
    }

    #[test]
    fn busy_reports_never_resend_a_request_and_serial_padding_is_checked() {
        for (padding, valid) in [(*b"  \0", true), (*b"\0  ", false), (*b" X\0", false)] {
            let mut sent = vec![];
            let result = target().inspect(|q| {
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
        for index in 0..7 {
            for fault in ["missing", "timeout", "transaction", "size", "wrong"] {
                let mut n = 0;
                let result = target().inspect(|q| {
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
                                Brightness(_) => r[9] = 2,
                                ActiveProfile | Basilisk { .. } => unreachable!(),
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
