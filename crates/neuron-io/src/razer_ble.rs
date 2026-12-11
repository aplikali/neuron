//! Razer devices over Bluetooth, whatever carries the requests (`bluetooth` on macOS): what the scan
//! shows of them, and the profile they use. Their HID name, which their Bluetooth peripheral
//! shares, finds them.

use hidapi::HidApi;
use neuron_devices::razer::{self, ble};

use crate::onboard::{self, OnboardStatus};
use crate::scan::DeviceStatus;

/// Requests to a Razer device over Bluetooth (`razer::ble`).
pub(crate) trait BluetoothLink {
    /// Reads `key` from the device named `name` (`BSK V3 PRO`): the reply's payload.
    fn read(&mut self, name: &str, key: ble::Key) -> Result<Vec<u8>, String>;
    /// Writes `payload` to `key`.
    fn write(&mut self, name: &str, key: ble::Key, payload: &[u8]) -> Result<(), String>;
}

/// Where Neuron does not use Bluetooth.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) struct Unavailable;

impl BluetoothLink for Unavailable {
    fn read(&mut self, _: &str, _: ble::Key) -> Result<Vec<u8>, String> {
        Err("Neuron uses Bluetooth on macOS only".into())
    }

    fn write(&mut self, _: &str, _: ble::Key, _: &[u8]) -> Result<(), String> {
        Err("Neuron uses Bluetooth on macOS only".into())
    }
}

/// How many profiles a Razer mouse holds, the default one included: Bluetooth does not say. The
/// Razer mice Neuron knows hold five.
const SLOTS: u8 = 5;

/// Whether `device` (`068e:00ac`) is a Razer device connected over Bluetooth.
pub(crate) fn is_bluetooth(device: &str) -> bool {
    onboard::ids(device).is_ok_and(|(vendor, _)| vendor == razer::BLUETOOTH_VENDOR_ID)
}

/// Whether `d` is a Razer device connected over Bluetooth: another maker's USB devices share the
/// vendor id.
pub(crate) fn razer_bluetooth(d: &hidapi::DeviceInfo) -> bool {
    d.vendor_id() == razer::BLUETOOTH_VENDOR_ID && d.manufacturer_string() == Some("Razer")
}

/// The HID name of the Razer device `device` (`068e:00ac`) over Bluetooth.
pub(crate) fn name_of(api: &HidApi, device: &str) -> Result<String, String> {
    let (_, product) = onboard::ids(device)?;
    (api.device_list())
        .find(|d| razer_bluetooth(d) && d.product_id() == product)
        .and_then(|d| d.product_string().map(str::to_string))
        .ok_or_else(|| format!("{device}: not connected"))
}

/// Fills `status` with what the device named `name` tells: firmware, battery, DPI stages and
/// profiles. Its buttons are not read: `onboard` holds no items.
pub(crate) fn read_status(link: &mut dyn BluetoothLink, name: &str, status: &mut DeviceStatus) -> Result<(), String> {
    use ble::{decode, keys};
    let mut read = |key| link.read(name, key);
    status.firmware = decode::firmware(&read(keys::FIRMWARE)?).map(|(major, minor)| format!("{major}.{minor:02}"));
    status.battery = decode::battery(&read(keys::BATTERY)?);
    status.charging = read(keys::CHARGING).ok().and_then(|payload| decode::charging(&payload));
    if let Some((active, stages)) = read(keys::DPI_STAGES).ok().and_then(|payload| decode::dpi_stages(&payload)) {
        status.dpi = stages.get(usize::from(active) - 1).copied();
        status.dpi_stage = Some(active);
        status.dpi_stages = stages;
    }
    let (profiles, active) = profiles(link, name)?;
    status.onboard = Some(OnboardStatus { slots: SLOTS, profiles, active, items: Vec::new() });
    Ok(())
}

/// The profiles the device holds, and the one it uses.
fn profiles(link: &mut dyn BluetoothLink, name: &str) -> Result<(Vec<u8>, u8), String> {
    let profiles = ble::decode::profiles(&link.read(name, ble::keys::PROFILES)?);
    let active =
        ble::decode::active_profile(&link.read(name, ble::keys::ACTIVE_PROFILE)?).ok_or("no profile in use")?;
    Ok((profiles, active))
}

/// The profile the device named `name` uses.
pub(crate) fn active_profile(link: &mut dyn BluetoothLink, name: &str) -> Result<u8, String> {
    profiles(link, name).map(|(_, active)| active)
}

/// Puts the profile `profile` of the device named `name` in use, as `onboard::use_profile` does
/// over USB: only while the device uses the profile `from`, if given. Returns the profile it used,
/// or `None` when it used another one than `from`.
pub(crate) fn use_profile(
    link: &mut dyn BluetoothLink,
    name: &str,
    profile: u8,
    from: Option<u8>,
) -> Result<Option<u8>, String> {
    let (profiles, active) = profiles(link, name)?;
    if from.is_some_and(|from| from != active) {
        return Ok(None);
    }
    if !profiles.contains(&profile) {
        return Err(format!("the device holds no profile {profile}"));
    }
    if active != profile {
        link.write(name, ble::keys::SET_ACTIVE_PROFILE, &[profile])?;
        let now = active_profile(link, name)?;
        if now != profile {
            return Err(format!("the device stayed on profile {now}"));
        }
    }
    Ok(Some(active))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A mouse holding profiles 1 and 2, on profile 2, as the maintainer's Basilisk V3 Pro.
    struct Mouse {
        active: u8,
        writes: Vec<(ble::Key, Vec<u8>)>,
    }

    impl BluetoothLink for Mouse {
        fn read(&mut self, _: &str, key: ble::Key) -> Result<Vec<u8>, String> {
            let replies =
                HashMap::from([(ble::keys::PROFILES, vec![1, 2]), (ble::keys::ACTIVE_PROFILE, vec![self.active])]);
            replies.get(&key).cloned().ok_or_else(|| "unexpected read".into())
        }

        fn write(&mut self, _: &str, key: ble::Key, payload: &[u8]) -> Result<(), String> {
            self.writes.push((key, payload.to_vec()));
            if key == ble::keys::SET_ACTIVE_PROFILE {
                self.active = payload[0];
            }
            Ok(())
        }
    }

    #[test]
    fn a_profile_is_put_in_use_only_from_the_one_expected() {
        let mut mouse = Mouse { active: 2, writes: Vec::new() };
        assert_eq!(use_profile(&mut mouse, "BSK V3 PRO", 1, Some(3)), Ok(None));
        assert_eq!(use_profile(&mut mouse, "BSK V3 PRO", 2, None), Ok(Some(2)));
        assert!(mouse.writes.is_empty(), "already in use");
        assert!(use_profile(&mut mouse, "BSK V3 PRO", 4, None).is_err(), "not held");
        assert_eq!(use_profile(&mut mouse, "BSK V3 PRO", 1, Some(2)), Ok(Some(2)));
        assert_eq!(mouse.writes, [(ble::keys::SET_ACTIVE_PROFILE, vec![1])]);
        assert_eq!(active_profile(&mut mouse, "BSK V3 PRO"), Ok(1));
    }

    #[test]
    fn only_razer_s_ids_are_bluetooth_ones() {
        assert!(is_bluetooth("068e:00ac"));
        assert!(!is_bluetooth("1532:00ab"));
    }
}
