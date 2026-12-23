//! The macOS edge of input routing: an event tap sees every key, modifier, mouse button and wheel
//! event, finds the device that sent it, lets the router decide, and posts what the router asks for.
//! Needs the Accessibility permission.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use core_foundation::base::{CFType, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::number::CFNumber;
use core_foundation::runloop::{CFRunLoop, kCFRunLoopCommonModes, kCFRunLoopDefaultMode};
use core_foundation::string::{CFString, CFStringRef};
use core_graphics::event::{
    CGEvent, CGEventFlags, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventTapProxy,
    CGEventType, CGMouseButton, CallbackResult, EventField, ScrollEventUnit,
};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use core_graphics::geometry::CGPoint;
use foreign_types::ForeignType;
use neuron_core::{
    Cardinal, DeviceId, DeviceModel, Key, LayerId, MediaKey, Output, Profile, ProfileId, ScriptRunner, Shortcuts,
};
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
use objc2_foundation::NSPoint;

use super::caps_lock::{self, Remapper, Remapping};
use super::keycode::{NUMERIC_PAD, SECONDARY_FN, code_for_key, key_flags, key_for_code};
use super::router::{KEYPAD_COMMA, Router, Trace, Verdict};
use crate::service::StickInputs;
use crate::{registry, units};

#[path = "stick.rs"]
mod stick;
pub use stick::{DpadDirections, StickActivity};

/// Called with every key and button event, from the tap thread: keep it quick.
pub type Observer = Box<dyn Fn(&Trace) + Send + Sync>;

/// Called with each output that asks something of the app rather than of macOS (`Output::Profile`,
/// the device commands), whatever produced it: an event, or the releases of a profile switch or of
/// routing stopping. From the thread that posts it, the tap's among others: keep it quick.
pub type Requests = Box<dyn Fn(&Output) + Send + Sync>;

/// What routing calls while it runs.
#[derive(Default)]
pub struct Hooks {
    /// Runs the script actions.
    pub scripts: Option<Arc<dyn ScriptRunner>>,
    pub observer: Option<Observer>,
    pub requests: Option<Requests>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputError {
    /// The process may not watch and change input events.
    AccessibilityDenied,
    /// macOS refused the event tap.
    TapUnavailable,
}

impl fmt::Display for InputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            InputError::AccessibilityDenied => f.write_str(
                "this process may not control input events: allow it in System Settings → Privacy & Security → \
                 Accessibility, then start it again",
            ),
            InputError::TapUnavailable => f.write_str("macOS refused the event tap"),
        }
    }
}

impl std::error::Error for InputError {}

/// Marks the events Neuron posts, so that its own tap lets them through untouched ("NRON").
const NEURON_MARK: i64 = 0x4E52_4F4E;

/// Event types the tap sees. Drags only to follow their button (see `held_buttons`); plain pointer
/// movements are left out.
const TAPPED: [CGEventType; 13] = [
    CGEventType::KeyDown,
    CGEventType::KeyUp,
    CGEventType::FlagsChanged,
    CGEventType::LeftMouseDown,
    CGEventType::LeftMouseUp,
    CGEventType::LeftMouseDragged,
    CGEventType::RightMouseDragged,
    CGEventType::OtherMouseDragged,
    CGEventType::RightMouseDown,
    CGEventType::RightMouseUp,
    CGEventType::OtherMouseDown,
    CGEventType::OtherMouseUp,
    CGEventType::ScrollWheel,
];

/// Routes every key and mouse button of the devices Neuron knows through a profile, from a thread
/// of its own. Dropping it releases what Neuron holds down and removes the tap.
pub struct InputService {
    shared: Arc<Shared>,
    stick: Mutex<Option<stick::Reader>>,
    run_loop: CFRunLoop,
    thread: Option<JoinHandle<()>>,
    /// Gives the devices their Caps Lock back once dropped, after the tap is gone.
    caps_lock: Option<Remapper>,
}

struct Shared {
    state: Mutex<State>,
    // Independent of the router lock, which may be held by a script.
    stick_inputs: Mutex<StickInputs>,
    observer: Option<Observer>,
    requests: Option<Requests>,
    scripts: Option<Arc<dyn ScriptRunner>>,
    /// Cleared to make the tap thread leave its run loop.
    running: AtomicBool,
    /// Event times count from here, for double taps.
    started: Instant,
}

struct State {
    router: Router,
    /// Asks for the devices whose Caps Lock reaches Neuron to be remapped (`caps_lock`).
    caps_lock: Remapping,
    /// The address of each HID service seen so far (`units::address`; `None`: not a device Neuron
    /// can name).
    devices: HashMap<u64, Option<DeviceId>>,
    /// The unit at each address and on each connection, which events name (`named`).
    units: BTreeMap<DeviceId, DeviceId>,
    /// The name events from an address keep while an input is down under it, after `units` changed
    /// it: a press ends with its release under the same name. Another device under that name may be
    /// the one holding it, as two identical mice taken for one until Neuron reads their serial
    /// numbers: what is held stays where it is.
    pinned: HashMap<DeviceId, DeviceId>,
    /// For each mouse button held, the button its press reached apps as (`None`: none, the press
    /// was taken or turned into something else), so that its drags follow: a left click turned
    /// into a right click drags as a right click, and one taken moves the pointer only.
    held_buttons: HashMap<u8, Option<u8>>,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Posts outputs, and hands the app what it is asked.
    fn post(&self, outputs: &[(Output, u64)], via: Via) {
        if let Some(requests) = &self.requests {
            outputs.iter().filter(|(output, _)| for_app(output)).for_each(|(output, _)| requests(output));
        }
        post(outputs, via);
    }
}

/// Whether `output` asks something of the app rather than of macOS.
fn for_app(output: &Output) -> bool {
    matches!(output, Output::Profile(_) | Output::Device { .. } | Output::DeviceRelease { .. })
}

impl InputService {
    /// Starts routing input through the profile `profile_id` and the shortcuts. `caps_lock` is the
    /// file for `restore_caps_lock`. Asks for the Accessibility permission when the process does
    /// not have it yet.
    pub fn start(
        (profile_id, profile): (ProfileId, Profile),
        inputs: StickInputs,
        shortcuts: Shortcuts,
        models: impl IntoIterator<Item = (DeviceId, DeviceModel)>,
        caps_lock: PathBuf,
        Hooks { scripts, observer, requests }: Hooks,
    ) -> Result<InputService, InputError> {
        if !accessibility_granted(true) {
            return Err(InputError::AccessibilityDenied);
        }
        let use_stick = stick::needed(&profile);
        let mut router = Router::new(profile, models);
        router.set_profile_id(Some(profile_id));
        router.set_shortcuts(shortcuts);
        // Dropped on an error below, it gives the devices their Caps Lock back.
        let remapper = Remapper::start(caps_lock);
        let caps_lock = remapper.remapping();
        let mut state = State {
            router,
            caps_lock,
            devices: HashMap::new(),
            units: BTreeMap::new(),
            pinned: HashMap::new(),
            held_buttons: HashMap::new(),
        };
        state.want_caps_lock();
        let shared = Arc::new(Shared {
            state: Mutex::new(state),
            stick_inputs: Mutex::new(inputs),
            observer,
            requests,
            scripts,
            running: AtomicBool::new(true),
            started: Instant::now(),
        });
        let (ready, started) = mpsc::channel();
        let tap_shared = shared.clone();
        let thread = thread::Builder::new()
            .name("neuron-input".into())
            .spawn(move || run_tap(tap_shared, ready))
            .expect("spawn the input thread");
        match started.recv() {
            Ok(Ok(run_loop)) => {
                let reader = if use_stick { stick::Reader::open(&shared) } else { None };
                Ok(InputService {
                    shared,
                    stick: Mutex::new(reader),
                    run_loop,
                    thread: Some(thread),
                    caps_lock: Some(remapper),
                })
            }
            Ok(Err(error)) => Err(error),
            Err(_) => Err(InputError::TapUnavailable),
        }
    }

    /// macOS can disable a tap asynchronously, including when a callback times out.
    pub fn interrupted(&self) -> bool {
        !self.shared.running.load(Ordering::Acquire)
    }

    /// The device models, which tell what sent each signal: the devices' own settings changed
    /// (`DeviceModel::as_set`).
    pub fn set_models(&self, models: impl IntoIterator<Item = (DeviceId, DeviceModel)>) {
        let mut state = self.shared.state();
        state.router.set_models(models);
        // Caps Lock may be another input of a device now, or no longer one.
        state.want_caps_lock();
    }

    /// The unit at each address and on each connection, which events name from now on (`named`). A
    /// device whose events change name while an input is down under the old one, as when a mouse just
    /// plugged in turns out to be another unit, keeps it until nothing is down under it (`pinned`):
    /// what a press did ends with its release.
    pub fn set_units(&self, units: BTreeMap<DeviceId, DeviceId>) {
        let mut state = self.shared.state();
        let addresses: Vec<DeviceId> = state.devices.values().flatten().cloned().collect();
        for address in addresses {
            let before = (state.pinned.get(&address).cloned()).unwrap_or_else(|| named(&state.units, &address));
            if before != named(&units, &address) && state.router.holds(&before) {
                state.pinned.insert(address, before);
            } else {
                state.pinned.remove(&address);
            }
        }
        state.units = units;
        state.want_caps_lock();
    }

    pub fn set_stick_inputs(&self, inputs: StickInputs) {
        let mut reader = self.stick.lock().unwrap_or_else(PoisonError::into_inner);
        *self.shared.stick_inputs.lock().unwrap_or_else(PoisonError::into_inner) = inputs;
        if let Some(reader) = reader.as_mut() {
            reader.configure(&self.shared);
        }
    }

    /// Subscribe to one port on the existing reader. The callback runs on the input
    /// queue, so it must never block. Returning false ends the subscription.
    pub fn observe_stick(&self, location: u32, send: impl Fn(StickActivity) -> bool + Send + 'static) -> bool {
        let reader = self.stick.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(reader) = reader.as_ref() else { return false };
        reader.observe(location, send)
    }

    /// Switches profile, releasing first what the previous one held down.
    pub fn set_profile(&self, profile_id: ProfileId, profile: Profile) {
        let use_stick = stick::needed(&profile);
        let mut reader = self.stick.lock().unwrap_or_else(PoisonError::into_inner);
        if !use_stick {
            reader.take();
        }
        // Posted under the lock, so no event of the new profile can slip in before these releases.
        let mut state = self.shared.state();
        let outputs = state.router.set_profile(Some(profile_id), profile);
        self.shared.post(&outputs, Via::Hid);
        state.want_caps_lock();
        drop(state);
        if use_stick && reader.is_none() {
            *reader = stick::Reader::open(&self.shared);
        }
    }

    /// Puts `layer` in effect as a `move_to` action would; the base layer goes back to it. The
    /// observer does not hear of this change.
    pub fn move_to_layer(&self, layer: &LayerId) {
        self.shared.state().router.move_to(layer);
    }

    /// The layer in effect, and whether `move_to_layer` picked it rather than an input.
    pub fn current_layer(&self) -> Option<(LayerId, bool)> {
        self.shared.state().router.current_layer()
    }

    pub fn set_shortcuts(&self, shortcuts: Shortcuts) {
        self.shared.state().router.set_shortcuts(shortcuts);
    }

    /// Posts what a script produced outside of a call, such as from a timer.
    pub fn post_outputs(&self, outputs: Vec<Output>) {
        let mut state = self.shared.state();
        let outputs = state.router.script_outputs(outputs);
        self.shared.post(&outputs, Via::Hid);
    }
}

impl Drop for InputService {
    fn drop(&mut self) {
        // Remove the tap first: an event routed after the releases could hold a key down again.
        self.shared.running.store(false, Ordering::SeqCst);
        self.stick.get_mut().unwrap_or_else(PoisonError::into_inner).take();
        self.run_loop.stop();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let outputs = self.shared.state().router.reset();
        self.shared.post(&outputs, Via::Hid);
        // Caps Lock is the devices' own again, as without Neuron: waits for it.
        drop(self.caps_lock.take());
    }
}

/// What events from the device at `address` (`units::address`) name: the unit last met there, else
/// the one last met on its connection, else its connection.
fn named(units: &BTreeMap<DeviceId, DeviceId>, address: &DeviceId) -> DeviceId {
    let connection = DeviceId::new(units::connection(&address.0));
    units.get(address).or_else(|| units.get(&connection)).cloned().unwrap_or(connection)
}

/// What `caps_lock_devices` remaps the device at `address` as: its address when `units` names a
/// unit there, else its connection.
fn remapped_as(units: &BTreeMap<DeviceId, DeviceId>, address: &DeviceId) -> DeviceId {
    match units.contains_key(address) {
        true => address.clone(),
        false => DeviceId::new(units::connection(&address.0)),
    }
}

/// The devices whose Caps Lock the router's profile gives an action, as events name them, and the
/// addresses and connections `hidutil` remaps for them. A device that events name otherwise is left
/// out: it would be remapped without its events ever being read back. A connection where `units`
/// tells devices apart by their addresses is remapped at those addresses only: the other devices on
/// it may be other units.
fn caps_lock_devices(
    router: &Router,
    units: &BTreeMap<DeviceId, DeviceId>,
) -> (BTreeMap<DeviceId, Key>, BTreeSet<DeviceId>) {
    let apart = |connection: &DeviceId| {
        (units.keys()).any(|at| at != connection && units::connection(&at.0) == connection.0.as_str())
    };
    let (mut stand_ins, mut places) = (BTreeMap::new(), BTreeSet::new());
    for device in router.caps_lock_devices() {
        let on = (units.iter()).filter(|(at, unit)| **unit == device && !apart(at)).map(|(at, _)| at.clone());
        // A device named by its connection, which no unit is on.
        let itself = (!units.contains_key(&device)).then(|| device.clone());
        let reached: Vec<DeviceId> = on.chain(itself).filter(caps_lock::remappable).collect();
        if let Some(first) = reached.first() {
            stand_ins.insert(device, caps_lock::replacement(first));
            places.extend(reached);
        }
    }
    (stand_ins, places)
}

#[test]
fn keyboard_caps_lock_preserves_f20_and_keeps_each_source_separate() {
    use neuron_core::{Action, Layer, Signal};
    let mac = units::BUILT_IN_KEYBOARD;
    let air = "19f5:3246";
    let pad = "1532:0244";
    let base = Layer::new("base", "Base")
        .bind(mac, "key:caps_lock", Action::keys(&[Key::UP]))
        .bind(air, "key:caps_lock", Action::keys(&[Key::DOWN]))
        .bind(air, "key:f20", Action::keys(&[Key::LEFT]))
        .bind(pad, "key:caps_lock", Action::Disabled);
    let mut router = Router::new(Profile { name: "Test".into(), layers: vec![base] }, []);
    let (keys, targets) = caps_lock_devices(&router, &BTreeMap::new());
    assert_eq!(targets, [mac.into(), air.into(), pad.into()].into());
    assert_eq!(keys[&DeviceId::from(pad)], Key::F20);
    router.set_stand_ins(keys);
    let comma = input_key(0x5f).unwrap();
    let f20 = input_key(0x5a).unwrap();
    assert_eq!(f20, Key::F20);
    assert_eq!(comma, KEYPAD_COMMA);
    for (id, source, signal, output) in [
        (mac, comma, Key::CAPS_LOCK, Key::UP),
        (air, comma, Key::CAPS_LOCK, Key::DOWN),
        (air, f20, Key::F20, Key::LEFT),
    ] {
        let device = DeviceId::from(id);
        for (down, event) in [(true, Output::KeyDown(output)), (false, Output::KeyUp(output))] {
            let (verdict, trace) = router.key(Some(&device), source, down, false, 0);
            assert_eq!(trace.unwrap().signal, Signal::Key(signal));
            assert_eq!(verdict, Verdict::Replace(vec![(event, 0)]));
        }
    }
    let air = DeviceId::from(air);
    router.key(Some(&air), comma, true, false, 0);
    let released = router.set_profile(None, Profile { name: "Empty".into(), layers: vec![Layer::new("base", "Base")] });
    assert_eq!(released, vec![(Output::KeyUp(Key::DOWN), 0)]);
    router.set_stand_ins(BTreeMap::new());
    assert_eq!(router.key(Some(&air), comma, true, true, 0).0, Verdict::Replace(vec![]));
    assert_eq!(router.key(Some(&air), comma, false, false, 0).0, Verdict::Replace(vec![]));
    assert_eq!(router.key(Some(&air), comma, true, false, 0), (Verdict::Pass { flags: 0 }, None));
}

fn run_tap(shared: Arc<Shared>, ready: mpsc::Sender<Result<CFRunLoop, InputError>>) {
    let callback_shared = shared.clone();
    let tap = CGEventTap::new(
        CGEventTapLocation::Session,
        CGEventTapPlacement::HeadInsertEventTap,
        CGEventTapOptions::Default,
        TAPPED.to_vec(),
        move |proxy, event_type, event| handle(&callback_shared, proxy, event_type, event),
    );
    let Ok(tap) = tap else {
        let _ = ready.send(Err(InputError::TapUnavailable));
        return;
    };
    let Ok(source) = tap.mach_port().create_runloop_source(0) else {
        let _ = ready.send(Err(InputError::TapUnavailable));
        return;
    };
    let run_loop = CFRunLoop::get_current();
    // SAFETY: kCFRunLoopCommonModes is a constant CFString provided by CoreFoundation.
    run_loop.add_source(&source, unsafe { kCFRunLoopCommonModes });
    tap.enable();
    let _ = ready.send(Ok(run_loop));
    // Short runs rather than one long one: a stop sent before the loop starts running is lost,
    // the flag is not.
    while shared.running.load(Ordering::SeqCst) {
        // SAFETY: kCFRunLoopDefaultMode is a constant CFString provided by CoreFoundation.
        CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, Duration::from_millis(500), false);
    }
}

/// What an intercepted event says, in Neuron's terms.
enum Read {
    Key {
        key: Key,
        pressed: bool,
        repeat: bool,
    },
    Modifier(Key),
    Button {
        button: u8,
        pressed: bool,
    },
    /// The pointer moving with this button held.
    Drag {
        button: u8,
    },
    /// A wheel notch, as the hand moved the wheel.
    Wheel(Cardinal),
    /// A key Neuron lets through untouched, Caps Lock or fn: it still breaks a double tap.
    Other,
}

// Apple's Cosmo_USB2ADB.c maps HID Keypad Comma (0x85) to kVK_JIS_KeypadComma.
// Keep it out of the public table and pass it through on unrelated keyboards.
fn input_key(code: u16) -> Option<Key> {
    if code == 0x5f { Some(KEYPAD_COMMA) } else { key_for_code(code) }
}

fn read(event_type: CGEventType, event: &CGEvent) -> Option<Read> {
    let code = || u16::try_from(event.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE)).ok();
    match event_type {
        CGEventType::KeyDown => {
            let repeat = event.get_integer_value_field(EventField::KEYBOARD_EVENT_AUTOREPEAT) != 0;
            Some(Read::Key { key: input_key(code()?)?, pressed: true, repeat })
        }
        CGEventType::KeyUp => Some(Read::Key { key: input_key(code()?)?, pressed: false, repeat: false }),
        // Caps lock and fn also send modifier changes; they always go through untouched.
        CGEventType::FlagsChanged => {
            Some(key_for_code(code()?).filter(|key| key.is_modifier()).map_or(Read::Other, Read::Modifier))
        }
        CGEventType::LeftMouseDragged => Some(Read::Drag { button: 1 }),
        CGEventType::RightMouseDragged => Some(Read::Drag { button: 2 }),
        CGEventType::OtherMouseDragged => {
            let number = event.get_integer_value_field(EventField::MOUSE_EVENT_BUTTON_NUMBER);
            Some(Read::Drag { button: u8::try_from(number + 1).ok()? })
        }
        CGEventType::LeftMouseDown => Some(Read::Button { button: 1, pressed: true }),
        CGEventType::LeftMouseUp => Some(Read::Button { button: 1, pressed: false }),
        CGEventType::RightMouseDown => Some(Read::Button { button: 2, pressed: true }),
        CGEventType::RightMouseUp => Some(Read::Button { button: 2, pressed: false }),
        CGEventType::OtherMouseDown | CGEventType::OtherMouseUp => {
            // macOS numbers buttons from 0 (left); HID and Neuron from 1.
            let number = event.get_integer_value_field(EventField::MOUSE_EVENT_BUTTON_NUMBER);
            let button = u8::try_from(number + 1).ok()?;
            Some(Read::Button { button, pressed: matches!(event_type, CGEventType::OtherMouseDown) })
        }
        CGEventType::ScrollWheel => wheel_direction(event).map(Read::Wheel),
        _ => None,
    }
}

/// Which way a wheel moved, from a scroll event of a wheel that turns in notches. Trackpads and
/// smooth wheels (the Magic Mouse) scroll continuously, with no notch to route: `None`.
fn wheel_direction(event: &CGEvent) -> Option<Cardinal> {
    if event.get_integer_value_field(EventField::SCROLL_WHEEL_EVENT_IS_CONTINUOUS) != 0 {
        return None;
    }
    // Both axes in the same unit: lines, or points when the event has no line deltas.
    let fixed = |field| event.get_double_value_field(field);
    let mut vertical = fixed(EventField::SCROLL_WHEEL_EVENT_FIXED_POINT_DELTA_AXIS_1);
    let mut horizontal = fixed(EventField::SCROLL_WHEEL_EVENT_FIXED_POINT_DELTA_AXIS_2);
    if vertical == 0.0 && horizontal == 0.0 {
        vertical = event.get_integer_value_field(EventField::SCROLL_WHEEL_EVENT_POINT_DELTA_AXIS_1) as f64;
        horizontal = event.get_integer_value_field(EventField::SCROLL_WHEEL_EVENT_POINT_DELTA_AXIS_2) as f64;
    }
    // Positive deltas scroll up and left; with natural scrolling macOS has turned them around, and
    // the wheel moved the other way.
    let forward = |delta: f64| (delta > 0.0) != direction_inverted(event);
    if vertical == 0.0 && horizontal == 0.0 {
        None
    } else if vertical.abs() >= horizontal.abs() {
        Some(if forward(vertical) { Cardinal::Up } else { Cardinal::Down })
    } else {
        Some(if forward(horizontal) { Cardinal::Left } else { Cardinal::Right })
    }
}

/// Whether macOS turned the deltas of a scroll event around from what the device sent, as natural
/// scrolling does.
fn direction_inverted(event: &CGEvent) -> bool {
    objc2::rc::autoreleasepool(|_| {
        // SAFETY: both types are the same CoreGraphics object, borrowed for as long as `event`.
        let event = unsafe { &*event.as_ptr().cast::<objc2_core_graphics::CGEvent>() };
        NSEvent::eventWithCGEvent(event).is_some_and(|event| event.isDirectionInvertedFromDevice())
    })
}

fn accept_event(running: &AtomicBool, event_type: CGEventType) -> bool {
    if matches!(event_type, CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput) {
        // A disabled tap is a safety stop. Never fight macOS or the user by re-enabling it.
        running.store(false, Ordering::Release);
    }
    running.load(Ordering::Acquire)
}

#[test]
fn disabling_a_tap_leaves_subsequent_clicks_and_keys_alone() {
    for reason in [CGEventType::TapDisabledByTimeout, CGEventType::TapDisabledByUserInput] {
        let running = AtomicBool::new(true);
        assert!(accept_event(&running, CGEventType::KeyDown));
        assert!(!accept_event(&running, reason));
        for next in [CGEventType::LeftMouseDown, CGEventType::LeftMouseUp, CGEventType::KeyDown, CGEventType::KeyUp] {
            assert!(!accept_event(&running, next));
        }
    }
}

fn handle(shared: &Shared, proxy: CGEventTapProxy, event_type: CGEventType, event: &CGEvent) -> CallbackResult {
    if !accept_event(&shared.running, event_type) {
        return CallbackResult::Keep;
    }
    if event.get_integer_value_field(EventField::EVENT_SOURCE_USER_DATA) == NEURON_MARK {
        return CallbackResult::Keep;
    }
    let Some(read) = read(event_type, event) else {
        return CallbackResult::Keep;
    };
    let flags = event.get_flags().bits();
    let mut state = shared.state();
    if let Read::Drag { button } = read {
        follow_drag(event, state.held_buttons.get(&button).copied());
        return CallbackResult::Keep;
    }
    if let Read::Other = read {
        state.router.interrupt();
        return CallbackResult::Keep;
    }
    // Looked up for the events traced only: the observer hears of a device new to Neuron.
    let (device, appeared) = source_service(event).map(|service| state.device(service)).unzip();
    // The tap runs as events arrive: now is the event's time, closely enough for double taps.
    state.router.set_time(shared.started.elapsed());
    let (verdict, trace) = match read {
        Read::Key { key, pressed, repeat } => state.router.key(device.as_ref(), key, pressed, repeat, flags),
        Read::Modifier(key) => state.router.modifier(device.as_ref(), key, flags),
        Read::Button { button, pressed } => state.router.button(device.as_ref(), button, pressed, flags),
        Read::Wheel(direction) => state.router.wheel(device.as_ref(), direction, flags),
        Read::Drag { .. } | Read::Other => unreachable!("handled above"),
    };
    if let Read::Button { button, pressed } = read {
        // What reached apps of this press: the button itself, another one, or nothing.
        let reached = match &verdict {
            Verdict::Pass { .. } | Verdict::PassAndPost { .. } => Some(button),
            Verdict::Replace(outputs) => outputs.iter().find_map(|(output, _)| match output {
                Output::ButtonDown(b) => Some(*b),
                _ => None,
            }),
        };
        let passed = !matches!(verdict, Verdict::Replace(_));
        if pressed {
            state.held_buttons.insert(button, reached);
            if passed {
                count_passed_click(event, button);
            } else if reached.is_none() {
                // A click apps never got breaks their count: the next one is a first click.
                *last_click() = None;
            }
        } else {
            state.held_buttons.remove(&button);
            if passed {
                event.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, click_count(button));
            }
        }
    }
    if let (Some(observer), Some(mut trace)) = (&shared.observer, trace) {
        trace.appeared = appeared.flatten();
        observer(&trace);
    }
    match verdict {
        Verdict::Pass { flags: new } => {
            if new != flags {
                event.set_flags(CGEventFlags::from_bits_retain(new));
            }
            CallbackResult::Keep
        }
        Verdict::Replace(outputs) => {
            let outputs = run_scripts(&mut state, shared.scripts.as_deref(), outputs);
            shared.post(&outputs, Via::Tap(proxy));
            CallbackResult::Drop
        }
        Verdict::PassAndPost { flags: new, outputs } => {
            if new != flags {
                event.set_flags(CGEventFlags::from_bits_retain(new));
            }
            let outputs = run_scripts(&mut state, shared.scripts.as_deref(), outputs);
            shared.post(&outputs, Via::Tap(proxy));
            CallbackResult::Keep
        }
    }
}

/// Runs the scripts among `outputs` and puts what they produce in their place. The tap waits for
/// each call (a short while at most), so what a script types comes before the next key.
fn run_scripts(
    state: &mut State,
    scripts: Option<&dyn ScriptRunner>,
    outputs: Vec<(Output, u64)>,
) -> Vec<(Output, u64)> {
    let mut expanded = Vec::with_capacity(outputs.len());
    for (output, flags) in outputs {
        match output {
            Output::Script(call) => {
                if let Some(scripts) = scripts {
                    let produced = scripts.run(call);
                    expanded.extend(state.router.script_outputs(produced));
                }
            }
            output => expanded.push((output, flags)),
        }
    }
    expanded
}

impl State {
    /// The device behind a HID service, named by the unit at its address (`named`), and its address
    /// when the service is new to Neuron. An unidentified service gets an id of its own, so that
    /// shortcuts for every device still apply to its keys.
    fn device(&mut self, service: u64) -> (DeviceId, Option<DeviceId>) {
        let seen = self.devices.contains_key(&service);
        let address = self.devices.entry(service).or_insert_with(|| device_of_service(service)).clone();
        let address = address.unwrap_or_else(|| DeviceId::new(format!("service:{service:x}")));
        let pinned = self.pinned.get(&address).filter(|before| self.router.holds(before)).cloned();
        if pinned.is_none() {
            self.pinned.remove(&address);
        }
        let device = pinned.unwrap_or_else(|| named(&self.units, &address));
        // A device plugged in again has new services, which may have forgotten its remapping.
        if !seen && self.router.stand_ins().contains_key(&device) {
            self.caps_lock.plugged(remapped_as(&self.units, &address));
        }
        (device, (!seen).then_some(address))
    }

    /// Tells the router which devices send Caps Lock's stand-in, and has their places remapped.
    fn want_caps_lock(&mut self) {
        let (stand_ins, places) = caps_lock_devices(&self.router, &self.units);
        self.router.set_stand_ins(stand_ins);
        self.caps_lock.want(places);
    }
}

// --- Which device sent an event --------------------------------------------------------------

/// The IORegistry id of the HID event service that produced `event`, or `None` for an event
/// posted by software.
///
/// Undocumented: integer field 87 of a hardware event holds the registry entry id of its
/// `IOHIDEventService` (the per-interface service `hidutil list` shows). Checked on macOS 27 with
/// `tools/probes/sendertap.swift` for keys, modifier changes and mouse buttons of the Defy, the Naga
/// and the Basilisk; software-posted events carry no such id. Fallback when the field is missing:
/// the event is treated as coming from no known device and goes through unchanged, so Neuron
/// degrades to doing nothing rather than to doing something wrong.
fn source_service(event: &CGEvent) -> Option<u64> {
    const SOURCE_SERVICE_FIELD: u32 = 87;
    let id = event.get_integer_value_field(SOURCE_SERVICE_FIELD);
    u64::try_from(id).ok().filter(|id| *id != 0)
}

/// The address of the device behind a HID service (`units::address`), as the device scan names it.
fn device_of_service(service_id: u64) -> Option<DeviceId> {
    registry::entry(service_id)?.address().map(DeviceId::new)
}

// --- Permission ------------------------------------------------------------------------------

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> bool;
    static kAXTrustedCheckOptionPrompt: CFStringRef;
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOHIDCheckAccess(request: u32) -> u32;
}

/// Check the permission used by IOHIDDeviceOpen without opening a device or showing a prompt.
/// Denied and unknown must both keep the desktop app out of live mode.
pub fn input_monitoring_granted() -> bool {
    // IOKit/hidsystem/IOHIDLib.h, IOHIDRequestType and IOHIDAccessType.
    const LISTEN_EVENT: u32 = 1;
    const GRANTED: u32 = 0;
    // SAFETY: a documented request type, with no pointer arguments.
    unsafe { IOHIDCheckAccess(LISTEN_EVENT) == GRANTED }
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFPreferencesCurrentApplication: CFStringRef;
    fn CFPreferencesCopyAppValue(key: CFStringRef, application: CFStringRef) -> CFTypeRef;
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn IsSecureEventInputEnabled() -> bool;
}

/// Whether an app has turned on secure keyboard entry (a password field, a terminal option…).
/// While it is on, macOS hides key events from every event tap, so Neuron cannot remap keys.
pub fn secure_input_enabled() -> bool {
    // SAFETY: a query without arguments.
    unsafe { IsSecureEventInputEnabled() }
}

/// Whether this process may watch and change input events (System Settings → Privacy & Security
/// → Accessibility). With `prompt`, macOS shows its dialog when the answer is no.
pub fn accessibility_granted(prompt: bool) -> bool {
    // SAFETY: a constant CFString exported by ApplicationServices.
    let key = unsafe { CFString::wrap_under_get_rule(kAXTrustedCheckOptionPrompt) };
    let options = CFDictionary::from_CFType_pairs(&[(key.as_CFType(), CFBoolean::from(prompt).as_CFType())]);
    // SAFETY: a valid dictionary, as the call expects.
    unsafe { AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef()) }
}

// --- Posting ---------------------------------------------------------------------------------

/// Where posted events enter the event stream.
#[derive(Clone, Copy)]
enum Via {
    /// At the HID level, where they look like typing to every app and game: for what Neuron posts
    /// on its own (releases when switching profiles, timers).
    Hid,
    /// Right after Neuron's tap, in place of the event it is handling, so they come before every
    /// event that follows: what a press turns into, or what a script types when ⌥ is released.
    Tap(CGEventTapProxy),
}

impl Via {
    fn post(self, event: &CGEvent) {
        match self {
            Via::Hid => event.post(CGEventTapLocation::HID),
            Via::Tap(proxy) => event.post_from_tap(proxy),
        }
    }
}

/// Posts outputs, marked as Neuron's. Media keys always go through the HID level.
fn post(outputs: &[(Output, u64)], via: Via) {
    if outputs.is_empty() {
        return;
    }
    let Ok(source) = CGEventSource::new(CGEventSourceStateID::HIDSystemState) else {
        return;
    };
    for &(ref output, flags) in outputs {
        let event = match *output {
            // macOS does not lock capitals for a posted Caps Lock: Neuron locks them itself.
            Output::KeyDown(Key::CAPS_LOCK) => {
                caps_lock::toggle();
                continue;
            }
            Output::KeyRepeat(Key::CAPS_LOCK) | Output::KeyUp(Key::CAPS_LOCK) => continue,
            Output::KeyDown(key) => key_event(&source, key, true, false, flags),
            Output::KeyRepeat(key) => key_event(&source, key, true, true, flags),
            Output::KeyUp(key) => key_event(&source, key, false, false, flags),
            Output::ButtonDown(button) => button_event(&source, button, true, flags),
            Output::ButtonUp(button) => button_event(&source, button, false, flags),
            Output::Scroll(direction) => scroll_event(&source, direction, flags),
            Output::MediaDown(media) => {
                post_media(media, true, false);
                continue;
            }
            Output::MediaRepeat(media) => {
                post_media(media, true, true);
                continue;
            }
            Output::MediaUp(media) => {
                post_media(media, false, false);
                continue;
            }
            // Scripts are run before posting; one left here has nowhere to go. The app's requests
            // went to it (`Shared::post`).
            Output::Script(_) | Output::Profile(_) | Output::Device { .. } | Output::DeviceRelease { .. } => continue,
            Output::Text(ref text) => {
                post_text(&source, text, via);
                continue;
            }
        };
        if let Some(event) = event {
            event.set_integer_value_field(EventField::EVENT_SOURCE_USER_DATA, NEURON_MARK);
            via.post(&event);
        }
    }
}

fn key_event(source: &CGEventSource, key: Key, pressed: bool, repeat: bool, flags: u64) -> Option<CGEvent> {
    let code = code_for_key(key)?;
    let event = CGEvent::new_keyboard_event(source.clone(), code, pressed).ok()?;
    if key.is_modifier() {
        event.set_type(CGEventType::FlagsChanged);
    }
    if repeat {
        event.set_integer_value_field(EventField::KEYBOARD_EVENT_AUTOREPEAT, 1);
    }
    let flags = (flags & !(NUMERIC_PAD | SECONDARY_FN)) | key_flags(key);
    event.set_flags(CGEventFlags::from_bits_retain(flags));
    Some(event)
}

/// Makes a drag follow what its button's press became: a drag of the button apps saw pressed, or a
/// plain move when they saw none. Unknown or unchanged, it goes as it is.
fn follow_drag(event: &CGEvent, reached: Option<Option<u8>>) {
    let Some(reached) = reached else { return };
    match reached {
        None => event.set_type(CGEventType::MouseMoved),
        Some(1) => event.set_type(CGEventType::LeftMouseDragged),
        Some(2) => event.set_type(CGEventType::RightMouseDragged),
        Some(button) => {
            event.set_type(CGEventType::OtherMouseDragged);
            event.set_integer_value_field(EventField::MOUSE_EVENT_BUTTON_NUMBER, i64::from(button) - 1);
        }
    }
}

/// The last click that reached apps, for the click count apps read on each click (double and
/// triple clicks): macOS counts the mouse's own clicks, not those Neuron posts, nor does it know
/// about a click Neuron took.
struct LastClick {
    button: u8,
    at: Instant,
    location: CGPoint,
    count: i64,
}

fn last_click() -> MutexGuard<'static, Option<LastClick>> {
    static LAST: Mutex<Option<LastClick>> = Mutex::new(None);
    LAST.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The count of a click of `button` at `location` now: one more than the last click if it was of
/// the same button, close enough and within the double-click interval set in System Settings.
fn next_click(button: u8, location: CGPoint) -> i64 {
    let interval = Duration::from_secs_f64(NSEvent::doubleClickInterval().max(0.0));
    match &*last_click() {
        Some(last)
            if last.button == button
                && last.at.elapsed() <= interval
                && (last.location.x - location.x).abs() <= 8.0
                && (last.location.y - location.y).abs() <= 8.0 =>
        {
            last.count + 1
        }
        _ => 1,
    }
}

fn record_click(button: u8, location: CGPoint, count: i64) {
    *last_click() = Some(LastClick { button, at: Instant::now(), location, count });
}

/// The count to put on a release: that of its press.
fn click_count(button: u8) -> i64 {
    last_click().as_ref().filter(|last| last.button == button).map_or(1, |last| last.count)
}

/// A click from the mouse that goes through: macOS counted it, but never above what follows the
/// clicks apps really got (a click Neuron took in between starts over).
fn count_passed_click(event: &CGEvent, button: u8) {
    let location = event.location();
    let counted = event.get_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE);
    let count = counted.min(next_click(button, location)).max(1);
    if count != counted {
        event.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, count);
    }
    record_click(button, location, count);
}

fn button_event(source: &CGEventSource, button: u8, pressed: bool, flags: u64) -> Option<CGEvent> {
    let (event_type, cg_button) = match (button, pressed) {
        (1, true) => (CGEventType::LeftMouseDown, CGMouseButton::Left),
        (1, false) => (CGEventType::LeftMouseUp, CGMouseButton::Left),
        (2, true) => (CGEventType::RightMouseDown, CGMouseButton::Right),
        (2, false) => (CGEventType::RightMouseUp, CGMouseButton::Right),
        (_, true) => (CGEventType::OtherMouseDown, CGMouseButton::Center),
        (_, false) => (CGEventType::OtherMouseUp, CGMouseButton::Center),
    };
    let location = CGEvent::new(source.clone()).map_or(CGPoint::new(0.0, 0.0), |event| event.location());
    let event = CGEvent::new_mouse_event(source.clone(), event_type, location, cg_button).ok()?;
    if button > 2 {
        event.set_integer_value_field(EventField::MOUSE_EVENT_BUTTON_NUMBER, i64::from(button) - 1);
    }
    // Clicks Neuron posts count like the mouse's own, so that a button turned into a left click can
    // still double-click.
    let count = if pressed { next_click(button, location) } else { click_count(button) };
    if pressed {
        record_click(button, location, count);
    }
    event.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, count);
    event.set_flags(CGEventFlags::from_bits_retain(flags));
    Some(event)
}

/// One notch of the wheel turned the way `direction` says, as the wheel itself would scroll.
/// macOS turns the wheel's own deltas around when natural scrolling is on, but not those of a
/// posted event: Neuron does it.
fn scroll_event(source: &CGEventSource, direction: Cardinal, flags: u64) -> Option<CGEvent> {
    // Positive deltas scroll up and left, as for the wheel (`wheel_direction`).
    let (vertical, horizontal) = match direction {
        Cardinal::Up => (1, 0),
        Cardinal::Down => (-1, 0),
        Cardinal::Left => (0, 1),
        Cardinal::Right => (0, -1),
    };
    let sign = if natural_scrolling() { -1 } else { 1 };
    // Arrow and function keys carry these bits by themselves: on a notch, they would read as Fn held.
    let flags = flags & !(NUMERIC_PAD | SECONDARY_FN);
    let event =
        CGEvent::new_scroll_event(source.clone(), ScrollEventUnit::LINE, 2, sign * vertical, sign * horizontal, 0)
            .ok()?;
    event.set_flags(CGEventFlags::from_bits_retain(flags));
    Some(event)
}

/// Whether natural scrolling is on (System Settings › Mouse): it is unless turned off.
fn natural_scrolling() -> bool {
    let key = CFString::from_static_string("com.apple.swipescrolldirection");
    // SAFETY: both arguments are live CFStrings; the result follows the create rule.
    // Neuron's own domain falls back to the global one, where the setting lives.
    let value = unsafe { CFPreferencesCopyAppValue(key.as_concrete_TypeRef(), kCFPreferencesCurrentApplication) };
    if value.is_null() {
        return true;
    }
    // SAFETY: a non-null CFType returned under the create rule.
    let value = unsafe { CFType::wrap_under_create_rule(value) };
    match (value.downcast::<CFBoolean>(), value.downcast::<CFNumber>()) {
        (Some(on), _) => on.into(),
        (_, Some(on)) => on.to_i64() != Some(0),
        _ => true,
    }
}

/// Types text as key events carrying Unicode strings, posted without modifiers. A key event
/// carries at most 20 UTF-16 units, so longer text goes out in pieces, never splitting a character.
fn post_text(source: &CGEventSource, text: &str, via: Via) {
    const MAX_UNITS: usize = 20;
    let mut pieces: Vec<Vec<u16>> = vec![Vec::new()];
    for c in text.chars() {
        let mut units = [0u16; 2];
        let units = c.encode_utf16(&mut units);
        if pieces.last().is_some_and(|piece| piece.len() + units.len() > MAX_UNITS) {
            pieces.push(Vec::new());
        }
        pieces.last_mut().expect("at least one piece").extend_from_slice(units);
    }
    for piece in pieces.iter().filter(|piece| !piece.is_empty()) {
        for pressed in [true, false] {
            let Ok(event) = CGEvent::new_keyboard_event(source.clone(), 0, pressed) else {
                return;
            };
            event.set_string_from_utf16_unchecked(piece);
            event.set_flags(CGEventFlags::CGEventFlagNull);
            event.set_integer_value_field(EventField::EVENT_SOURCE_USER_DATA, NEURON_MARK);
            via.post(&event);
        }
    }
}

/// Media keys travel as "system defined" events (subtype 8, `NX_KEYTYPE_*` in the high half of
/// `data1`), which only AppKit can build.
fn post_media(media: MediaKey, pressed: bool, repeat: bool) {
    // NX_KEYTYPE_* from IOKit/hidsystem/ev_keymap.h.
    let key_type: isize = match media {
        MediaKey::VolumeUp => 0,
        MediaKey::VolumeDown => 1,
        MediaKey::BrightnessUp => 2,
        MediaKey::BrightnessDown => 3,
        MediaKey::Mute => 7,
        MediaKey::PlayPause => 16,
        MediaKey::NextTrack => 17,
        MediaKey::PreviousTrack => 18,
    };
    let state: isize = if pressed { 0xA } else { 0xB };
    let data1 = (key_type << 16) | (state << 8) | isize::from(repeat);
    let event = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
        NSEventType::SystemDefined,
        NSPoint::new(0.0, 0.0),
        NSEventModifierFlags((state << 8) as usize),
        0.0,
        0,
        None,
        8,
        data1,
        -1,
    );
    if let Some(event) = event.and_then(|event| event.CGEvent()) {
        objc2_core_graphics::CGEvent::post(objc2_core_graphics::CGEventTapLocation::HIDEventTap, Some(&event));
    }
}
