//! Razer devices over Bluetooth, whatever carries the requests (`bluetooth` on macOS): what the scan
//! shows of them, and the profile they use. A device is named by the ids of its PnP ID, as by its
//! HID (`068e:00ac`).
//!
//! Every request goes through one thread of its own (`BluetoothService`), apart from the device
//! thread: a Bluetooth device slow to answer or asleep does not hold up USB devices.

use std::sync::mpsc;
use std::thread;

use neuron_devices::razer::{self, ble};

use crate::onboard::{self, OnboardStatus};
use crate::scan::DeviceStatus;

/// Requests to a Razer device over Bluetooth (`razer::ble`).
pub(crate) trait BluetoothLink {
    /// Reads `key` from `device` (`068e:00ac`): the reply's payload.
    fn read(&mut self, device: &str, key: ble::Key) -> Result<Vec<u8>, String>;
    /// Writes `payload` to `key`.
    fn write(&mut self, device: &str, key: ble::Key, payload: &[u8]) -> Result<(), String>;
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

type Job = Box<dyn FnOnce(&mut dyn BluetoothLink) + Send>;

/// The thread every Bluetooth request goes through, started with the device thread.
#[derive(Clone)]
pub(crate) struct BluetoothService {
    jobs: mpsc::Sender<Job>,
}

impl BluetoothService {
    pub(crate) fn start() -> BluetoothService {
        let (jobs, inbox) = mpsc::channel::<Job>();
        thread::Builder::new()
            .name("neuron-bluetooth".into())
            .spawn(move || {
                // Made on this thread, which makes every call to it.
                #[cfg(target_os = "macos")]
                let mut link = crate::bluetooth::Lazy::default();
                #[cfg(not(target_os = "macos"))]
                let mut link = Unavailable;
                for job in inbox {
                    job(&mut link);
                }
            })
            .expect("spawn the Bluetooth thread");
        BluetoothService { jobs }
    }

    /// Runs `job` on the Bluetooth thread, and waits for what it returns.
    pub(crate) fn run<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut dyn BluetoothLink) -> T + Send + 'static,
    ) -> Result<T, String> {
        let (reply, answer) = mpsc::channel();
        let job: Job = Box::new(move |link| {
            let _ = reply.send(job(link));
        });
        self.jobs.send(job).map_err(|_| "the Bluetooth thread stopped".to_string())?;
        answer.recv().map_err(|_| "the Bluetooth thread stopped".to_string())
    }

    /// Runs `job` on the Bluetooth thread, after the jobs before it, without waiting.
    pub(crate) fn spawn(&self, job: impl FnOnce(&mut dyn BluetoothLink) + Send + 'static) {
        let _ = self.jobs.send(Box::new(job));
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

/// Fills `status` with what the device tells: firmware, battery, the DPI of the profile in use, and
/// its profiles. Its buttons are not read: `onboard` holds no items.
pub(crate) fn read_status(link: &mut dyn BluetoothLink, status: &mut DeviceStatus) -> Result<(), String> {
    use ble::{decode, keys};
    let device = status.id.clone();
    let mut read = |key| link.read(&device, key);
    status.firmware = decode::firmware(&read(keys::FIRMWARE)?).map(|(major, minor)| format!("{major}.{minor:02}"));
    status.battery = decode::battery(&read(keys::BATTERY)?);
    status.charging = read(keys::CHARGING).ok().and_then(|payload| decode::charging(&payload));
    status.dpi = read(keys::DPI).ok().and_then(|payload| decode::dpi(&payload));
    status.dpi_stages = read(keys::DPI_STAGES).map(|payload| decode::dpi_stages(&payload)).unwrap_or_default();
    status.dpi_stage = read(keys::DPI_STAGE).ok().and_then(|payload| decode::dpi_stage(&payload));
    let (profiles, active) = profiles(link, &device)?;
    status.onboard = Some(OnboardStatus { slots: SLOTS, profiles, active, items: Vec::new() });
    Ok(())
}

/// The profiles the device holds, and the one it uses.
fn profiles(link: &mut dyn BluetoothLink, device: &str) -> Result<(Vec<u8>, u8), String> {
    let profiles = ble::decode::profiles(&link.read(device, ble::keys::PROFILES)?);
    let active =
        ble::decode::active_profile(&link.read(device, ble::keys::ACTIVE_PROFILE)?).ok_or("no profile in use")?;
    Ok((profiles, active))
}

/// The profile `device` uses.
pub(crate) fn active_profile(link: &mut dyn BluetoothLink, device: &str) -> Result<u8, String> {
    profiles(link, device).map(|(_, active)| active)
}

/// Puts the profile `profile` of `device` in use, as `onboard::use_profile` does over USB: only
/// while the device uses the profile `from`, if given. Returns the profile it used, or `None` when
/// it used another one than `from`.
pub(crate) fn use_profile(
    link: &mut dyn BluetoothLink,
    device: &str,
    profile: u8,
    from: Option<u8>,
) -> Result<Option<u8>, String> {
    let (profiles, active) = profiles(link, device)?;
    if from.is_some_and(|from| from != active) {
        return Ok(None);
    }
    if !profiles.contains(&profile) {
        return Err(format!("the device holds no profile {profile}"));
    }
    if active != profile {
        link.write(device, ble::keys::SET_ACTIVE_PROFILE, &[profile])?;
        let now = active_profile(link, device)?;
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
        assert_eq!(use_profile(&mut mouse, "068e:00ac", 1, Some(3)), Ok(None));
        assert_eq!(use_profile(&mut mouse, "068e:00ac", 2, None), Ok(Some(2)));
        assert!(mouse.writes.is_empty(), "already in use");
        assert!(use_profile(&mut mouse, "068e:00ac", 4, None).is_err(), "not held");
        assert_eq!(use_profile(&mut mouse, "068e:00ac", 1, Some(2)), Ok(Some(2)));
        assert_eq!(mouse.writes, [(ble::keys::SET_ACTIVE_PROFILE, vec![1])]);
        assert_eq!(active_profile(&mut mouse, "068e:00ac"), Ok(1));
    }

    #[test]
    fn only_razer_s_ids_are_bluetooth_ones() {
        assert!(is_bluetooth("068e:00ac"));
        assert!(!is_bluetooth("1532:00ab"));
    }

    #[test]
    fn jobs_run_on_the_bluetooth_thread_in_order() {
        let service = BluetoothService::start();
        let (tx, rx) = mpsc::channel();
        service.spawn(move |_| tx.send(1).unwrap());
        assert_eq!(service.run(|_| 2), Ok(2));
        assert_eq!(rx.try_recv(), Ok(1), "the job sent before ran first");
    }
}
