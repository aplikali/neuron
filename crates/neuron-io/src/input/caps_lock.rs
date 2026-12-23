//! Caps Lock on macOS, which handles the key itself before any app, so an event tap can neither
//! take nor change it. For a device whose Caps Lock the profile gives an action, the input service
//! has the system remap that device's key to a stand-in (`hidutil`'s `UserKeyMapping`, on
//! that device's services, until it is unplugged), and the router reads it back as Caps Lock. Where
//! Caps Lock keeps its own role, Neuron locks capitals itself (`IOHIDSetModifierLockState`).
//! Checked on macOS 27 with the Tartarus Pro, with no administrator rights (2026-12-10).
//!
//! The remapping outlives Neuron: what each device held before is also in a file, from which the
//! next launch puts it back when Neuron could not, after a crash or a forced quit.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::c_void;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::{fs, io};

use neuron_core::{DeviceId, Key};

use super::router::KEYPAD_COMMA;
use crate::config::write_json;
use crate::units;

/// The HID usage of Caps Lock, page 7 (keyboard) in the high bits, as `UserKeyMapping` names keys.
const CAPS_LOCK_USAGE: u64 = 0x7_0000_0039;

/// One entry of a `UserKeyMapping`: the key a device sends, and the key the system makes of it.
type Pair = (u64, u64);

/// Keep the tested F20 route for Razer and Dygma. Ordinary keyboards
/// expose F20 as a separate input, including through the VIA editor.
pub(crate) fn replacement(device: &DeviceId) -> Key {
    let connection = units::connection(&device.0);
    if units::gives_serial(connection) || crate::is_dygma(connection) { Key::F20 } else { KEYPAD_COMMA }
}

fn stand_in(device: &DeviceId) -> Pair {
    (CAPS_LOCK_USAGE, 0x7_0000_0000 | u64::from(replacement(device).usage()))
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
    /// `file` holds the mappings to put back (`Applied`).
    pub(crate) fn start(file: PathBuf) -> Remapper {
        let (messages, inbox) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("neuron-caps-lock".into())
            .spawn(move || run(inbox, Applied::open(file, Hidutil)))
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

/// Gives the devices listed in `file` their Caps Lock back, when Neuron stopped without doing it.
/// Routing must not be running.
pub fn restore_caps_lock(file: PathBuf) {
    Applied::open(file, Hidutil).reconcile(&BTreeSet::new());
}

fn run(inbox: mpsc::Receiver<Message>, mut applied: Applied<impl Mappings>) {
    let mut wanted = BTreeSet::new();
    // Before any new remapping: what an earlier run left is not a device's own mapping.
    applied.reconcile(&wanted);
    for message in inbox {
        match message {
            Message::Want(devices) => wanted = devices,
            Message::Plugged(device) => applied.forget_if_lost(&device),
            Message::Stop => break,
        }
        applied.reconcile(&wanted);
    }
    applied.reconcile(&BTreeSet::new());
}

/// Where the mappings of the devices are read and written: the system's, except in tests.
trait Mappings {
    /// The mapping `device` holds now, or `None` when it is not connected.
    fn read(&self, device: &DeviceId) -> Result<Option<Vec<Pair>>, String>;
    fn write(&self, device: &DeviceId, mapping: &[Pair]) -> Result<(), String>;
}

/// The devices remapped, with the mapping each held before, to put back. `file` holds the same as
/// long as there are any.
struct Applied<M> {
    before: BTreeMap<DeviceId, Vec<Pair>>,
    file: PathBuf,
    mappings: M,
}

impl<M: Mappings> Applied<M> {
    fn open(file: PathBuf, mappings: M) -> Self {
        let before = match fs::read_to_string(&file) {
            Ok(text) => serde_json::from_str(&text).map_err(|e| e.to_string()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(e) => Err(e.to_string()),
        };
        let before = before.unwrap_or_else(|e| {
            eprintln!("[input] {}: {e}", file.display());
            BTreeMap::new()
        });
        Applied { before, file, mappings }
    }

    /// A file that cannot be written leaves Caps Lock working, but not put back after a crash.
    fn save(&self) {
        let saved = if self.before.is_empty() {
            fs::remove_file(&self.file).or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
        } else {
            write_json(&self.file, &self.before)
        };
        if let Err(e) = saved {
            eprintln!("[input] {}: {e}", self.file.display());
        }
    }

    /// Reconnecting may bring a different mapping for the same model. Reconcile from its current
    /// mapping only if it lost our entry.
    fn forget_if_lost(&mut self, device: &DeviceId) {
        if self.before.contains_key(device)
            && matches!(self.mappings.read(device), Ok(Some(now)) if !now.contains(&stand_in(device)))
        {
            self.before.remove(device);
            self.save();
        }
    }

    /// Remaps the devices `wanted` that are not yet, and puts back the others. A device that could
    /// not be put back stays, to try again.
    fn reconcile(&mut self, wanted: &BTreeSet<DeviceId>) {
        let gone: Vec<DeviceId> = self.before.keys().filter(|device| !wanted.contains(*device)).cloned().collect();
        for device in gone {
            let result = self.put_back(&device);
            if result.is_ok() {
                self.before.remove(&device);
                self.save();
            }
            report(&device, result);
        }
        let new: Vec<&DeviceId> = wanted.iter().filter(|device| !self.before.contains_key(*device)).collect();
        for device in new {
            let result = self.remap(device);
            report(device, result);
        }
    }

    fn put_back(&self, device: &DeviceId) -> Result<(), String> {
        // An unplugged device lost its remapping with its services.
        let Some(now) = self.mappings.read(device)? else { return Ok(()) };
        match restore(device, &self.before[device], &now) {
            Some(restored) => self.mappings.write(device, &restored),
            None => Ok(()),
        }
    }

    fn remap(&mut self, device: &DeviceId) -> Result<(), String> {
        let before = self.mappings.read(device)?.ok_or("no matching HID service")?;
        let remapped = with_stand_in(device, &before);
        // The file first: a crash in between leaves nothing to put back, which `restore` sees.
        self.before.insert(device.clone(), before);
        self.save();
        let result = self.mappings.write(device, &remapped);
        if result.is_err() {
            self.before.remove(device);
            self.save();
        }
        result
    }
}

fn report(device: &DeviceId, result: Result<(), String>) {
    if let Err(e) = result {
        eprintln!("[input] Caps Lock of {}: {e}", device.0);
    }
}

/// `mapping` with Caps Lock sent as its stand-in, in place of what it was mapped to.
fn with_stand_in(device: &DeviceId, mapping: &[Pair]) -> Vec<Pair> {
    let mut pairs: Vec<Pair> = mapping.iter().copied().filter(|(from, _)| *from != CAPS_LOCK_USAGE).collect();
    pairs.push(stand_in(device));
    pairs
}

/// Leave later edits alone, including a replacement keyboard's own Caps Lock.
fn restore(device: &DeviceId, before: &[Pair], now: &[Pair]) -> Option<Vec<Pair>> {
    if !now.contains(&stand_in(device)) {
        return None;
    }
    if now == with_stand_in(device, before) {
        return Some(before.to_vec());
    }
    let mut result: Vec<_> = now.iter().copied().filter(|pair| *pair != stand_in(device)).collect();
    if !result.iter().any(|pair| pair.0 == CAPS_LOCK_USAGE) {
        result.extend(before.iter().filter(|pair| pair.0 == CAPS_LOCK_USAGE));
    }
    Some(result)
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
    matching(device).is_some()
}

// Keep this predicate aligned with registry::entry. The internal keyboard
// may have zero IDs. Do not match all zero-ID devices or internal pointers.
fn matching(device: &DeviceId) -> Option<String> {
    if device.0 == units::BUILT_IN_KEYBOARD {
        return Some(
            concat!(
                r#"[{"Built-In":true,"PrimaryUsagePage":1,"PrimaryUsage":6,"Transport":"FIFO"},"#,
                r#"{"Built-In":true,"PrimaryUsagePage":1,"PrimaryUsage":6,"Transport":"SPI"}]"#
            )
            .to_owned(),
        );
    }
    let (vendor, product, location) = usb_ids(device)?;
    if vendor == 0 || product == 0 {
        return None;
    }
    let mut filter = serde_json::json!({"VendorID":vendor,"ProductID":product});
    if let Some(location) = location {
        filter["LocationID"] = location.into();
    }
    if replacement(device) == KEYPAD_COMMA {
        filter["PrimaryUsagePage"] = 1.into();
        filter["PrimaryUsage"] = 6.into();
    }
    Some(filter.to_string())
}

fn hidutil(device: &DeviceId, args: &[&str]) -> Result<String, String> {
    let matching = matching(device).ok_or("invalid Caps Lock target")?;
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

struct Hidutil;

impl Mappings for Hidutil {
    fn read(&self, device: &DeviceId) -> Result<Option<Vec<Pair>>, String> {
        let text = hidutil(device, &["--get", "UserKeyMapping"])?;
        if !text.contains("UserKeyMapping") {
            return Ok(None);
        }
        if replacement(device) == KEYPAD_COMMA {
            return keyboard_mapping(&text).map(Some).ok_or("unreadable or conflicting keyboard mappings".into());
        }
        Ok(Some(parse(&text)))
    }

    fn write(&self, device: &DeviceId, mapping: &[Pair]) -> Result<(), String> {
        let pairs: Vec<String> = (mapping.iter())
            .map(|(from, to)| {
                format!(r#"{{"HIDKeyboardModifierMappingSrc":{from},"HIDKeyboardModifierMappingDst":{to}}}"#)
            })
            .collect();
        hidutil(device, &["--set", &format!(r#"{{"UserKeyMapping":[{}]}}"#, pairs.join(","))]).map(drop)
    }
}

/// A shared keyboard ID can cover multiple services. Only apply a common
/// mapping when all of them agree and every entry can be restored.
fn keyboard_mapping(text: &str) -> Option<Vec<Pair>> {
    let mut common = None;
    for block in text.split("UserKeyMapping").skip(1) {
        let block = block.trim_start();
        let pairs = if block.starts_with("(null)") {
            vec![]
        } else {
            let (body, _) = block.strip_prefix('(')?.split_once(')')?;
            let pairs = parse(body);
            if body.matches('{').count() != pairs.len()
                || body.matches('}').count() != pairs.len()
                || body.matches('=').count() != 2 * pairs.len()
                || (pairs.is_empty() && !body.trim().is_empty())
            {
                return None;
            }
            pairs
        };
        if common.as_ref().is_some_and(|previous| *previous != pairs) {
            return None;
        }
        common = Some(pairs);
    }
    common
}

/// The mapping of the first service with one in `hidutil property --get UserKeyMapping`'s output:
/// a line per service (`<RegistryID> UserKeyMapping (null)`, or `(` and a `{ … }` block per entry).
fn parse(text: &str) -> Vec<Pair> {
    let mut pairs = Vec::new();
    let (mut from, mut to) = (None, None);
    for line in text.lines() {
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
    use std::cell::{Cell, RefCell};
    use std::path::Path;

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
        assert!(keyboard_mapping(mapped).is_none());
        assert_eq!(keyboard_mapping(mapped.split("10000172f").next().unwrap()), Some(parse(mapped)));
        assert_eq!(parse(mapped), [(0x7_0000_0039, 0x7_0000_006F), (0x7_0000_00E4, 0x7_0000_0029)]);
        let none = "RegistryID  Key                   Value\n10000179e   UserKeyMapping   (null)\n10000172f   UserKeyMapping   (null)\n";
        assert_eq!(parse(none), []);
        assert_eq!(keyboard_mapping(none), Some(vec![]));
        assert_eq!(keyboard_mapping("RegistryID Key Value\n"), None);
        assert_eq!(keyboard_mapping("123 UserKeyMapping (\n{\nHIDKeyboardModifierMappingSrc = 42;\n}\n)"), None);
        let empty = "RegistryID  Key                   Value\n10000179e   UserKeyMapping   (\n)\n";
        assert_eq!(parse(empty), []);
        // The user's own mapping stays; Caps Lock's is replaced.
        let theirs = [(0x7_0000_00E4, 0x7_0000_0029), (CAPS_LOCK_USAGE, 0x7_0000_0029)];
        let tartarus = "1532:0244".into();
        assert_eq!(with_stand_in(&tartarus, &theirs), [(0x7_0000_00E4, 0x7_0000_0029), stand_in(&tartarus)]);
    }

    #[test]
    fn caps_lock_restores_only_the_mapping_it_owns() {
        let device = DeviceId::from(units::BUILT_IN_KEYBOARD);
        let before = [(CAPS_LOCK_USAGE, 1), (2, 3)];
        let active = with_stand_in(&device, &before);
        assert_eq!(restore(&device, &before, &active), Some(before.to_vec()));
        let later = [(4, 5), stand_in(&device)];
        assert_eq!(restore(&device, &before, &later), Some(vec![(4, 5), (CAPS_LOCK_USAGE, 1)]));
        let other = [(CAPS_LOCK_USAGE, 6), (7, 8)];
        assert_eq!(restore(&device, &before, &other), None);
        assert_eq!(restore(&device, &other, &with_stand_in(&device, &other)), Some(other.to_vec()));
    }

    /// The mappings of devices that are not there, and whether writing them fails.
    #[derive(Default)]
    struct Fake {
        held: RefCell<BTreeMap<DeviceId, Vec<Pair>>>,
        stuck: Cell<bool>,
    }

    impl Mappings for &Fake {
        fn read(&self, device: &DeviceId) -> Result<Option<Vec<Pair>>, String> {
            Ok(self.held.borrow().get(device).cloned())
        }

        fn write(&self, device: &DeviceId, mapping: &[Pair]) -> Result<(), String> {
            if self.stuck.get() {
                return Err("stuck".into());
            }
            self.held.borrow_mut().insert(device.clone(), mapping.to_vec());
            Ok(())
        }
    }

    /// A keyboard with a mapping of the user's own, which Neuron remapped before it crashed.
    fn crashed(fake: &Fake, file: &Path) -> (DeviceId, Vec<Pair>) {
        let (device, own) = (DeviceId::from("19f5:3246"), vec![(CAPS_LOCK_USAGE, 1), (2, 3)]);
        fake.held.borrow_mut().insert(device.clone(), own.clone());
        Applied::open(file.into(), fake).reconcile(&BTreeSet::from([device.clone()]));
        assert_eq!(fake.held.borrow()[&device], with_stand_in(&device, &own));
        assert!(file.exists());
        (device, own)
    }

    #[test]
    fn a_launch_puts_back_what_a_crash_left() {
        let dir = tempfile::tempdir().unwrap();
        let (file, fake) = (dir.path().join("caps-lock.json"), Fake::default());
        let (device, own) = crashed(&fake, &file);
        // Not even a failed attempt loses the user's mapping.
        fake.stuck.set(true);
        Applied::open(file.clone(), &fake).reconcile(&BTreeSet::new());
        assert!(file.exists());
        fake.stuck.set(false);
        Applied::open(file.clone(), &fake).reconcile(&BTreeSet::new());
        assert_eq!(fake.held.borrow()[&device], own);
        assert!(!file.exists());
    }

    #[test]
    fn routing_again_after_a_crash_still_ends_with_the_mapping_of_the_user() {
        let dir = tempfile::tempdir().unwrap();
        let (file, fake) = (dir.path().join("caps-lock.json"), Fake::default());
        let (device, own) = crashed(&fake, &file);
        let (messages, inbox) = mpsc::channel();
        messages.send(Message::Want(BTreeSet::from([device.clone()]))).unwrap();
        messages.send(Message::Stop).unwrap();
        run(inbox, Applied::open(file.clone(), &fake));
        assert_eq!(fake.held.borrow()[&device], own);
        assert!(!file.exists());
    }

    #[test]
    fn a_mapping_lost_or_changed_since_a_crash_stays_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let (file, fake) = (dir.path().join("caps-lock.json"), Fake::default());
        // A restart, an edit by the user, and an unplugged keyboard.
        for now in [Some(vec![]), Some(vec![(CAPS_LOCK_USAGE, 6)]), None] {
            let (device, _) = crashed(&fake, &file);
            match &now {
                Some(now) => fake.held.borrow_mut().insert(device.clone(), now.clone()),
                None => fake.held.borrow_mut().remove(&device),
            };
            Applied::open(file.clone(), &fake).reconcile(&BTreeSet::new());
            assert_eq!(fake.held.borrow().get(&device), now.as_ref());
            assert!(!file.exists());
        }
    }

    #[test]
    fn a_device_that_could_not_be_remapped_leaves_nothing_to_put_back() {
        let dir = tempfile::tempdir().unwrap();
        let (file, fake) = (dir.path().join("caps-lock.json"), Fake::default());
        let (device, absent) = (DeviceId::from("19f5:3246"), DeviceId::from("1532:0244"));
        fake.held.borrow_mut().insert(device.clone(), vec![]);
        fake.stuck.set(true);
        Applied::open(file.clone(), &fake).reconcile(&BTreeSet::from([device.clone(), absent]));
        assert_eq!(fake.held.borrow()[&device], []);
        assert!(!file.exists());
    }

    #[test]
    fn keyboards_use_scoped_filters_and_keep_f20() {
        let mac = DeviceId::from(units::BUILT_IN_KEYBOARD);
        assert!(remappable(&mac));
        let filter = |d: &DeviceId| serde_json::from_str::<serde_json::Value>(&matching(d).unwrap()).unwrap();
        assert_eq!(
            filter(&mac),
            serde_json::json!([
                {"PrimaryUsagePage":1,"PrimaryUsage":6,"Built-In":true,"Transport":"FIFO"},
                {"PrimaryUsagePage":1,"PrimaryUsage":6,"Built-In":true,"Transport":"SPI"}
            ])
        );
        let air = "19f5:3246".into();
        assert_eq!(
            filter(&air),
            serde_json::json!({"VendorID":0x19f5,"ProductID":0x3246,"PrimaryUsagePage":1,"PrimaryUsage":6})
        );
        for d in [mac, air] {
            assert_eq!(stand_in(&d), (CAPS_LOCK_USAGE, 0x7_0000_0085));
        }
        let pad = "1532:0244@00000123".into();
        assert_eq!(filter(&pad), serde_json::json!({"VendorID":0x1532,"ProductID":0x0244,"LocationID":0x123}));
        assert_eq!(replacement(&pad), Key::F20);
        assert_eq!(replacement(&"35ef:0012".into()), Key::F20);
        for id in ["0000:0000", "apple:other", "0000:0001", "1234:0000"] {
            assert!(!remappable(&id.into()));
            assert!(matching(&id.into()).is_none());
        }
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
