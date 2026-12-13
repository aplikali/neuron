//! Caps Lock on macOS, which handles the key itself before any app, so an event tap can neither
//! take nor change it. For a device whose Caps Lock the profile gives an action, the input service
//! has the system remap that device's key to `CAPS_LOCK_STAND_IN` (`hidutil`'s `UserKeyMapping`, on
//! that device's services, until it is unplugged), and the router reads it back as Caps Lock. Where
//! Caps Lock keeps its own role, Neuron locks capitals itself (`IOHIDSetModifierLockState`).
//! Checked on macOS 27 with the Tartarus Pro, with no administrator rights (2026-12-10).

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::c_void;
use std::process::Command;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

use neuron_core::DeviceId;

use super::router::CAPS_LOCK_STAND_IN;
use crate::units;

/// The HID usage of Caps Lock, page 7 (keyboard) in the high bits, as `UserKeyMapping` names keys.
const CAPS_LOCK_USAGE: u64 = 0x7_0000_0039;

/// One entry of a `UserKeyMapping`: the key a device sends, and the key the system makes of it.
type Pair = (u64, u64);

fn stand_in() -> Pair {
    (CAPS_LOCK_USAGE, 0x7_0000_0000 | u64::from(CAPS_LOCK_STAND_IN.usage()))
}

enum Message {
    /// The devices whose Caps Lock the profile gives an action.
    Want(BTreeSet<DeviceId>),
    /// A device sent its first event through a service Neuron had not seen: plugged in again, it
    /// may have lost its remapping.
    Plugged(DeviceId),
    /// Routing stops: every device gets its Caps Lock back.
    Stop,
}

/// The Caps Lock remappings, written one at a time on a thread of their own, so that a write never
/// lands after a later one. Dropped, it gives every device its Caps Lock back, and waits for it.
pub(crate) struct Remapper {
    messages: mpsc::Sender<Message>,
    thread: Option<JoinHandle<()>>,
}

/// Asks the remapper for changes, from anywhere.
#[derive(Clone)]
pub(crate) struct Remapping(mpsc::Sender<Message>);

impl Remapping {
    pub(crate) fn want(&self, devices: BTreeSet<DeviceId>) {
        let _ = self.0.send(Message::Want(devices));
    }

    pub(crate) fn plugged(&self, device: DeviceId) {
        let _ = self.0.send(Message::Plugged(device));
    }
}

impl Remapper {
    pub(crate) fn start() -> Remapper {
        let (messages, inbox) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("neuron-caps-lock".into())
            .spawn(move || run(inbox))
            .expect("spawn the Caps Lock thread");
        Remapper { messages, thread: Some(thread) }
    }

    pub(crate) fn remapping(&self) -> Remapping {
        Remapping(self.messages.clone())
    }
}

impl Drop for Remapper {
    fn drop(&mut self) {
        let _ = self.messages.send(Message::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(inbox: mpsc::Receiver<Message>) {
    let mut wanted = BTreeSet::new();
    // The devices remapped, with the mapping each held before, to put back.
    let mut applied: BTreeMap<DeviceId, Vec<Pair>> = BTreeMap::new();
    for message in inbox {
        match message {
            Message::Want(devices) => wanted = devices,
            Message::Plugged(device) => {
                // Remapped again only when it lost it: a write releases the keys held on it.
                if let Some(before) = applied.get(&device)
                    && read(&device).is_ok_and(|now| !now.contains(&stand_in()))
                {
                    report(&device, write(&device, &with_stand_in(before)));
                }
            }
            Message::Stop => break,
        }
        reconcile(&wanted, &mut applied);
    }
    reconcile(&BTreeSet::new(), &mut applied);
}

/// Remaps the devices `wanted` that are not yet, and puts back the others. A device that could not
/// be put back stays in `applied`, to try again.
fn reconcile(wanted: &BTreeSet<DeviceId>, applied: &mut BTreeMap<DeviceId, Vec<Pair>>) {
    let gone: Vec<DeviceId> = applied.keys().filter(|device| !wanted.contains(*device)).cloned().collect();
    for device in gone {
        let result = write(&device, &applied[&device]);
        if result.is_ok() {
            applied.remove(&device);
        }
        report(&device, result);
    }
    let new: Vec<&DeviceId> = wanted.iter().filter(|device| !applied.contains_key(*device)).collect();
    for device in new {
        let before = match read(device) {
            Ok(before) => before,
            Err(e) => {
                report(device, Err(e));
                continue;
            }
        };
        let result = write(device, &with_stand_in(&before));
        if result.is_ok() {
            applied.insert(device.clone(), before);
        }
        report(device, result);
    }
}

fn report(device: &DeviceId, result: Result<(), String>) {
    if let Err(e) = result {
        eprintln!("[input] Caps Lock of {}: {e}", device.0);
    }
}

/// `mapping` with Caps Lock sent as its stand-in, in place of what it was mapped to.
fn with_stand_in(mapping: &[Pair]) -> Vec<Pair> {
    let mut pairs: Vec<Pair> = mapping.iter().copied().filter(|(from, _)| *from != CAPS_LOCK_USAGE).collect();
    pairs.push(stand_in());
    pairs
}

/// The USB vendor and product ids of `device` (`1532:0244`), and where it is plugged in when it is
/// an address (`units::address`): what events are attributed to.
fn usb_ids(device: &DeviceId) -> Option<(u16, u16, Option<u32>)> {
    let (connection, location) = units::split_address(&device.0)?;
    let (vendor, product) = connection.split_once(':')?;
    let hex = |part: &str| {
        (part.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)))
            .then(|| u16::from_str_radix(part, 16).ok())
            .flatten()
    };
    Some((hex(vendor)?, hex(product)?, location))
}

/// Whether `device` is named as events name it, by lowercase USB ids, and where it is plugged in
/// for a device told apart by it: one with another name would be remapped without its events ever
/// being read back.
pub(crate) fn remappable(device: &DeviceId) -> bool {
    usb_ids(device).is_some()
}

fn hidutil(device: &DeviceId, args: &[&str]) -> Result<String, String> {
    let (vendor, product, location) = usb_ids(device).ok_or("not a USB device id")?;
    // Checked on macOS 27 with two identical receivers (2026-12-13): `LocationID` matches only the
    // services of the one plugged in there.
    let matching = match location {
        Some(location) => format!(r#"{{"VendorID":{vendor},"ProductID":{product},"LocationID":{location}}}"#),
        None => format!(r#"{{"VendorID":{vendor},"ProductID":{product}}}"#),
    };
    let output = Command::new("/usr/bin/hidutil")
        .args(["property", "--matching", &matching])
        .args(args)
        .output()
        .map_err(|e| format!("hidutil: {e}"))?;
    if !output.status.success() {
        return Err(format!("hidutil: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The `UserKeyMapping` of `device`: that of its first service that has one, as the services of one
/// device get the same.
fn read(device: &DeviceId) -> Result<Vec<Pair>, String> {
    hidutil(device, &["--get", "UserKeyMapping"]).map(|text| parse(&text))
}

fn write(device: &DeviceId, mapping: &[Pair]) -> Result<(), String> {
    let pairs: Vec<String> = (mapping.iter())
        .map(|(from, to)| format!(r#"{{"HIDKeyboardModifierMappingSrc":{from},"HIDKeyboardModifierMappingDst":{to}}}"#))
        .collect();
    hidutil(device, &["--set", &format!(r#"{{"UserKeyMapping":[{}]}}"#, pairs.join(","))]).map(drop)
}

/// The mapping of the first service with one in `hidutil property --get UserKeyMapping`'s output:
/// a line per service (`<RegistryID> UserKeyMapping (null)`, or `(` and a `{ … }` block per entry).
fn parse(text: &str) -> Vec<Pair> {
    let mut pairs = Vec::new();
    let (mut from, mut to) = (None, None);
    for line in text.lines().skip(1) {
        let line = line.trim();
        // The next service's: the first one with a mapping is enough.
        if line.contains("UserKeyMapping") {
            if !pairs.is_empty() {
                break;
            }
            continue;
        }
        let number = |name: &str| {
            line.strip_prefix(name)?.trim().strip_prefix('=')?.trim().trim_end_matches(';').parse::<u64>().ok()
        };
        if let Some(value) = number("HIDKeyboardModifierMappingSrc") {
            from = Some(value);
        } else if let Some(value) = number("HIDKeyboardModifierMappingDst") {
            to = Some(value);
        } else if line.starts_with('}')
            && let (Some(from), Some(to)) = (from.take(), to.take())
        {
            pairs.push((from, to));
        }
    }
    pairs
}

type IoObject = u32;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(name: *const std::ffi::c_char) -> *mut c_void;
    fn IOServiceGetMatchingService(main_port: u32, matching: *mut c_void) -> IoObject;
    fn IOServiceOpen(service: IoObject, owning_task: u32, kind: u32, connect: *mut IoObject) -> i32;
    fn IOServiceClose(connect: IoObject) -> i32;
    fn IOObjectRelease(object: IoObject) -> i32;
    fn IOHIDGetModifierLockState(handle: IoObject, selector: i32, state: *mut bool) -> i32;
    fn IOHIDSetModifierLockState(handle: IoObject, selector: i32, state: bool) -> i32;
}

unsafe extern "C" {
    static mach_task_self_: u32;
}

/// `kIOHIDParamConnectType`, and `kIOHIDCapsLockState`.
const PARAM_CONNECT: u32 = 1;
const CAPS_LOCK_STATE: i32 = 1;

/// Locks capitals, or unlocks them, as a press of Caps Lock does.
pub(crate) fn toggle() {
    // SAFETY: plain IOKit calls on objects this function opens and releases.
    unsafe {
        let service = IOServiceGetMatchingService(0, IOServiceMatching(c"IOHIDSystem".as_ptr()));
        if service == 0 {
            return;
        }
        let mut connect = 0;
        let opened = IOServiceOpen(service, mach_task_self_, PARAM_CONNECT, &mut connect);
        IOObjectRelease(service);
        if opened != 0 {
            return;
        }
        let mut locked = false;
        if IOHIDGetModifierLockState(connect, CAPS_LOCK_STATE, &mut locked) == 0 {
            IOHIDSetModifierLockState(connect, CAPS_LOCK_STATE, !locked);
        }
        IOServiceClose(connect);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `hidutil`'s output for the Tartarus Pro's three services (2026-12-10), with and without a
    /// mapping.
    #[test]
    fn reads_what_hidutil_prints() {
        let mapped = "RegistryID  Key                   Value
10000179e   UserKeyMapping   (
        {
        HIDKeyboardModifierMappingDst = 30064771183;
        HIDKeyboardModifierMappingSrc = 30064771129;
    },
        {
        HIDKeyboardModifierMappingDst = 30064771113;
        HIDKeyboardModifierMappingSrc = 30064771300;
    }
)
10000172f   UserKeyMapping   (
        {
        HIDKeyboardModifierMappingDst = 30064771183;
        HIDKeyboardModifierMappingSrc = 30064771129;
    }
)
";
        assert_eq!(parse(mapped), [(0x7_0000_0039, 0x7_0000_006F), (0x7_0000_00E4, 0x7_0000_0029)]);
        let none = "RegistryID  Key                   Value\n10000179e   UserKeyMapping   (null)\n10000172f   UserKeyMapping   (null)\n";
        assert_eq!(parse(none), []);
        let empty = "RegistryID  Key                   Value\n10000179e   UserKeyMapping   (\n)\n";
        assert_eq!(parse(empty), []);
        // The user's own mapping stays; Caps Lock's is replaced.
        let theirs = [(0x7_0000_00E4, 0x7_0000_0029), (CAPS_LOCK_USAGE, 0x7_0000_0029)];
        assert_eq!(with_stand_in(&theirs), [(0x7_0000_00E4, 0x7_0000_0029), stand_in()]);
    }

    #[test]
    fn only_devices_named_as_events_name_them_are_remapped() {
        assert!(remappable(&"1532:0244".into()));
        assert!(!remappable(&"05AC:0342".into()));
        assert!(!remappable(&"service:1a2b".into()));
        assert!(!remappable(&"1532:244".into()));
        assert_eq!(usb_ids(&"1532:00ab@02144140".into()), Some((0x1532, 0x00ab, Some(0x0214_4140))));
        assert!(!remappable(&"1532:00ab@port".into()));
    }
}
