//! One routing and device lifecycle, independent of editor windows.
use crate::Reader;
use crate::routing::{InputEvent, Routing};
use neuron_io::config::{Config, OnStart, OnStop, Switching};
use neuron_io::onboard::ProfileSwitch;
use neuron_io::units::gives_serial;
use neuron_io::{DeviceService, DeviceStatus};
use neuron_script::Scripts;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

pub enum Change {
    Routing,
    Devices,
    Wheel,
}

pub struct Engine {
    pub routing: Routing,
    pub(crate) devices: DeviceService,
    config: Config,
    pending: PendingProfiles,
    changed: Box<dyn Fn(Change) + Send + Sync>,
    stopping: AtomicBool,
}

impl Engine {
    /// Build the catalogue without opening an event tap or scanning hardware.
    pub fn new(dir: PathBuf, scripts: Arc<Scripts>, changed: impl Fn(Change) + Send + Sync + 'static) -> Arc<Self> {
        let devices = DeviceService::start();
        let (events, inputs) = mpsc::channel();
        let routing = Routing::new(dir.clone(), scripts, events, devices.clone());
        let app = Arc::new(Self {
            routing,
            devices,
            config: Config::new(dir),
            pending: PendingProfiles { switched: Mutex::new(Some(Switched::default())), ..Default::default() },
            changed: Box::new(changed),
            stopping: AtomicBool::new(false),
        });
        crate::tartarus::listen(&app);
        let (refresh, refreshes) = mpsc::channel();
        let told = refresh.clone();
        app.devices.watch(move |device| {
            let _ = told.send(Refresh::Changed(device.to_string()));
        });
        let weak = Arc::downgrade(&app);
        app.devices.watch_cache(move || {
            if let Some(app) = weak.upgrade()
                && !app.stopping.load(Ordering::SeqCst)
            {
                (app.changed)(Change::Wheel);
            }
        });
        let weak = Arc::downgrade(&app);
        thread::spawn(move || follow_buttons(weak, refreshes));
        let weak = Arc::downgrade(&app);
        thread::spawn(move || {
            for event in inputs {
                let Some(app) = weak.upgrade() else { break };
                match event {
                    InputEvent::Used(id) => {
                        let _ = refresh.send(Refresh::Used(id.0));
                    }
                    InputEvent::Appeared(id) => {
                        if gives_serial(&id.0) {
                            let _ = refresh.send(Refresh::Appeared(id.0));
                        }
                    }
                    InputEvent::LayerChanged => app.notify(),
                    InputEvent::Profile(id) => {
                        app.routing.select(&id);
                        app.notify();
                    }
                }
            }
        });
        app
    }
    pub fn reader(self: &Arc<Self>) -> Reader {
        Reader { config: self.config.clone(), devices: self.devices.clone(), engine: self.clone() }
    }
    pub fn notify(self: &Arc<Self>) {
        if self.stopping.load(Ordering::SeqCst) {
            return;
        }
        let running = self.routing.running();
        if self.pending.wanted.swap(running, Ordering::SeqCst) != running {
            if !running {
                self.devices.end_remote_holds(false);
            }
            let app = self.clone();
            thread::spawn(move || switch_devices(&app));
        }
        (self.changed)(Change::Routing);
    }
    pub fn start(self: &Arc<Self>) {
        self.routing.start_desktop();
        self.notify();
    }
    pub fn stop(self: &Arc<Self>) {
        if self.stopping.swap(true, Ordering::SeqCst) {
            return;
        }
        self.devices.end_remote_holds(true);
        self.routing.stop();
        let app = self.clone();
        let (done, wait) = mpsc::channel();
        thread::spawn(move || {
            stop_devices_on_quit(&app);
            let _ = done.send(());
        });
        let _ = wait.recv_timeout(Duration::from_secs(4));
    }
    pub(crate) fn stopping(&self) -> bool {
        self.stopping.load(Ordering::SeqCst)
    }
    /// Update the wheel in place without invalidating a loaded button preview.
    pub fn cached_wheel(&self, unit: &str, address: &str) -> Option<u16> {
        self.devices.cached_wheel(unit, address)
    }

    pub(crate) fn devices_changed(&self) {
        if !self.stopping.load(Ordering::SeqCst) {
            (self.changed)(Change::Devices);
        }
    }
    pub(crate) fn forget(&self, id: &str) {
        self.pending.forget(id);
    }
    pub(crate) fn learn(&self, statuses: &[DeviceStatus], read_from: Instant) {
        for (from, to) in self.routing.learn(statuses, read_from).renamed {
            self.pending.rename(&from, &to);
        }
    }
}
/// The devices go to the profiles in their memory the user picked for Neuron while routing runs, and
/// back when it stops (`config::Switching`): paused, or without the Accessibility permission, they
/// are as they are without Neuron.
#[derive(Default)]
struct PendingProfiles {
    /// Routing runs: what the devices should follow. Updated by Engine::notify.
    wanted: AtomicBool,
    /// What the devices were last switched to. `None` once Neuron quits: nothing switches after
    /// quitting put the profiles back. The lock is held while switching.
    switched: Mutex<Option<Switched>>,
}

#[derive(Default)]
struct Switched {
    /// Whether routing ran at the last switch; `None` before the first one.
    on: Option<bool>,
    /// Counts the switches, so that a thread still waiting on a device stops after the next one.
    round: u64,
    /// The devices still to switch for the last switch, a start or a stop: a wireless mouse asleep
    /// is switched once it answers. A device the user acts on in the app is left to the user.
    waiting: BTreeMap<String, Pending>,
    /// What a start did to each device, until a stop undid it or the user acted on the device.
    started: BTreeMap<String, Started>,
}

/// A device still to switch: with its setting as it was at the switch, which a change applies to
/// from the next one, and for a start, the profile the device used before the first try.
#[derive(Clone, Copy)]
struct Pending {
    switching: Switching,
    from: Option<u8>,
}

/// What Neuron did to a device when routing started, or tried to: moved it from the profile `from`
/// to `to`.
#[derive(Clone, Copy)]
struct Started {
    to: u8,
    from: u8,
}

impl PendingProfiles {
    /// What waits for the device `from`, a connection, now waits for `to`, the unit on it, whose
    /// setting it took (`Routing::learn`): a stop puts that unit back, and the user acting on it
    /// leaves it to the user. Not what waits for `to` already.
    fn rename(&self, from: &str, to: &str) {
        if let Some(switched) = self.switched.lock().expect("pending profiles").as_mut() {
            if !switched.waiting.contains_key(to)
                && let Some(pending) = switched.waiting.remove(from)
            {
                switched.waiting.insert(to.to_string(), pending);
            }
            if !switched.started.contains_key(to)
                && let Some(started) = switched.started.remove(from)
            {
                switched.started.insert(to.to_string(), started);
            }
        }
    }

    /// The user acted on `device` in the app: Neuron leaves it to the user, with no switch waiting,
    /// and no profile from before a start to go back to at a stop, or at the start after a stop
    /// that did not reach it.
    fn forget(&self, device: &str) {
        if let Some(switched) = self.switched.lock().expect("pending profiles").as_mut() {
            switched.waiting.remove(device);
            switched.started.remove(device);
        }
    }
}

/// The devices to switch when routing starts, with their setting.
fn to_start(settings: &BTreeMap<String, Switching>, started: &BTreeMap<String, Started>) -> BTreeMap<String, Pending> {
    (settings.iter())
        .map(|(device, &switching)| {
            // A stop that never reached the device: the profile it used before is still the one.
            let from = started.get(device).map(|started| started.from);
            (device.clone(), Pending { switching, from })
        })
        .collect()
}

/// The devices to switch when routing stops, with their setting, and those a start moved. None
/// unless routing ran (`ran`): at launch while paused, the devices are as the user left them.
fn to_stop(
    settings: &BTreeMap<String, Switching>,
    started: &BTreeMap<String, Started>,
    ran: bool,
) -> BTreeMap<String, Pending> {
    if !ran {
        return BTreeMap::new();
    }
    let devices: BTreeSet<&String> = settings.keys().chain(started.keys()).collect();
    (devices.into_iter())
        .map(|device| {
            let switching = settings.get(device).copied().unwrap_or_default();
            (device.clone(), Pending { switching, from: None })
        })
        .collect()
}

/// Switches `device` when routing starts. The profile it used is read once, before the first try:
/// one that switched without confirming it is not taken for the profile to go back to.
fn start_device(service: &DeviceService, device: &str, pending: &mut Pending) -> Result<ProfileSwitch, String> {
    let OnStart::Profile(to) = pending.switching.start else { return Ok(ProfileSwitch::Skipped) };
    if pending.from.is_none() {
        pending.from = Some(service.active_profile(device)?);
    }
    service.switch_profile(device, to, None)
}

/// Switches `device` when routing stops, after `started` when routing started.
fn stop_device(
    service: &DeviceService,
    device: &str,
    switching: Switching,
    started: Option<Started>,
) -> Result<ProfileSwitch, String> {
    match (switching.stop, started) {
        (OnStop::Keep, _) | (OnStop::Previous, None) => Ok(ProfileSwitch::Skipped),
        (OnStop::Profile(to), _) => service.switch_profile(device, to, None),
        (OnStop::Previous, Some(Started { to, from })) => service.switch_profile(device, from, Some(to)),
    }
}

impl Switched {
    /// Run one pass. Only failed attempts stay queued for the next retry.
    fn attempt(
        &mut self,
        starting: bool,
        mut switch: impl FnMut(&str, &mut Pending, Option<Started>) -> Result<ProfileSwitch, String>,
    ) -> bool {
        let count = self.waiting.len();
        self.waiting.retain(|device, pending| {
            let result = switch(device, pending, self.started.get(device).copied());
            if matches!(result, Ok(ProfileSwitch::Missing(_))) || (!starting && result.is_ok()) {
                // A missing target cannot be activated or restored in this transition.
                self.started.remove(device);
            } else if starting && let (OnStart::Profile(to), Some(from)) = (pending.switching.start, pending.from) {
                // A write can succeed even when its confirmation fails. Keep the original
                // slot for a conditional restore if this device is still on the target.
                self.started.insert(device.clone(), Started { to, from });
            }
            result.is_err()
        });
        self.waiting.len() != count
    }
}

/// Brings the devices to what routing wants, then tries again every 30 seconds the ones that did
/// not answer, until they all did or the next switch.
fn switch_devices(app: &Engine) {
    let (pending, service, routing) = (&app.pending, &app.devices, &app.routing);
    let mut round = None;
    loop {
        {
            let mut switched = pending.switched.lock().expect("pending profiles");
            let Some(switched) = switched.as_mut() else { return };
            let wanted = pending.wanted.load(Ordering::SeqCst);
            if switched.on != Some(wanted) {
                let settings = routing.device_switching();
                switched.waiting = if wanted {
                    to_start(&settings, &switched.started)
                } else {
                    to_stop(&settings, &switched.started, switched.on == Some(true))
                };
                switched.on = Some(wanted);
                switched.round += 1;
            }
            if *round.get_or_insert(switched.round) != switched.round {
                return;
            }
            let changed = switched.attempt(wanted, |device, pending, started| {
                if wanted {
                    start_device(service, device, pending)
                } else {
                    stop_device(service, device, pending.switching, started)
                }
            });
            if changed {
                app.devices_changed();
            }
            if switched.waiting.is_empty() {
                return;
            }
        }
        thread::sleep(Duration::from_secs(30));
    }
}

/// Switches the devices back when Neuron quits: as a stop after routing ran, else only those whose
/// stop has not reached them yet.
fn stop_devices_on_quit(app: &Engine) {
    let (service, routing) = (&app.devices, &app.routing);
    // Waits for a switch in progress, which a few seconds at most cover (`run`).
    let switched = app.pending.switched.lock().expect("pending profiles").take();
    let Switched { on, waiting, started, .. } = switched.unwrap_or_default();
    let stops = match on {
        Some(false) => waiting,
        _ => to_stop(&routing.device_switching(), &started, on == Some(true)),
    };
    // Routing stopping ended the commands inputs held (a mouse's DPI, a keyboard's layer): done
    // first.
    service.flush();
    for (device, pending) in stops {
        let _ = stop_device(service, &device, pending.switching, started.get(&device).copied());
    }
}

/// Why Neuron reads a device's buttons again (`follow_buttons`).
enum Refresh {
    /// Neuron changed the profile the device uses, or its buttons.
    Changed(String),
    /// The device was used, and may use another profile, chosen on the device (`InputEvent::Used`).
    Used(String),
    /// An input service of the device at this address sent its first event to Neuron: it may be
    /// another unit than the one found there, plugged in since (`InputEvent::Appeared`).
    Appeared(String),
}

/// Keeps what routing knows of the devices' buttons in line with them (`Routing::learn`): after the editor’s initial scan, each device Neuron changes, and one in use whose profile in use changed on
/// the device, which a single request tells.
fn follow_buttons(weak: std::sync::Weak<Engine>, refreshes: mpsc::Receiver<Refresh>) {
    while let Ok(first) = refreshes.recv() {
        let Some(app) = weak.upgrade() else { break };
        let service = &app.devices;
        let routing = &app.routing;
        let (mut changed, mut used, mut appeared) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        for refresh in std::iter::once(first).chain(refreshes.try_iter()) {
            match refresh {
                Refresh::Changed(device) => changed.insert(device),
                Refresh::Used(device) => used.insert(device),
                Refresh::Appeared(address) => appeared.insert(address),
            };
        }
        // Every device's services are new to Neuron when it starts: one request tells whether it is
        // the unit found there, before reading everything again.
        for address in appeared.difference(&changed.clone()) {
            if service.is_new_unit(address) {
                changed.insert(address.clone());
            }
        }
        for device in used.difference(&changed.clone()) {
            // Named before Neuron read which unit it is, as during the first scan: its first event
            // asked already (`Appeared`), and a connection may have two devices to read.
            if !service.listed(device) {
                continue;
            }
            let known = routing.learned_profile(device);
            if known.is_none_or(|known| service.active_profile(device) != Ok(known)) {
                changed.insert(device.clone());
            }
        }
        for device in changed {
            let read_from = Instant::now();
            let statuses = service.scan(Some(&device));
            app.learn(&statuses, read_from);
            app.devices_changed();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_profile_ends_only_this_attempt_and_does_not_schedule_a_restore() {
        let rule = Switching { start: OnStart::Profile(3), stop: OnStop::Previous };
        let rules = BTreeMap::from([("mouse".into(), rule), ("other".into(), rule)]);
        let mut state = Switched { waiting: to_start(&rules, &BTreeMap::new()), ..Default::default() };
        assert!(state.attempt(true, |device, pending, _| {
            pending.from = Some(1);
            if device == "mouse" { Ok(ProfileSwitch::Missing(3)) } else { Err("timeout".into()) }
        }));
        assert!(!state.started.contains_key("mouse"));
        assert_eq!(state.waiting.len(), 1);
        assert!(!state.attempt(true, |device, _, previous| {
            assert_eq!(device, "other");
            assert!(matches!(previous, Some(Started { from: 1, to: 3 })));
            Err("asleep".into())
        }));
        let next = to_start(&rules, &state.started);
        assert_eq!(next["mouse"].from, None);
        assert_eq!(next["mouse"].switching.start, OnStart::Profile(3));
    }

    #[test]
    fn missing_profile_on_stop_clears_the_previous_slot_even_after_a_retry() {
        let mut state = Switched::default();
        state.started.insert("mouse".into(), Started { from: 1, to: 3 });
        state.waiting = to_stop(&BTreeMap::new(), &state.started, true);
        assert!(!state.attempt(false, |_, _, _| Err("asleep".into())));
        assert!(state.attempt(false, |_, _, previous| {
            assert!(matches!(previous, Some(Started { from: 1, to: 3 })));
            Ok(ProfileSwitch::Missing(1))
        }));
        assert!(state.waiting.is_empty());
        assert!(state.started.is_empty());
    }

    #[test]
    fn manual_control_cancels_the_retry_and_previous_slot_for_one_device() {
        let rule = Switching { start: OnStart::Profile(3), stop: OnStop::Previous };
        let rules = BTreeMap::from([("mouse".into(), rule), ("other".into(), rule)]);
        let started = BTreeMap::from([
            ("mouse".into(), Started { from: 1, to: 3 }),
            ("other".into(), Started { from: 2, to: 3 }),
        ]);
        let state = Switched { waiting: to_start(&rules, &started), started, ..Default::default() };
        let pending = PendingProfiles { switched: Mutex::new(Some(state)), ..Default::default() };

        pending.forget("mouse");

        let mut state = pending.switched.into_inner().unwrap().unwrap();
        assert!(!state.waiting.contains_key("mouse"));
        assert_eq!(state.waiting["other"].from, Some(2));

        // On pause, only the other device has a previous slot for stop_device to restore.
        let pause = to_stop(&rules, &state.started, true);
        let restore = |id: &str| (pause[id].switching.stop, state.started.get(id).copied());
        assert!(matches!(restore("mouse"), (OnStop::Previous, None)));
        assert!(matches!(restore("other"), (OnStop::Previous, Some(Started { from: 2, to: 3 }))));

        let next = to_start(&rules, &state.started);
        assert_eq!(next["mouse"].from, None);
        assert_eq!(next["other"].from, Some(2));

        // A fresh start can race the deletion after forget. The saved rule still names slot 3.
        state.waiting = next;
        state.attempt(true, |device, pending, _| {
            if device == "mouse" {
                pending.from = Some(1);
                Ok(ProfileSwitch::Missing(3))
            } else {
                Ok(ProfileSwitch::Selected(2))
            }
        });
        assert!(state.waiting.is_empty());
        assert!(!state.started.contains_key("mouse"));
        assert_eq!(state.started["other"].from, 2);
    }
}
