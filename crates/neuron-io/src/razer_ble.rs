//! Razer devices over Bluetooth, whatever carries the requests (`bluetooth` on macOS): what the scan
//! shows of them, the profile they use, their profiles (`create_profile`, `delete_profile`) and
//! their buttons (`BluetoothMemory`). A device is named by the ids of its PnP ID, as by its HID
//! (`068e:00ac`).
//!
//! Every request goes through one thread of its own (`BluetoothService`), apart from the device
//! thread: a Bluetooth device slow to answer or asleep does not hold up USB devices.

use std::io::Read;
use std::sync::mpsc;
use std::thread;

use neuron_core::DeviceModel;
use neuron_devices::razer::mapping::ButtonRecord;
use neuron_devices::razer::{self, ble};

use crate::config::Config;
use crate::onboard::{self, OnboardStatus, Record};
use crate::razer_buttons::{self, ProfileMemory};
use crate::scan::DeviceStatus;

/// Requests to a Razer device over Bluetooth (`razer::ble`), through `Peripheral`.
pub(crate) trait BluetoothLink {
    /// The peripheral that answers for `device` (`068e:00ac`) now: its identifier, which requests
    /// then name.
    fn peripheral(&mut self, device: &str) -> Result<String, String>;
    /// Sends `key` with `payload` to `peripheral`, and returns the reply's payload: a read has no
    /// payload, a write has one at times. A peripheral gone since it was found is not asked, nor
    /// another one in its place.
    fn request(&mut self, peripheral: &str, key: ble::Key, payload: &[u8]) -> Result<Vec<u8>, String>;
}

/// Where Neuron does not use Bluetooth.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) struct Unavailable;

impl BluetoothLink for Unavailable {
    fn peripheral(&mut self, _: &str) -> Result<String, String> {
        Err("Neuron uses Bluetooth on macOS only".into())
    }

    fn request(&mut self, _: &str, _: ble::Key, _: &[u8]) -> Result<Vec<u8>, String> {
        Err("Neuron uses Bluetooth on macOS only".into())
    }
}

/// The peripheral of one device, found once: every request of a job goes to it, so a job that
/// reads and then writes never reaches another device of the same model that took its place
/// meanwhile.
pub(crate) struct Peripheral<'a> {
    link: &'a mut dyn BluetoothLink,
    device: String,
    id: String,
}

impl<'a> Peripheral<'a> {
    pub(crate) fn find(link: &'a mut dyn BluetoothLink, device: &str) -> Result<Peripheral<'a>, String> {
        let id = link.peripheral(device)?;
        Ok(Peripheral { link, device: device.to_string(), id })
    }

    fn ask(&mut self, key: ble::Key, payload: &[u8]) -> Result<Vec<u8>, String> {
        self.link.request(&self.id, key, payload).map_err(|e| format!("{}, {e}", self.device))
    }

    fn read(&mut self, key: ble::Key) -> Result<Vec<u8>, String> {
        self.ask(key, &[])
    }

    fn write(&mut self, key: ble::Key, payload: &[u8]) -> Result<(), String> {
        self.ask(key, payload).map(drop)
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

/// The model of `device`, built in.
fn model_of(device: &str) -> Option<DeviceModel> {
    let models = neuron_devices::models::builtin();
    models.into_iter().find(|(id, _)| id.0 == device).map(|(_, model)| model)
}

/// Fills `status` with what the device tells: firmware, battery, the DPI of the profile in use, its
/// profiles, and the buttons it handles itself as the profile in use sets them.
pub(crate) fn read_status(link: &mut dyn BluetoothLink, status: &mut DeviceStatus) -> Result<(), String> {
    use ble::{decode, keys};
    let device = status.connection.clone();
    let mut peripheral = Peripheral::find(link, &device)?;
    let mut read = |key| peripheral.read(key);
    status.serial = read(keys::SERIAL).ok().map(|payload| decode::serial(&payload)).filter(|serial| !serial.is_empty());
    status.firmware = decode::firmware(&read(keys::FIRMWARE)?).map(|(major, minor)| format!("{major}.{minor:02}"));
    status.battery = decode::battery(&read(keys::BATTERY)?);
    status.charging = read(keys::CHARGING).ok().and_then(|payload| decode::charging(&payload));
    status.dpi = read(keys::DPI).ok().and_then(|payload| decode::dpi(&payload));
    status.dpi_stages = read(keys::DPI_STAGES).map(|payload| decode::dpi_stages(&payload)).unwrap_or_default();
    status.dpi_stage = read(keys::DPI_STAGE).ok().and_then(|payload| decode::dpi_stage(&payload));
    let (profiles, active) = profiles(&mut peripheral)?;
    // The model's buttons, which the device page reads too (`BluetoothMemory`).
    let model = model_of(&device);
    let mut records = Vec::new();
    let items = match &model {
        Some(model) => onboard::items(model, |button| {
            let read = button_records(&mut peripheral, active, button);
            if let Ok(both) = &read {
                records.push((button, *both));
            }
            read
        }),
        None => Vec::new(),
    };
    let known = model.map_or(0, |model| model.inputs.iter().filter(|input| input.button.is_some()).count());
    let buttons = if records.len() == known { razer_buttons::status(active, &records).buttons } else { Vec::new() };
    status.onboard = Some(OnboardStatus { slots: SLOTS, profiles, active, items, buttons });
    Ok(())
}

/// The serial number `device` gives, which tells the unit there: one request, where `read_status`
/// makes dozens.
pub(crate) fn serial(link: &mut dyn BluetoothLink, device: &str) -> Result<String, String> {
    Peripheral::find(link, device)?.read(ble::keys::SERIAL).map(|payload| ble::decode::serial(&payload))
}

/// The records of `button` in `profile`, on the normal layer and on the Hypershift one.
fn button_records(peripheral: &mut Peripheral, profile: u8, button: u8) -> Result<[Record; 2], String> {
    let payload = peripheral.read(ble::keys::button(profile, button))?;
    match ble::decode::button_records(profile, &payload) {
        Some(records) if records[0][1] == button => Ok(records),
        _ => Err(format!("button {button:#04x}: unreadable")),
    }
}

/// A Razer device's profiles over Bluetooth, for the device page: the buttons its model knows,
/// which the device does not list there. Its peripheral is found once, when it is made.
pub(crate) struct BluetoothMemory<'a> {
    peripheral: Peripheral<'a>,
    buttons: Vec<u8>,
}

impl<'a> BluetoothMemory<'a> {
    pub(crate) fn new(link: &'a mut dyn BluetoothLink, device: &str) -> Result<BluetoothMemory<'a>, String> {
        let buttons: Vec<u8> = model_of(device)
            .map(|model| model.inputs.iter().filter_map(|input| input.button).collect())
            .unwrap_or_default();
        if buttons.is_empty() {
            return Err(format!("{device}: Neuron does not know its buttons"));
        }
        Ok(BluetoothMemory { peripheral: Peripheral::find(link, device)?, buttons })
    }
}

impl ProfileMemory for BluetoothMemory<'_> {
    fn profiles(&mut self) -> Result<(Vec<u8>, u8), String> {
        profiles(&mut self.peripheral)
    }

    fn records(&mut self, profile: u8) -> Result<Vec<(u8, [Record; 2])>, String> {
        (self.buttons.iter())
            .map(|&button| Ok((button, button_records(&mut self.peripheral, profile, button)?)))
            .collect()
    }

    /// Writes one layer, and checks that the device keeps it, and the other layer as it was: one
    /// reply holds both.
    fn write(&mut self, record: &Record) -> Result<(), String> {
        let (profile, button, layer) = (record[0], record[1], usize::from(record[2] != 0));
        let failed = |e: String| format!("button {button:#04x}: {e}");
        let action = |record: &Record| ButtonRecord::from_bytes(record).action;
        let before = button_records(&mut self.peripheral, profile, button).map_err(failed)?;
        self.peripheral.write(ble::keys::set_button(profile, button), record).map_err(failed)?;
        let after = button_records(&mut self.peripheral, profile, button).map_err(failed)?;
        if action(&after[layer]) != action(record) {
            return Err(format!("button {button:#04x} did not keep the new setting"));
        }
        if action(&after[1 - layer]) != action(&before[1 - layer]) {
            return Err(format!("button {button:#04x} changed on its other layer as well"));
        }
        Ok(())
    }
}

/// The profiles the device holds, and the one it uses.
fn profiles(peripheral: &mut Peripheral) -> Result<(Vec<u8>, u8), String> {
    let profiles = ble::decode::profiles(&peripheral.read(ble::keys::PROFILES)?);
    let active =
        ble::decode::active_profile(&peripheral.read(ble::keys::ACTIVE_PROFILE)?).ok_or("no profile in use")?;
    Ok((profiles, active))
}

/// The profile `device` uses.
pub(crate) fn active_profile(link: &mut dyn BluetoothLink, device: &str) -> Result<u8, String> {
    profiles(&mut Peripheral::find(link, device)?).map(|(_, active)| active)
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
    let mut peripheral = Peripheral::find(link, device)?;
    let (held, active) = profiles(&mut peripheral)?;
    if from.is_some_and(|from| from != active) {
        return Ok(None);
    }
    if !held.contains(&profile) {
        return Err(format!("the device holds no profile {profile}"));
    }
    if active != profile {
        switch(&mut peripheral, profile)?;
    }
    Ok(Some(active))
}

/// Puts `profile` in use, and checks that the device did.
fn switch(peripheral: &mut Peripheral, profile: u8) -> Result<(), String> {
    peripheral.write(ble::keys::SET_ACTIVE_PROFILE, &[profile])?;
    let (_, now) = profiles(peripheral)?;
    if now != profile {
        return Err(format!("the device stayed on profile {now}"));
    }
    Ok(())
}

/// Creates a profile in the first empty slot of `device`, as Synapse does over Bluetooth (the steps
/// `ble::keys` lists), and returns its slot. It is named "Profile N" for Synapse, with the owner of
/// another of the device's profiles, which Synapse takes. It holds what the slot held: the
/// device's default settings in a slot never used. It writes to the device's memory: only on the
/// user's request.
pub(crate) fn create_profile(link: &mut dyn BluetoothLink, device: &str) -> Result<u8, String> {
    use ble::keys;
    let mut peripheral = Peripheral::find(link, device)?;
    let (held, _) = held_profiles(&mut peripheral)?;
    let slot = (2..=SLOTS).find(|slot| !held.contains(slot)).ok_or("the device holds as many profiles as it can")?;
    let owner = held
        .iter()
        .find_map(|&profile| read_metadata(&mut peripheral, profile).ok().as_deref().and_then(ble::decode::owner));
    let metadata =
        ble::metadata(new_uuid()?, &format!("Profile {slot}"), owner.as_deref().unwrap_or(ble::FALLBACK_OWNER));
    // The slot still empty right before the first write: the device may have changed meanwhile.
    if held_profiles(&mut peripheral)?.0.contains(&slot) {
        return Err(format!("profile {slot} appeared on the device: nothing was written"));
    }
    let failed = |e: String| format!("profile {slot}: {e}");
    peripheral.write(keys::delete_profile(slot), &[]).map_err(failed)?;
    peripheral.write(keys::prepare_profile(slot), &[0]).map_err(failed)?;
    if peripheral.read(keys::profile_state(slot)).map_err(failed)?.first() != Some(&1) {
        return Err(failed("the device did not get the slot ready".into()));
    }
    peripheral.write(keys::apply_profile(slot), &[0]).map_err(failed)?;
    peripheral.write(keys::add_profile(slot), &[]).map_err(failed)?;
    // From here on the device may hold the profile: a failure says so, for the user to delete it.
    let created = |e: String| format!("profile {slot} was created, but {e}: delete it and create another one");
    for offset in ble::METADATA_OFFSETS {
        let piece = ble::metadata_piece(offset, &metadata);
        peripheral.write(keys::set_profile_metadata(slot), &piece).map_err(|e| created(format!("its name: {e}")))?;
    }
    if !held_profiles(&mut peripheral).map_err(created)?.0.contains(&slot) {
        return Err(format!("the device did not create profile {slot}"));
    }
    if read_metadata(&mut peripheral, slot).map_err(created)? != metadata {
        return Err(created("the device did not keep its name".into()));
    }
    Ok(slot)
}

/// The metadata of `profile`, read piece by piece.
fn read_metadata(peripheral: &mut Peripheral, profile: u8) -> Result<Vec<u8>, String> {
    let mut metadata = vec![0; ble::METADATA_LEN];
    for offset in ble::METADATA_OFFSETS {
        let reply = peripheral.ask(ble::keys::profile_metadata(profile), &ble::metadata_request(offset))?;
        let piece = ble::decode::metadata_piece(&reply, offset).ok_or("the metadata of another offset")?;
        let end = offset + usize::from(ble::metadata_request(offset)[2]);
        if piece.len() < end - offset {
            return Err("a piece of metadata too short".into());
        }
        metadata[offset..end].copy_from_slice(&piece[..end - offset]);
    }
    Ok(metadata)
}

/// The profiles the device holds and the one it uses, which must be one of them: a device that
/// says otherwise is not written to.
fn held_profiles(peripheral: &mut Peripheral) -> Result<(Vec<u8>, u8), String> {
    let (held, active) = profiles(peripheral)?;
    if !held.contains(&active) {
        return Err(format!("the device uses profile {active}, which it does not list: nothing was written"));
    }
    Ok((held, active))
}

/// A random UUID, version 4, for a new profile's metadata.
fn new_uuid() -> Result<[u8; 16], String> {
    let mut uuid = [0; 16];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut random| random.read_exact(&mut uuid))
        .map_err(|e| format!("a random identifier: {e}"))?;
    uuid[6] = uuid[6] & 0x0F | 0x40;
    uuid[8] = uuid[8] & 0x3F | 0x80;
    Ok(uuid)
}

/// Deletes the profile in `slot` of `device`, after a backup of its buttons in the configuration
/// folder, and after putting another profile in use if the device uses it. The device keeps its
/// first profile. It writes to the device's memory: only on the user's request.
pub(crate) fn delete_profile(
    link: &mut dyn BluetoothLink,
    device: &str,
    config: &Config,
    slot: u8,
) -> Result<(), String> {
    let mut memory = BluetoothMemory::new(link, device)?;
    let (held, _) = held_profiles(&mut memory.peripheral)?;
    if !held.contains(&slot) {
        return Ok(());
    }
    if slot == 1 || held.len() < 2 {
        return Err("the device keeps its first profile".into());
    }
    let before = memory.records(slot)?;
    razer_buttons::keep(config, device, slot, &before)?;
    // The profile in use read again: it may have changed on the device during the backup.
    let (held, active) = held_profiles(&mut memory.peripheral)?;
    if !held.contains(&slot) {
        return Ok(());
    }
    if active == slot {
        let other = onboard::other_profile(&held, slot).ok_or("the device keeps one profile at least")?;
        switch(&mut memory.peripheral, other)?;
    }
    memory.peripheral.write(ble::keys::delete_profile(slot), &[])?;
    if profiles(&mut memory.peripheral)?.0.contains(&slot) {
        return Err(format!("the device did not delete profile {slot}"));
    }
    Ok(())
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
        fn peripheral(&mut self, _: &str) -> Result<String, String> {
            Ok("A".into())
        }

        fn request(&mut self, _: &str, key: ble::Key, payload: &[u8]) -> Result<Vec<u8>, String> {
            match key {
                ble::keys::PROFILES => Ok(vec![1, 2]),
                ble::keys::ACTIVE_PROFILE => Ok(vec![self.active]),
                ble::keys::SET_ACTIVE_PROFILE => {
                    self.writes.push((key, payload.to_vec()));
                    self.active = payload[0];
                    Ok(Vec::new())
                }
                _ => Err("unexpected request".into()),
            }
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

    /// A Basilisk V3 Pro over Bluetooth: the profiles it holds, its buttons as `08 84` gives them,
    /// and its profiles' metadata, writes applied.
    #[derive(Clone)]
    struct Memory {
        held: Vec<u8>,
        active: u8,
        buttons: HashMap<(u8, u8), Vec<u8>>,
        metadata: HashMap<u8, Vec<u8>>,
        /// The slot `profile_state` says is ready.
        prepared: Option<u8>,
    }

    impl Default for Memory {
        fn default() -> Memory {
            Memory { held: vec![1, 2], active: 2, buttons: HashMap::new(), metadata: HashMap::new(), prepared: None }
        }
    }

    impl Memory {
        fn payload(&self, profile: u8, button: u8) -> Vec<u8> {
            // A button not set is a mouse button of its own number on both layers.
            self.buttons.get(&(profile, button)).cloned().unwrap_or_else(|| {
                let mut payload = vec![button, 0, 1, 1, 1, 1, button, button];
                payload.resize(16, 0);
                payload
            })
        }
    }

    /// Basilisk V3 Pros over Bluetooth, by peripheral. `A` answers for `068e:00ac` until request
    /// `swap_at`, when `B` takes its place.
    struct Buttons {
        mice: HashMap<String, Memory>,
        connected: String,
        requests: usize,
        swap_at: Option<usize>,
        /// A button write changes both layers, as a device that ignored the layer would.
        clobbers: bool,
        /// The peripheral of each button write.
        writes: Vec<String>,
        /// The key of every other write.
        steps: Vec<ble::Key>,
        /// The link fails after this write.
        fail_after: Option<ble::Key>,
        broken: bool,
        /// The piece of metadata at this offset is acknowledged, not kept.
        forgets: Option<usize>,
        /// At this request, the mouse puts this profile in use, as its profile button would.
        moves_to: Option<(usize, u8)>,
    }

    impl Default for Buttons {
        fn default() -> Buttons {
            let mice = HashMap::from([("A".to_string(), Memory::default()), ("B".to_string(), Memory::default())]);
            Buttons {
                mice,
                connected: "A".into(),
                requests: 0,
                swap_at: None,
                clobbers: false,
                writes: Vec::new(),
                steps: Vec::new(),
                fail_after: None,
                broken: false,
                forgets: None,
                moves_to: None,
            }
        }
    }

    impl BluetoothLink for Buttons {
        fn peripheral(&mut self, _: &str) -> Result<String, String> {
            Ok(self.connected.clone())
        }

        fn request(&mut self, peripheral: &str, key: ble::Key, payload: &[u8]) -> Result<Vec<u8>, String> {
            self.requests += 1;
            if self.swap_at == Some(self.requests) {
                self.connected = "B".into();
            }
            if peripheral != self.connected || self.broken {
                return Err("disconnected".into());
            }
            let mouse = self.mice.get_mut(peripheral).unwrap();
            if let Some((at, profile)) = self.moves_to
                && at == self.requests
            {
                mouse.active = profile;
            }
            let offset = |payload: &[u8], at: usize| usize::from(u16::from_le_bytes([payload[at], payload[at + 1]]));
            let refused = Err("refused (Rejected)".to_string());
            match key {
                ble::keys::PROFILES => return Ok(mouse.held.clone()),
                ble::keys::ACTIVE_PROFILE => return Ok(vec![mouse.active]),
                [0x08, 0x84, profile, button] => return Ok(mouse.payload(profile, button)),
                [0x01, 0x8C, profile, 0] => return Ok(vec![u8::from(mouse.prepared == Some(profile))]),
                [0x03, 0x84, profile, 0] => {
                    let (at, len) = (offset(payload, 0), offset(payload, 2));
                    let metadata = mouse.metadata.get(&profile).cloned().unwrap_or(vec![0; ble::METADATA_LEN]);
                    return Ok([&payload[..2], &metadata[at..at + len]].concat());
                }
                [0x08, 0x04, profile, button] => {
                    self.writes.push(peripheral.to_string());
                    let mut stored = mouse.payload(profile, button);
                    let layers: &[usize] = if self.clobbers { &[0, 1] } else { &[usize::from(payload[2])] };
                    for layer in layers {
                        for (i, byte) in payload[3..].iter().enumerate() {
                            stored[2 + 2 * i + layer] = *byte;
                        }
                    }
                    mouse.buttons.insert((profile, button), stored);
                    return Ok(Vec::new());
                }
                ble::keys::SET_ACTIVE_PROFILE if !mouse.held.contains(&payload[0]) => return refused,
                ble::keys::SET_ACTIVE_PROFILE => mouse.active = payload[0],
                [0x03, 0x04, profile, 0] if !mouse.held.contains(&profile) => return refused,
                [0x03, 0x04, _, 0] if self.forgets == Some(offset(payload, 2)) => {}
                [0x03, 0x04, profile, 0] => {
                    let at = offset(payload, 2);
                    let metadata = mouse.metadata.entry(profile).or_insert(vec![0; ble::METADATA_LEN]);
                    let end = (at + payload.len() - 4).min(ble::METADATA_LEN);
                    metadata[at..end].copy_from_slice(&payload[4..4 + end - at]);
                }
                [0x03, 0x06, profile, 0] => mouse.held.retain(|&held| held != profile),
                [0x08, 0x05, profile, 0] => mouse.prepared = Some(profile),
                [0x08, 0x07, _, 0] => {}
                [0x03, 0x05, profile, 0] => {
                    mouse.held.push(profile);
                    mouse.held.sort();
                }
                _ => return Err("unexpected request".into()),
            }
            self.steps.push(key);
            self.broken = self.fail_after == Some(key);
            Ok(Vec::new())
        }
    }

    fn f17() -> neuron_devices::razer::mapping::Action {
        neuron_devices::razer::mapping::Action::Key { modifiers: 0, key: neuron_core::Key::from_name("f17").unwrap() }
    }

    /// Saves F17 on the normal layer of buttons 4 and 5 of profile 2, as the device page does.
    fn save_f17(mouse: &mut Buttons, name: &str) -> Result<crate::razer_buttons::ProfileButtons, String> {
        use crate::razer_buttons::ButtonChange;
        use neuron_devices::razer::mapping::Action;
        let dir = std::env::temp_dir().join(format!("neuron-ble-{name}-{}", std::process::id()));
        let config = crate::config::Config::new(&dir);
        let change =
            |button| ButtonChange { button, hypershift: false, was: Action::MouseButton { button }, action: f17() };
        let mut memory = BluetoothMemory::new(mouse, "068e:00ac")?;
        let saved = crate::razer_buttons::save(&mut memory, "068e:00ac", &config, 2, &[change(4), change(5)]);
        let _ = std::fs::remove_dir_all(dir);
        saved
    }

    #[test]
    fn a_save_never_reaches_a_mouse_that_took_the_place_of_the_one_found() {
        let mut whole = Buttons::default();
        save_f17(&mut whole, "whole").unwrap();
        let requests = whole.requests;
        assert_eq!(whole.writes, ["A", "A"]);
        // B takes A's place at any request of the save: nothing is written to it.
        for swap_at in 1..=requests {
            let mut mouse = Buttons { swap_at: Some(swap_at), ..Buttons::default() };
            assert!(save_f17(&mut mouse, "swap").is_err(), "B in A's place at request {swap_at}");
            assert!(!mouse.writes.contains(&"B".to_string()), "B in A's place at request {swap_at}");
        }
    }

    #[test]
    fn a_write_that_changes_the_other_layer_stops_the_save() {
        let mut mouse = Buttons { clobbers: true, ..Buttons::default() };
        let error = save_f17(&mut mouse, "clobber").unwrap_err();
        assert!(error.contains("other layer"), "{error}");
        assert_eq!(mouse.writes.len(), 1, "the save stops at the first write");
    }

    #[test]
    fn a_button_is_revealed_only_while_it_holds_the_action_the_page_read() {
        use neuron_core::Key;
        use neuron_devices::razer::mapping::Action;
        let ctrl = |key| Action::Key { modifiers: 0x01, key: Key::from_name(key).unwrap() };
        // The scroll mode button (0x6A) sends Ctrl+↓: Ctrl+↑ is a combination too.
        let mut mouse = Buttons::default();
        let mut payload = vec![0x6a, 0, 2, 2, 2, 2, 1, 1, 0x51, 0x51];
        payload.resize(16, 0);
        mouse.mice.get_mut("A").unwrap().buttons.insert((2, 0x6a), payload);
        let dir = std::env::temp_dir().join(format!("neuron-ble-reveal-{}", std::process::id()));
        let config = crate::config::Config::new(&dir);
        let reveal = |mouse: &mut Buttons, seen: &Action| {
            let mut memory = BluetoothMemory::new(mouse, "068e:00ac")?;
            crate::razer_buttons::reveal(&mut memory, "068e:00ac", &config, "scroll_mode", 2, seen)
        };
        assert!(reveal(&mut mouse, &ctrl("up")).is_err(), "the page read another combination");
        assert!(mouse.writes.is_empty());
        reveal(&mut mouse, &ctrl("down")).unwrap();
        assert_eq!(mouse.writes, ["A"]);
        let [normal, shifted] =
            button_records(&mut Peripheral::find(&mut mouse, "068e:00ac").unwrap(), 2, 0x6a).unwrap();
        let f18 = Action::Key { modifiers: 0, key: Key::from_name("f18").unwrap() };
        assert_eq!(ButtonRecord::from_bytes(&normal).action, f18);
        assert_eq!(ButtonRecord::from_bytes(&shifted).action, ctrl("down"), "Hypershift kept");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_bluetooth_mouse_s_buttons_are_read_and_written_as_over_usb() {
        use neuron_core::Key;
        use neuron_devices::razer::mapping::Action;
        let mut mouse = Buttons::default();
        // The wheel of profile 2, as read on 2026-12-11: a click, Ctrl+↑ under Hypershift.
        let wheel = "03 01 01 02 01 02 03 01 00 52 00 00 00 00 00 00";
        let bytes = wheel.split(' ').map(|b| u8::from_str_radix(b, 16).unwrap()).collect();
        mouse.mice.get_mut("A").unwrap().buttons.insert((2, 3), bytes);
        let mut memory = BluetoothMemory::new(&mut mouse, "068e:00ac").unwrap();
        let read = crate::razer_buttons::read(&mut memory, 2).unwrap();
        assert_eq!(read.buttons.len(), 13, "the model's buttons");
        let wheel = read.buttons.iter().find(|b| b.button == 3).unwrap();
        let up = Action::Key { modifiers: 0x01, key: Key::from_name("up").unwrap() };
        assert_eq!((&wheel.normal, &wheel.hypershift), (&Action::MouseButton { button: 3 }, &up));
        // F17 under Hypershift: written on that layer only, then read back.
        memory.write(&ButtonRecord::on_layer(2, 3, true, f17()).to_bytes()).unwrap();
        let [normal, shifted] = button_records(&mut Peripheral::find(&mut mouse, "068e:00ac").unwrap(), 2, 3).unwrap();
        assert_eq!(ButtonRecord::from_bytes(&normal).action, Action::MouseButton { button: 3 });
        assert_eq!(ButtonRecord::from_bytes(&shifted).action, f17());
        assert!(crate::razer_buttons::read(&mut BluetoothMemory::new(&mut mouse, "068e:00ac").unwrap(), 4).is_err());
    }

    #[test]
    fn a_profile_is_created_as_synapse_does() {
        use ble::keys;
        let mut mouse = Buttons::default();
        // Profile 1 has an owner Synapse takes: the new profile gets it.
        let owner = "0123456789abcdef".repeat(4);
        let metadata = ble::metadata([7; 16], "Default", &owner).to_vec();
        mouse.mice.get_mut("A").unwrap().metadata.insert(1, metadata);
        assert_eq!(create_profile(&mut mouse, "068e:00ac"), Ok(3));
        let set_metadata = [keys::set_profile_metadata(3); 4];
        let steps = [keys::delete_profile(3), keys::prepare_profile(3), keys::apply_profile(3), keys::add_profile(3)];
        assert_eq!(mouse.steps, [&steps[..], &set_metadata[..]].concat());
        let a = &mouse.mice["A"];
        assert_eq!(a.held, [1, 2, 3]);
        assert_eq!(&a.metadata[&3][0x10..0x1A], b"Profile 3\0");
        assert_eq!(ble::decode::owner(&a.metadata[&3]), Some(owner));
        // No owner Synapse takes on the mouse: OpenSnek's.
        let mut mouse = Buttons::default();
        create_profile(&mut mouse, "068e:00ac").unwrap();
        assert_eq!(ble::decode::owner(&mouse.mice["A"].metadata[&3]).as_deref(), Some(ble::FALLBACK_OWNER));
        // Every slot taken.
        let mut mouse = Buttons::default();
        mouse.mice.get_mut("A").unwrap().held = vec![1, 2, 3, 4, 5];
        assert!(create_profile(&mut mouse, "068e:00ac").is_err());
        assert!(mouse.steps.is_empty());
    }

    #[test]
    fn a_profile_is_created_only_on_what_the_device_says_and_checked_after() {
        use ble::keys;
        let a = |mouse: &mut Buttons| mouse.mice.get_mut("A").unwrap().clone();
        // The device uses a profile it does not list: nothing is written.
        let mut mouse = Buttons::default();
        mouse.mice.get_mut("A").unwrap().held = vec![1];
        assert!(create_profile(&mut mouse, "068e:00ac").is_err());
        assert!(mouse.steps.is_empty());
        // The link fails once the slot is taken: the error names the profile created.
        let mut mouse = Buttons { fail_after: Some(keys::add_profile(3)), ..Buttons::default() };
        let error = create_profile(&mut mouse, "068e:00ac").unwrap_err();
        assert!(error.contains("profile 3 was created"), "{error}");
        assert_eq!(a(&mut mouse).held, [1, 2, 3]);
        // A piece of the name acknowledged but not kept.
        let mut mouse = Buttons { forgets: Some(0x98), ..Buttons::default() };
        let error = create_profile(&mut mouse, "068e:00ac").unwrap_err();
        assert!(error.contains("did not keep its name"), "{error}");
    }

    #[test]
    fn a_profile_put_in_use_during_the_backup_gives_way_before_it_is_deleted() {
        let dir = std::env::temp_dir().join(format!("neuron-ble-moved-{}", std::process::id()));
        let config = Config::new(&dir);
        // On profile 1, the profile button puts profile 2 in use while its buttons are kept.
        let mut mouse = Buttons { moves_to: Some((5, 2)), ..Buttons::default() };
        mouse.mice.get_mut("A").unwrap().active = 1;
        delete_profile(&mut mouse, "068e:00ac", &config, 2).unwrap();
        assert_eq!(mouse.steps, [ble::keys::SET_ACTIVE_PROFILE, ble::keys::delete_profile(2)]);
        assert_eq!((mouse.mice["A"].held.clone(), mouse.mice["A"].active), (vec![1], 1));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_profile_in_use_gives_way_before_it_is_deleted() {
        let dir = std::env::temp_dir().join(format!("neuron-ble-delete-{}", std::process::id()));
        let config = Config::new(&dir);
        let mut mouse = Buttons::default();
        delete_profile(&mut mouse, "068e:00ac", &config, 2).unwrap();
        assert_eq!(mouse.steps, [ble::keys::SET_ACTIVE_PROFILE, ble::keys::delete_profile(2)]);
        assert_eq!((mouse.mice["A"].held.clone(), mouse.mice["A"].active), (vec![1], 1));
        let backups = std::fs::read_dir(dir.join("backups")).unwrap().count();
        assert_eq!(backups, 1, "its buttons kept first");
        // Gone already: done. The first profile stays.
        delete_profile(&mut mouse, "068e:00ac", &config, 2).unwrap();
        assert!(delete_profile(&mut mouse, "068e:00ac", &config, 1).is_err());
        assert_eq!(mouse.steps.len(), 2);
        let _ = std::fs::remove_dir_all(dir);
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
