//! One optional reader per input service, using the existing layer engine.
//! No USB configuration writes or polling. The transport retries transient failures.
use super::super::router::Verdict;
use super::{Shared, Via, named, run_scripts};
use crate::config::{StickRoute, StickTuning, StickTurn};
use crate::service::StickInputs;
#[path = "ojd.rs"]
mod ojd;
use crate::units;
use neuron_core::{Cardinal, DeviceId, Diagonal, Direction, Profile, Signal, StickMapper};
use neuron_devices::razer::analog;
use neuron_devices::razer::tartarus::{StickMode, StickSettings, StickSide};
use std::{
    collections::HashMap,
    ffi::c_void,
    sync::{Arc, Mutex, PoisonError, atomic::Ordering},
};

pub(super) fn needed(profile: &Profile) -> bool {
    profile
        .layers
        .iter()
        .flat_map(|l| l.devices.values())
        .any(|bindings| bindings.keys().any(|id| id.0.starts_with("stick:") || id.0.starts_with("stick_")))
}

const AXES: [(Direction, Cardinal); 4] = [
    (Direction::UP, Cardinal::Up),
    (Direction::DOWN, Cardinal::Down),
    (Direction::LEFT, Cardinal::Left),
    (Direction::RIGHT, Cardinal::Right),
];

// XINPUT_GAMEPAD.wButtons, low nibble. The keypad already applied its
// thresholds and orientation. Only rotate by the explicit local preference.
fn dpad(buttons: u8, four_way: bool, turn: StickTurn) -> Direction {
    let bits = buttons & 0x0f;
    if (four_way && bits.count_ones() > 1) || bits & 3 == 3 || bits & 12 == 12 {
        return Direction::NONE;
    }
    let directions = [Direction::UP, Direction::RIGHT, Direction::DOWN, Direction::LEFT];
    let offset = match turn {
        StickTurn::None => 0,
        StickTurn::Right => 1,
        StickTurn::Half => 2,
        StickTurn::Left => 3,
    };
    let mut result = Direction::NONE;
    for (i, mask) in [1, 8, 2, 4].into_iter().enumerate() {
        if bits & mask != 0 {
            result = result | directions[(i + offset) % 4];
        }
    }
    result
}

#[derive(Default)]
struct Stick {
    pad: Direction,
    pad_turn: StickTurn,
    // An idle report on one interface must not cancel the other interface.
    channels: [StickMapper; 2],
    exclusive_source: Option<usize>,
    settings: StickSettings,
    tuning: StickTuning,
    click: bool,
    bound_diagonal: Option<Diagonal>,
    held_by: Option<DeviceId>,
}

impl Stick {
    fn direction(&self) -> Direction {
        if !self.pad.is_empty() {
            return self.pad;
        }
        match self.exclusive_source {
            Some(source) => self.channels[source].direction(),
            None => self.channels[0].direction() | self.channels[1].direction(),
        }
    }

    fn centered(&self) -> bool {
        self.pad.is_empty() && self.channels.iter().all(|m| m.direction().is_empty())
    }

    // Keep repeated reports off the routing lock.
    fn read(&mut self, source: u8, bytes: &[u8]) -> Option<(Direction, bool)> {
        let before = self.direction();
        let clicked = self.click;
        if source == 2 {
            self.pad = Direction::NONE;
            for channel in &mut self.channels {
                channel.reset();
            }
            self.exclusive_source = None;
            self.click = false;
            return (!before.is_empty() || clicked).then_some((before, clicked));
        }
        let digital = matches!(self.settings.mode, Some(StickMode::FourWay | StickMode::EightWay));
        // Ignore keyboard motion and emulated thumb axes in D-pad modes.
        if digital && source == 0 {
            return None;
        }
        let (x, y) = match source {
            0 => analog::stick(&analog::parse(bytes)),
            1 if bytes.is_empty() => {
                self.click = false;
                (0, 0)
            }
            1 if bytes.len() >= 14 && bytes.starts_with(&[0, 0x14]) => {
                // WASD can emulate the other stick. Never mix the two pairs.
                let (offset, mask) = match self.settings.side.unwrap_or_default() {
                    StickSide::Left => (6, 0x40),
                    StickSide::Right => (10, 0x80),
                };
                self.click = bytes[2] & mask != 0;
                let axis = |i: usize| i16::from_le_bytes([bytes[i], bytes[i + 1]]);
                (axis(offset), axis(offset + 2))
            }
            _ => return None,
        };
        if digital {
            if self.pad.is_empty() {
                self.pad_turn = self.tuning.dpad_turn;
            }
            self.pad =
                dpad(bytes.get(2).copied().unwrap_or(0), self.settings.mode == Some(StickMode::FourWay), self.pad_turn);
            return (before != self.pad || clicked != self.click).then_some((before, clicked));
        }
        self.pad = Direction::NONE;
        // Keep both sources on one calibration until the held gesture ends.
        // A settings change must not turn a held direction into a new press.
        if self.centered() {
            let mut config = self.tuning.mapper();
            // Pure analog reports already include the firmware turn, even if
            // the separate orientation read failed. Keep the historical +X
            // calibration for unrecognized keymaps.
            if self.settings.mode != Some(StickMode::Analog) {
                config.rotation = (config.rotation + 90.) % 360.;
            }
            for mapper in &mut self.channels {
                mapper.config = config;
            }
        }
        let channel = &mut self.channels[source as usize];
        channel.update_raw(x, y);
        // Keep the first moving source for a single-direction gesture. A late
        // report from the other source must not replay a press at release.
        if channel.config.diagonal_width == 0. && !channel.direction().is_empty() {
            self.exclusive_source.get_or_insert(source as usize);
        } else if self.centered() {
            self.exclusive_source = None;
        }
        (before != self.direction() || clicked != self.click).then_some((before, clicked))
    }

    fn configure(
        &mut self,
        location: u32,
        (settings, tuning): (StickSettings, StickTuning),
        monitor: &Mutex<Monitor>,
    ) -> Option<(Direction, bool)> {
        let changed = self.settings.mode != settings.mode;
        self.settings = settings;
        self.tuning = tuning;
        if changed {
            // End the previous gesture now, even with no further USB reports.
            return self.monitored_read(location, 2, &[], monitor);
        }
        None
    }

    fn monitored_read(
        &mut self,
        location: u32,
        source: u8,
        bytes: &[u8],
        monitor: &Mutex<Monitor>,
    ) -> Option<(Direction, bool)> {
        let channel = |stick: &Stick| stick.channels.get(usize::from(source)).map(|m| (m.direction(), percentages(m)));
        let before = channel(self);
        let clicked = self.click;
        let change = self.read(source, bytes);
        let lost = source == 2 || (source == 1 && bytes.is_empty());
        // A channel can move within one sector or inside the deadzone.
        // Only digital transitions returned by read() reach the router.
        if lost || change.is_some() || before != channel(self) {
            monitor.lock().unwrap_or_else(PoisonError::into_inner).update(location, self, clicked, lost);
        }
        change
    }

    fn changes(
        &mut self,
        (before, clicked): (Direction, bool),
        binds: impl FnOnce(Diagonal, bool) -> bool,
    ) -> Vec<(Signal, bool)> {
        let after = self.direction();
        let old = self.bound_diagonal;
        // A click or a layer change must not reinterpret a held direction.
        // Two separate reports of cardinal motion cannot create a custom diagonal.
        if before != after {
            self.bound_diagonal = after
                .diagonal()
                .filter(|_| self.pad == after || self.channels.iter().any(|m| m.direction() == after))
                .filter(|&d| binds(d, clicked && !self.click));
        }
        let from = if old.is_some() { Direction::NONE } else { before };
        let to = if self.bound_diagonal.is_some() { Direction::NONE } else { after };
        let mut changes = Vec::new();
        for down in [false, true] {
            for (mask, axis) in AXES {
                if from.contains(mask) != down && to.contains(mask) == down {
                    changes.push((Signal::Stick(axis), down));
                }
            }
            if old != self.bound_diagonal
                && let Some(d) = if down { self.bound_diagonal } else { old }
            {
                changes.push((Signal::StickDiagonal(d), down));
            }
            if self.click != clicked && self.click == down {
                changes.push((Signal::StickClick, down));
            }
        }
        changes
    }

    #[cfg(test)]
    fn update(&mut self, source: u8, bytes: &[u8]) -> Vec<(Signal, bool)> {
        self.read(source, bytes).map_or_else(Vec::new, |before| self.changes(before, |_, _| false))
    }

    #[cfg(test)]
    fn release(&mut self) -> Vec<(Signal, bool)> {
        self.update(2, &[])
    }
}

fn percentages(mapper: &StickMapper) -> (i8, i8) {
    let (x, y) = mapper.position();
    let percent = |v: f64| (100. * v.clamp(-1., 1.)).round() as i8;
    (percent(x), percent(y))
}

/// Distinct D-pad sectors for one observation. A diagonal is its own sector,
/// not evidence that the two neighboring cardinals were reached.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DpadDirections(u8);

impl DpadDirections {
    fn bit(d: Direction) -> u8 {
        use Direction as D;
        let sectors = [
            D::UP,
            D::UP | D::RIGHT,
            D::RIGHT,
            D::DOWN | D::RIGHT,
            D::DOWN,
            D::DOWN | D::LEFT,
            D::LEFT,
            D::UP | D::LEFT,
        ];
        sectors.iter().position(|&sector| sector == d).map_or(0, |i| 1 << i)
    }

    pub fn insert(&mut self, direction: Direction) {
        self.0 |= Self::bit(direction);
    }

    pub fn contains(self, direction: Direction) -> bool {
        self.0 & Self::bit(direction) != 0
    }
}

/// Calibrated stick state. No raw HID reports, mapped actions or other inputs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StickActivity {
    pub hid: Direction,
    pub xinput: Direction,
    /// Signed (right, up) percentages before the deadzone, per channel.
    pub hid_axes: (i8, i8),
    pub xinput_axes: (i8, i8),
    pub direction: Direction,
    /// Includes a direction already held when the panel opened.
    pub dpad_seen: DpadDirections,
    pub pressed: bool,
    pub presses: u32,
    pub releases: u32,
}

struct Watch {
    location: u32,
    dpad_seen: DpadDirections,
    presses: u32,
    releases: u32,
    send: Box<dyn Fn(StickActivity) -> bool + Send>,
}

#[derive(Default)]
struct Monitor {
    // An already held input is visible on opening, without counting an extra press.
    held: HashMap<u32, StickActivity>,
    watch: Option<Watch>,
}

impl Monitor {
    fn start(&mut self, location: u32, send: impl Fn(StickActivity) -> bool + Send + 'static) {
        let initial = self.held.get(&location).copied().unwrap_or_default();
        self.watch = send(initial).then(|| Watch {
            location,
            dpad_seen: initial.dpad_seen,
            presses: 0,
            releases: 0,
            send: Box::new(send),
        });
    }

    fn update(&mut self, location: u32, stick: &Stick, previous_click: bool, lost: bool) {
        let mut sample = StickActivity {
            hid: stick.channels[0].direction(),
            xinput: stick.channels[1].direction() | stick.pad,
            hid_axes: percentages(&stick.channels[0]),
            xinput_axes: percentages(&stick.channels[1]),
            direction: stick.direction(),
            pressed: stick.click,
            ..Default::default()
        };
        // Cache only the current sector for reopening. Analog channels can
        // combine into a direction but do not produce D-pad observations.
        if !stick.pad.is_empty() {
            sample.dpad_seen.insert(stick.pad);
        }
        if stick.centered() && !stick.click && sample.hid_axes == (0, 0) && sample.xinput_axes == (0, 0) {
            self.held.remove(&location);
        } else {
            self.held.insert(location, sample);
        }
        let Some(watch) = self.watch.as_mut().filter(|w| w.location == location) else { return };
        // A transport reset can release routed keys, but isn't a physical click release.
        if lost {
            self.watch = None;
            return;
        }
        if previous_click != stick.click {
            if stick.click {
                watch.presses = watch.presses.saturating_add(1);
            } else {
                watch.releases = watch.releases.saturating_add(1);
            }
        }
        // Coalescing on the UI channel must not lose a brief diagonal.
        watch.dpad_seen.0 |= sample.dpad_seen.0;
        sample.dpad_seen = watch.dpad_seen;
        sample.presses = watch.presses;
        sample.releases = watch.releases;
        if !(watch.send)(sample) {
            self.watch = None;
        }
    }
}

type SharedMonitor = Arc<Mutex<Monitor>>;

struct Context {
    shared: Arc<Shared>,
    sticks: HashMap<u32, Stick>,
    monitor: SharedMonitor,
}
type Receive = unsafe extern "C" fn(*mut c_void, u32, u8, *const u8, usize);
unsafe extern "C" {
    fn neuron_stick_start(context: *mut c_void, receive: Receive, allowed: *const u32, count: usize) -> *mut c_void;
    fn neuron_stick_configure(handle: *mut c_void, allowed: *const u32, count: usize);
    fn neuron_stick_external(handle: *mut c_void, port: u32, report: *const u8) -> bool;
    fn neuron_stick_stop(handle: *mut c_void);
}

#[derive(Debug, PartialEq, Eq)]
struct Routes {
    // None retains auto-discovery for installations without external routing.
    direct: Option<Vec<u32>>,
    combined: Option<u32>,
}

impl Routes {
    fn new(inputs: &StickInputs) -> Self {
        let direct = inputs.wait_for_scan.then(|| {
            inputs
                .ports
                .iter()
                .filter_map(|(&port, (settings, t))| {
                    (t.route_for(settings.mode) == StickRoute::Neuron
                        && (settings.mode.is_some() || t.dpad_route == StickRoute::Neuron))
                        .then_some(port)
                })
                .collect()
        });
        // The CLI addresses a model, not a port. Never pick between two keypads.
        let combined = inputs.ports.first_key_value().and_then(|(&port, (settings, t))| {
            (inputs.ports.len() == 1
                && t.route_for(settings.mode) == StickRoute::Both
                && match settings.mode {
                    Some(StickMode::Analog) => settings.side.is_some(),
                    Some(StickMode::FourWay | StickMode::EightWay) => true,
                    None => false,
                })
            .then_some(port)
        });
        Self { direct, combined }
    }
}

struct Forward {
    handle: *mut c_void,
    port: u32,
}
// SAFETY: the sole owner is the worker joined by Reader before releasing
// the handle. All access to the reader's state goes through its serial queue.
unsafe impl Send for Forward {}

impl Forward {
    fn send(&self, bytes: Option<&[u8; 20]>) -> bool {
        // SAFETY: dispatch_sync finishes using the report before this call returns.
        unsafe { neuron_stick_external(self.handle, self.port, bytes.map_or(std::ptr::null(), |b| b.as_ptr())) }
    }
}

pub(super) struct Reader {
    handle: *mut c_void,
    context: *mut Context,
    monitor: SharedMonitor,
    routes: Routes,
    watch: Option<ojd::Watch>,
}
// SAFETY: stick.m owns a serial queue and synchronously detaches its context.
// The CLI worker synchronously forwards on that same queue and is joined before stop.
unsafe impl Send for Reader {}

impl Reader {
    pub(super) fn open(shared: &Arc<Shared>) -> Option<Self> {
        if !super::input_monitoring_granted() {
            return None;
        }
        let routes = Routes::new(&shared.stick_inputs.lock().unwrap_or_else(PoisonError::into_inner));
        let monitor = SharedMonitor::default();
        let context = Box::into_raw(Box::new(Context {
            shared: shared.clone(),
            sticks: HashMap::new(),
            monitor: monitor.clone(),
        }));
        let mut reader = Self { handle: std::ptr::null_mut(), context, monitor, routes, watch: None };
        reader.configure(shared);
        Some(reader)
    }

    pub(super) fn configure(&mut self, shared: &Arc<Shared>) {
        let routes = Routes::new(&shared.stick_inputs.lock().unwrap_or_else(PoisonError::into_inner));
        if routes.combined != self.routes.combined || self.watch.as_ref().is_some_and(ojd::Watch::finished) {
            self.watch.take();
        }
        let (allowed, count) = routes.direct.as_ref().map_or((std::ptr::null(), 0), |p| (p.as_ptr(), p.len()));
        // SAFETY: the transport copies the list synchronously. A null handle
        // has no pending callbacks and can be retried on the next scan.
        unsafe {
            if self.handle.is_null() {
                if allowed.is_null() || count > 0 || routes.combined.is_some() {
                    self.handle = neuron_stick_start(self.context.cast(), receive, allowed, count);
                }
            } else {
                neuron_stick_configure(self.handle, allowed, count);
            }
        }
        if let Some(port) = routes.combined
            && self.watch.is_none()
            && !self.handle.is_null()
        {
            self.watch = ojd::Watch::start(Forward { handle: self.handle, port });
        }
        self.routes = routes;
    }

    pub(super) fn observe(&self, location: u32, send: impl Fn(StickActivity) -> bool + Send + 'static) -> bool {
        let mut monitor = self.monitor.lock().unwrap_or_else(PoisonError::into_inner);
        if self.routes.combined == Some(location) {
            if self.watch.as_ref().is_none_or(|w| !w.ready()) {
                return false;
            }
        } else if self.handle.is_null() || self.routes.direct.as_ref().is_some_and(|ports| !ports.contains(&location)) {
            return false;
        }
        monitor.start(location, send);
        true
    }
}
impl Drop for Reader {
    fn drop(&mut self) {
        self.watch.take();
        if !self.handle.is_null() {
            // SAFETY: stop drains the serial queue before returning.
            unsafe { neuron_stick_stop(self.handle) }
        }
        // SAFETY: no callbacks can reach this context now.
        let mut context = unsafe { Box::from_raw(self.context) };
        for port in context.sticks.keys().copied().collect::<Vec<_>>() {
            context.route(port, 2, &[]);
        }
    }
}

unsafe extern "C" fn receive(ctx: *mut c_void, location: u32, source: u8, data: *const u8, len: usize) {
    // SAFETY: stick.m serializes callbacks and keeps report bytes alive until return.
    let context = unsafe { &mut *ctx.cast::<Context>() };
    let bytes = if data.is_null() { &[] } else { unsafe { std::slice::from_raw_parts(data, len) } };
    context.route(location, source, bytes);
}

impl Context {
    fn route(&mut self, location: u32, source: u8, bytes: &[u8]) {
        let Context { shared, sticks, monitor } = self;
        if !shared.running.load(Ordering::Acquire) {
            return;
        }
        // Settings change on this serial queue, between complete reports.
        let current = || {
            shared
                .stick_inputs
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .ports
                .get(&location)
                .copied()
                .unwrap_or_default()
        };
        let stick = sticks.entry(location).or_insert_with(|| {
            let (settings, tuning) = current();
            Stick { settings, tuning, ..Default::default() }
        });
        let change = if source == 3 {
            stick.configure(location, current(), monitor)
        } else {
            stick.monitored_read(location, source, bytes, monitor)
        };
        if let Some(before) = change {
            let mut state = shared.state();
            let device = stick.held_by.take().unwrap_or_else(|| {
                let address = DeviceId::new(units::address("1532:02eb", Some(location)));
                named(&state.units, &address)
            });
            state.router.set_time(shared.started.elapsed());
            for (signal, down) in stick.changes(before, |d, release| state.router.binds_diagonal(&device, d, release)) {
                let (verdict, trace) = state.router.stick(&device, signal, down);
                if let (Some(observer), Some(trace)) = (&shared.observer, trace) {
                    observer(&trace);
                }
                if let Verdict::Replace(outputs) | Verdict::PassAndPost { outputs, .. } = verdict {
                    let outputs = run_scripts(&mut state, shared.scripts.as_deref(), outputs);
                    shared.post(&outputs, Via::Hid);
                }
            }
            if stick.click || !stick.direction().is_empty() {
                stick.held_by = Some(device);
            }
        }
        if source == 2 {
            sticks.remove(&location);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Router;
    use super::*;
    use neuron_core::{Action, Key, Layer, Output};

    #[test]
    fn external_routes_never_claim_the_selected_usb_port() {
        let mut inputs = StickInputs::default();
        assert_eq!(Routes::new(&inputs).direct, None);
        inputs.wait_for_scan = true;
        let idle = Routes { direct: Some(vec![]), combined: None };
        assert_eq!(Routes::new(&inputs), idle);
        let mut tuning = StickTuning { route: StickRoute::Gamepad, ..Default::default() };
        let settings =
            StickSettings { mode: Some(StickMode::Analog), side: Some(StickSide::Left), ..Default::default() };
        inputs.ports.insert(42, (settings, tuning));
        assert_eq!(Routes::new(&inputs), idle);
        tuning.route = StickRoute::Both;
        inputs.ports.insert(42, (settings, tuning));
        assert_eq!(Routes::new(&inputs), Routes { direct: Some(vec![]), combined: Some(42) });
        inputs.ports.insert(9, (settings, StickTuning::default()));
        assert_eq!(Routes::new(&inputs), Routes { direct: Some(vec![9]), combined: None });
        inputs.ports.remove(&9);
        inputs.ports.get_mut(&42).unwrap().0.side = None;
        assert_eq!(Routes::new(&inputs), idle);
        for mode in [StickMode::FourWay, StickMode::EightWay] {
            let digital = StickSettings { mode: Some(mode), ..Default::default() };
            inputs.ports.insert(42, (digital, tuning));
            assert_eq!(Routes::new(&inputs), Routes { direct: Some(vec![42]), combined: None });
            inputs.ports.insert(42, (digital, StickTuning { dpad_route: StickRoute::Both, ..Default::default() }));
            assert_eq!(Routes::new(&inputs), Routes { direct: Some(vec![]), combined: Some(42) });
            inputs.ports.insert(9, (digital, StickTuning::default()));
            assert_eq!(Routes::new(&inputs), Routes { direct: Some(vec![9]), combined: None });
            inputs.ports.remove(&9);
            let external = StickTuning { dpad_route: StickRoute::Gamepad, ..Default::default() };
            inputs.ports.insert(42, (digital, external));
            assert_eq!(Routes::new(&inputs), idle);
            inputs.ports.insert(42, (StickSettings::default(), external));
            assert_eq!(Routes::new(&inputs), idle);
        }
    }

    fn route_report(stick: &mut Stick, router: &mut Router, source: u8, bytes: &[u8]) -> Vec<Output> {
        let device = DeviceId::from("pad");
        let Some(before) = stick.read(source, bytes) else { return vec![] };
        let mut posted = Vec::new();
        for (signal, down) in stick.changes(before, |d, release| router.binds_diagonal(&device, d, release)) {
            match router.stick(&device, signal, down).0 {
                Verdict::Replace(outputs) | Verdict::PassAndPost { outputs, .. } => {
                    posted.extend(outputs.into_iter().map(|(out, _)| out));
                }
                Verdict::Pass { .. } => {}
            }
        }
        posted
    }

    fn report(x: i16, y: i16, click: bool) -> [u8; 20] {
        let mut usb = [0; 20];
        usb[1] = 0x14;
        if click {
            usb[2] = 0x80;
        }
        usb[10..12].copy_from_slice(&x.to_le_bytes());
        usb[12..14].copy_from_slice(&y.to_le_bytes());
        usb
    }

    #[test]
    fn monitoring_tracks_small_motion_without_routing_or_counting_clicks() {
        let monitor = Mutex::new(Monitor::default());
        let mut stick = Stick::default();
        // The fallback calibration turns positive device X into up, even inside the deadzone.
        assert_eq!(stick.monitored_read(42, 1, &report(3277, 0, false), &monitor), None);
        let (tx, rx) = std::sync::mpsc::channel();
        monitor.lock().unwrap().start(42, move |a| tx.send(a).is_ok());
        let first = rx.try_recv().unwrap();
        assert_eq!(first, StickActivity { xinput_axes: (0, 10), ..Default::default() });
        assert_eq!(stick.monitored_read(42, 1, &report(3278, 0, false), &monitor), None);
        assert!(rx.try_recv().is_err());

        // Captured HID motion (-1869, 1329) is independent of the XInput pair.
        let hid = [11, 0xfb, 0xf8, 0xb3, 0xfc, 0x05, 0x31, 0];
        assert_eq!(stick.monitored_read(42, 0, &hid, &monitor), None);
        assert_eq!(rx.try_recv().unwrap(), StickActivity { hid_axes: (-4, -6), ..first });
        assert_eq!(
            stick.monitored_read(42, 1, &report(i16::MAX, i16::MIN, false), &monitor),
            Some((Direction::NONE, false))
        );
        assert_eq!(rx.try_recv().unwrap().xinput_axes, (100, 100));
        assert_eq!(stick.monitored_read(42, 1, &report(16384, -16384, false), &monitor), None);
        let sample = rx.try_recv().unwrap();
        assert_eq!(sample.xinput_axes, (50, 50));
        assert_eq!(sample.dpad_seen, DpadDirections::default());
        assert_eq!(sample.direction, Direction::UP | Direction::RIGHT);
        assert_eq!((sample.presses, sample.releases), (0, 0));
        stick.monitored_read(42, 2, &[], &monitor);
        assert!(monitor.lock().unwrap().held.is_empty());
    }

    #[test]
    fn monitoring_counts_only_distinct_rotated_dpad_sectors_on_the_watched_port() {
        let monitor = Mutex::new(Monitor::default());
        let mut stick = Stick::default();
        stick.settings.mode = Some(StickMode::EightWay);
        stick.tuning.dpad_turn = StickTurn::Right;
        let mut other = Stick::default();
        other.settings.mode = Some(StickMode::EightWay);
        let send = |stick: &mut Stick, port, bits| {
            let mut usb = report(0, 0, false);
            usb[2] = bits;
            stick.monitored_read(port, 1, &usb, &monitor)
        };
        let open = || {
            let (tx, rx) = std::sync::mpsc::channel();
            monitor.lock().unwrap().start(42, move |sample| tx.send(sample).is_ok());
            rx
        };
        send(&mut stick, 42, 9);
        let rx = open();
        let initial = rx.try_recv().unwrap();
        assert_eq!(initial.direction, Direction::DOWN | Direction::RIGHT);
        assert!(initial.dpad_seen.contains(initial.direction));
        assert!(!initial.dpad_seen.contains(Direction::RIGHT));
        assert!(!initial.dpad_seen.contains(Direction::DOWN));
        send(&mut other, 7, 1);
        for bits in [0, 9, 0x80, 3, 0] {
            send(&mut stick, 42, bits);
        }
        let last = rx.try_iter().last().unwrap();
        assert_eq!(last.dpad_seen, initial.dpad_seen);
        assert_eq!((last.presses, last.releases), (1, 1));
        for bits in [1, 9, 8, 10, 2, 6, 4, 5, 0] {
            send(&mut stick, 42, bits);
        }
        let last = rx.try_iter().last().unwrap();
        assert_eq!(last.direction, Direction::NONE);
        assert_eq!(last.dpad_seen.0.count_ones(), 8);
        assert!(!last.dpad_seen.contains(Direction::NONE));
        send(&mut stick, 42, 1);
        let reopened = open();
        let first = reopened.try_recv().unwrap();
        assert_eq!(first.dpad_seen.0.count_ones(), 1);
        assert!(first.dpad_seen.contains(Direction::RIGHT));
        stick.monitored_read(42, 2, &[], &monitor);
        assert_eq!(reopened.try_recv(), Err(std::sync::mpsc::TryRecvError::Disconnected));

        stick.settings.mode = Some(StickMode::FourWay);
        let rx = open();
        assert_eq!(rx.try_recv().unwrap(), StickActivity::default());
        for bits in [1, 9, 8, 10, 2, 6, 4, 5, 0] {
            send(&mut stick, 42, bits);
        }
        let last = rx.try_iter().last().unwrap();
        assert_eq!(last.dpad_seen.0.count_ones(), 4);
        assert!(AXES.iter().all(|&(axis, _)| last.dpad_seen.contains(axis)));
    }

    #[test]
    fn monitoring_follows_one_port_and_counts_edges_even_when_motion_overlaps() {
        let monitor = Mutex::new(Monitor::default());
        let mut stick = Stick::default();
        let mut other = Stick::default();
        let hid_up = [11, 0xfb, 0x7f, 0xff, 0];
        let usb_up = report(24000, 0, false);
        let down = report(24000, 0, true);
        let (tx, rx) = std::sync::mpsc::channel();
        stick.monitored_read(42, 0, &hid_up, &monitor);
        monitor.lock().unwrap().start(42, move |a| tx.send(a).is_ok());
        let first = rx.try_recv().unwrap();
        assert_eq!(first.hid, Direction::UP);
        assert_eq!(first.xinput, Direction::NONE);
        other.monitored_read(7, 1, &down, &monitor);
        other.monitored_read(7, 2, &[], &monitor);
        assert!(rx.try_recv().is_err());
        assert_eq!(stick.monitored_read(42, 1, &usb_up, &monitor), None);
        let both = rx.try_recv().unwrap();
        assert_eq!((both.hid, both.xinput, both.direction), (Direction::UP, Direction::UP, Direction::UP));
        for n in 1..=3 {
            assert_eq!(stick.monitored_read(42, 1, &down, &monitor), Some((Direction::UP, false)));
            assert_eq!(stick.monitored_read(42, 1, &down, &monitor), None);
            let held = rx.try_recv().unwrap();
            assert!(held.pressed);
            assert_eq!((held.presses, held.releases), (n, n - 1));
            assert!(rx.try_recv().is_err());
            stick.monitored_read(42, 1, &usb_up, &monitor);
            let released = rx.try_recv().unwrap();
            assert!(!released.pressed);
            assert_eq!((released.presses, released.releases), (n, n));
        }
        stick.monitored_read(42, 2, &[], &monitor);
        assert_eq!(rx.try_recv(), Err(std::sync::mpsc::TryRecvError::Disconnected));
        assert!(monitor.lock().unwrap().held.is_empty());
    }

    #[test]
    fn monitoring_reopens_with_no_history_and_ignores_a_transport_release() {
        let monitor = Mutex::new(Monitor::default());
        let mut stick = Stick {
            settings: StickSettings { side: Some(StickSide::Left), ..Default::default() },
            ..Default::default()
        };
        let mut down = report(0, 0, false);
        down[2] = 0x40;
        let (tx, rx) = std::sync::mpsc::channel();
        monitor.lock().unwrap().start(1, move |a| tx.send(a).is_ok());
        assert_eq!(rx.try_recv().unwrap(), StickActivity::default());
        stick.monitored_read(1, 1, &report(32000, 0, true), &monitor);
        assert!(rx.try_recv().is_err());
        stick.monitored_read(1, 1, &down, &monitor);
        assert_eq!(rx.try_recv().unwrap().presses, 1);
        let (tx2, rx2) = std::sync::mpsc::channel();
        monitor.lock().unwrap().start(1, move |a| tx2.send(a).is_ok());
        assert_eq!(rx2.try_recv().unwrap(), StickActivity { pressed: true, ..Default::default() });
        stick.monitored_read(1, 1, &[], &monitor);
        assert_eq!(rx2.try_recv(), Err(std::sync::mpsc::TryRecvError::Disconnected));
        assert!(monitor.lock().unwrap().held.is_empty());
    }

    #[test]
    fn eight_hid_sectors_emit_eight_distinct_keys_without_a_controller_click() {
        use Output::{KeyDown, KeyUp};
        let sectors = [
            ("up", 1, 0),
            ("up_right", 1, -1),
            ("right", 0, -1),
            ("down_right", -1, -1),
            ("down", -1, 0),
            ("down_left", -1, 1),
            ("left", 0, 1),
            ("up_left", 1, 1),
        ];
        let mut layer = Layer::new("base", "Base");
        let digit = |i: usize| Key(30 + i as u16);
        for (i, (name, _, _)) in sectors.iter().enumerate() {
            layer = layer.bind("pad", format!("stick:{name}").as_str(), Action::keys(&[digit(i)]));
        }
        let profile = Profile { name: "Test".into(), layers: vec![layer] };
        assert!(needed(&profile));
        let mut router = Router::new(profile, []);
        let mut stick = Stick::default();
        for (i, (_, x, y)) in sectors.into_iter().enumerate() {
            // Report 11, signed big-endian X and Y in the keypad's physical orientation.
            let [xh, xl] = (x * 22000i16).to_be_bytes();
            let [yh, yl] = (y * 22000i16).to_be_bytes();
            let hid = [11, 0xfb, xh, xl, 0xfc, yh, yl, 0];
            let mut expected = Vec::new();
            if i > 0 {
                expected.push(KeyUp(digit(i - 1)));
            }
            expected.push(KeyDown(digit(i)));
            assert_eq!(route_report(&mut stick, &mut router, 0, &hid), expected);
            assert!(route_report(&mut stick, &mut router, 0, &hid).is_empty());
            assert!(route_report(&mut stick, &mut router, 1, &report(0, 0, false)).is_empty());
        }
        assert_eq!(route_report(&mut stick, &mut router, 0, &[11, 0]), [KeyUp(digit(7))]);
        assert!(router.reset().is_empty());
    }

    #[test]
    fn dpad_diagonals_combine_or_replace_keys_and_release_on_disconnect() {
        use Output::{KeyDown, KeyUp};
        let layer = Layer::new("base", "Base")
            .bind("pad", "stick:up", Action::keys(&[Key::W]))
            .bind("pad", "stick:left", Action::keys(&[Key::A]))
            .bind("pad", "stick:up_right", Action::keys(&[Key::E]));
        let mut router = Router::new(Profile { name: "Test".into(), layers: vec![layer] }, []);
        let mut stick = Stick::default();
        stick.settings.mode = Some(StickMode::EightWay);
        let mut send = |bits| {
            let mut usb = report(0, 0, false);
            usb[2] = bits;
            route_report(&mut stick, &mut router, 1, &usb)
        };
        assert_eq!(send(1), [KeyDown(Key::W)]);
        assert_eq!(send(5), [KeyDown(Key::A)]);
        assert_eq!(send(9), [KeyUp(Key::W), KeyUp(Key::A), KeyDown(Key::E)]);
        assert!(send(9).is_empty());
        assert_eq!(route_report(&mut stick, &mut router, 2, &[]), [KeyUp(Key::E)]);
        assert!(router.reset().is_empty());
    }

    #[test]
    fn bound_diagonal_replaces_both_axes_and_unbound_diagonal_keeps_shared_keys() {
        use Output::{KeyDown, KeyUp};
        let layer = Layer::new("base", "Base")
            .bind("pad", "stick:up", Action::keys(&[Key::W]))
            .bind("pad", "stick:right", Action::keys(&[Key::D]))
            .bind("pad", "stick:left", Action::keys(&[Key::A]))
            .bind("pad", "stick:click", Action::keys(&[Key::S]))
            .bind("pad", "stick:up_right", Action::keys(&[Key::E]));
        let mut router =
            Router::new(Profile { name: "Test".into(), layers: vec![layer, Layer::new("game", "Game")] }, []);
        router.move_to(&"game".into());
        let mut stick = Stick::default();
        let mut send = |x, y, click| route_report(&mut stick, &mut router, 1, &report(x, y, click));
        assert_eq!(send(24000, 0, false), [KeyDown(Key::W)]);
        assert_eq!(send(24000, 24000, false), [KeyDown(Key::A)]);
        assert_eq!(send(24000, 0, false), [KeyUp(Key::A)]);
        assert_eq!(send(24000, -24000, false), [KeyUp(Key::W), KeyDown(Key::E)]);
        assert!(send(24000, -24000, false).is_empty());
        assert_eq!(send(24000, -24000, true), [KeyDown(Key::S)]);
        assert_eq!(send(0, -24000, true), [KeyUp(Key::E), KeyDown(Key::D)]);
        assert_eq!(send(24000, -24000, true), [KeyUp(Key::D), KeyDown(Key::E)]);
        assert_eq!(route_report(&mut stick, &mut router, 2, &[]), [KeyUp(Key::E), KeyUp(Key::S)]);
        assert!(router.reset().is_empty());
    }

    #[test]
    fn a_layer_can_restore_both_axes_without_changing_the_base_corner() {
        use Output::{KeyDown, KeyUp};
        let base = Layer::new("base", "Base")
            .bind("pad", "stick:up", Action::keys(&[Key::W]))
            .bind("pad", "stick:right", Action::keys(&[Key::D]))
            .bind("pad", "stick:up_right", Action::keys(&[Key::E]));
        let game = Layer::new("game", "Game").bind("pad", "stick:up_right", Action::CombineDirections).bind(
            "pad",
            "stick:right",
            Action::keys(&[Key::A]),
        );
        let mut router = Router::new(Profile { name: "Test".into(), layers: vec![base, game] }, []);
        let mut stick = Stick::default();
        let diagonal = report(24000, -24000, false);
        router.move_to(&"game".into());
        assert_eq!(route_report(&mut stick, &mut router, 1, &report(24000, 0, false)), [KeyDown(Key::W)]);
        assert_eq!(route_report(&mut stick, &mut router, 1, &diagonal), [KeyDown(Key::A)]);
        assert!(route_report(&mut stick, &mut router, 1, &diagonal).is_empty());
        router.move_to(&"base".into());
        assert_eq!(route_report(&mut stick, &mut router, 1, &report(0, 0, false)), [KeyUp(Key::W), KeyUp(Key::A)]);
        assert_eq!(route_report(&mut stick, &mut router, 1, &diagonal), [KeyDown(Key::E)]);
        assert_eq!(route_report(&mut stick, &mut router, 2, &[]), [KeyUp(Key::E)]);
        assert!(router.reset().is_empty());
    }

    #[test]
    fn diagonal_uses_the_layer_after_releasing_motion_and_stays_bound_until_release() {
        use neuron_core::LayerMode;
        let base = Layer::new("base", "Base").bind("pad", "stick:up", Action::layer(LayerMode::Hold, "game")).bind(
            "pad",
            "stick:up_right",
            Action::keys(&[Key::E]),
        );
        let game = Layer::new("game", "Game").bind("pad", "stick:up_right", Action::Disabled);
        let mut router = Router::new(Profile { name: "Test".into(), layers: vec![base, game] }, []);
        let mut stick = Stick::default();
        let diagonal = report(24000, -24000, false);
        assert!(route_report(&mut stick, &mut router, 1, &report(24000, 0, false)).is_empty());
        assert_eq!(router.current_layer().unwrap().0, "game".into());
        assert_eq!(route_report(&mut stick, &mut router, 1, &diagonal), [Output::KeyDown(Key::E)]);
        assert_eq!(router.current_layer().unwrap().0, "base".into());
        router.move_to(&"game".into());
        assert!(route_report(&mut stick, &mut router, 1, &report(24000, -24000, true)).is_empty());
        assert_eq!(route_report(&mut stick, &mut router, 1, &report(0, 0, false)), [Output::KeyUp(Key::E)]);
        assert!(route_report(&mut stick, &mut router, 1, &diagonal).is_empty());
        assert_eq!(stick.bound_diagonal, Some(Diagonal::UpRight));
        assert!(route_report(&mut stick, &mut router, 2, &[]).is_empty());
        assert!(router.reset().is_empty());
    }

    #[test]
    fn a_click_hold_only_selects_a_diagonal_while_it_remains_down() {
        use neuron_core::LayerMode;
        let base = Layer::new("base", "Base").bind("pad", "stick:click", Action::layer(LayerMode::Hold, "game")).bind(
            "pad",
            "stick:up",
            Action::keys(&[Key::W]),
        );
        let game = Layer::new("game", "Game").bind("pad", "stick:up_right", Action::keys(&[Key::E]));
        let mut router = Router::new(Profile { name: "Test".into(), layers: vec![base, game] }, []);
        let mut stick = Stick::default();
        for (held, key) in [(true, Key::E), (false, Key::W)] {
            assert!(route_report(&mut stick, &mut router, 1, &report(0, 0, true)).is_empty());
            assert_eq!(route_report(&mut stick, &mut router, 1, &report(24000, -24000, held)), [Output::KeyDown(key)]);
            assert_eq!(route_report(&mut stick, &mut router, 1, &report(0, 0, false)), [Output::KeyUp(key)]);
        }
    }

    #[test]
    fn a_diagonal_needs_a_real_sector_and_does_not_repeat_after_profile_change() {
        let mut stick = Stick::default();
        let profile = Profile {
            name: "Test".into(),
            layers: vec![Layer::new("base", "Base").bind("pad", "stick:up_right", Action::keys(&[Key::E]))],
        };
        assert!(needed(&profile));
        let mut router = Router::new(profile.clone(), []);
        assert!(route_report(&mut stick, &mut router, 0, &[11, 0xfb, 0x7f, 0xff, 0]).is_empty());
        assert!(route_report(&mut stick, &mut router, 1, &report(0, -24000, false)).is_empty());
        assert!(route_report(&mut stick, &mut router, 2, &[]).is_empty());
        let diagonal = report(24000, -24000, false);
        assert_eq!(route_report(&mut stick, &mut router, 1, &diagonal), [Output::KeyDown(Key::E)]);
        assert_eq!(router.set_profile(None, profile), [(Output::KeyUp(Key::E), 0)]);
        assert!(route_report(&mut stick, &mut router, 1, &diagonal).is_empty());
        assert!(route_report(&mut stick, &mut router, 1, &report(0, 0, false)).is_empty());
        stick.tuning.cardinal_only = true;
        assert!(route_report(&mut stick, &mut router, 1, &diagonal).is_empty());
        assert!(route_report(&mut stick, &mut router, 2, &[]).is_empty());
    }

    #[test]
    fn left_thumb_ignores_emulated_right_axes_button_and_triggers() {
        let mut stick = Stick {
            settings: StickSettings { side: Some(StickSide::Left), ..Default::default() },
            ..Default::default()
        };
        let mut usb = [0u8; 20];
        usb[1] = 0x14;
        usb[2] = 0x80;
        usb[4..6].fill(0xff);
        usb[12..14].copy_from_slice(&i16::MIN.to_le_bytes());
        assert!(stick.update(1, &usb).is_empty());
        // Profile 4, pure analog, left, default. Physical up peaked at +28350.
        usb[6..8].copy_from_slice(&28350i16.to_le_bytes());
        usb[2] |= 0x40;
        let up = Signal::Stick(Cardinal::Up);
        assert_eq!(stick.update(1, &usb), [(up, true), (Signal::StickClick, true)]);
        assert!(stick.update(1, &usb).is_empty());
        usb[6..8].fill(0);
        usb[2] = 0x80;
        assert_eq!(stick.update(1, &usb), [(up, false), (Signal::StickClick, false)]);
        assert!(stick.release().is_empty());
        stick.settings.side = Some(StickSide::Right);
        assert_eq!(stick.update(1, &usb), [(Signal::Stick(Cardinal::Right), true), (Signal::StickClick, true)]);
        assert_eq!(stick.release().len(), 2);
    }

    #[test]
    fn single_direction_ignores_late_motion_until_both_sources_center() {
        let mut stick = Stick::default();
        stick.tuning.cardinal_only = true;
        let up = Signal::Stick(Cardinal::Up);
        let right = Signal::Stick(Cardinal::Right);
        let mut usb = [0u8; 20];
        usb[1] = 0x14;
        usb[12..14].copy_from_slice(&i16::MIN.to_le_bytes());
        let hid = [11, 0xfb, 0x7f, 0xff, 0];
        let mut center = [0; 20];
        center[1] = 0x14;
        assert_eq!(stick.update(0, &hid), [(up, true)]);
        assert!(stick.update(1, &usb).is_empty());
        assert_eq!(stick.update(0, &[11, 0]), [(up, false)]);
        assert!(stick.update(1, &usb).is_empty());
        assert!(stick.update(1, &center).is_empty());

        assert_eq!(stick.update(1, &usb), [(right, true)]);
        assert!(stick.update(0, &hid).is_empty());
        assert_eq!(stick.update(1, &center), [(right, false)]);
        assert!(stick.update(0, &hid).is_empty());
        assert!(stick.update(0, &[11, 0]).is_empty());
        assert_eq!(stick.update(0, &hid), [(up, true)]);
        assert_eq!(stick.release(), [(up, false)]);
    }

    #[test]
    fn stick_tuning_waits_for_neutral_and_keeps_click_independent() {
        use crate::config::StickTurn;
        let mut stick = Stick::default();
        let mut usb = [0u8; 20];
        usb[1] = 0x14;
        let up = Signal::Stick(Cardinal::Up);
        let left = Signal::Stick(Cardinal::Left);
        let hid = [11, 0xfb, 0x7f, 0xff, 0];
        assert_eq!(stick.update(0, &hid), [(up, true)]);
        stick.tuning = StickTuning { turn: StickTurn::Left, deadzone: 50, cardinal_only: true, ..Default::default() };
        usb[10..12].copy_from_slice(&i16::MAX.to_le_bytes());
        assert!(stick.update(1, &usb).is_empty());
        assert!(stick.update(0, &[11, 0]).is_empty());
        assert_eq!(stick.update(1, &[]), [(up, false)]);
        usb[10..12].copy_from_slice(&13000i16.to_le_bytes());
        usb[2] = 0x80;
        assert_eq!(stick.update(1, &usb), [(Signal::StickClick, true)]);
        assert_eq!(stick.update(0, &hid), [(left, true)]);
        assert_eq!(stick.update(0, &[11, 0]), [(left, false)]);
        usb[10..12].copy_from_slice(&25000i16.to_le_bytes());
        usb[12..14].copy_from_slice(&20000i16.to_le_bytes());
        assert_eq!(stick.update(1, &usb), [(left, true)]);
        assert_eq!(stick.release(), [(left, false), (Signal::StickClick, false)]);
        stick.tuning.turn = StickTurn::Right;
        assert_eq!(stick.update(0, &hid), [(Signal::Stick(Cardinal::Right), true)]);
        stick.release();
        stick.tuning.turn = StickTurn::Half;
        assert_eq!(stick.update(0, &hid), [(Signal::Stick(Cardinal::Down), true)]);
    }

    #[test]
    fn analog_axes_reach_the_monitor_and_bindings_without_a_second_turn() {
        use crate::config::StickTurn;
        use Cardinal::*;
        use neuron_devices::razer::tartarus::Orientation;
        let max = i16::MAX;
        // A physical push toward the cable, then toward the right edge.
        for (orientation, pushes) in [
            (Orientation::Default, [(0, max, Up, (0, 100)), (max, 0, Right, (100, 0))]),
            (Orientation::Rotated, [(-max, 0, Left, (-100, 0)), (0, max, Up, (0, 100))]),
        ] {
            for (side, offset) in [(StickSide::Left, 6), (StickSide::Right, 10)] {
                let settings = StickSettings {
                    mode: Some(StickMode::Analog),
                    orientation: Some(orientation),
                    side: Some(side),
                    ..Default::default()
                };
                let mut stick = Stick { settings, ..Default::default() };
                let monitor = Mutex::new(Monitor::default());
                for (x, y, expected, axes) in pushes {
                    let mut usb = report(0, 0, false);
                    usb[offset..offset + 2].copy_from_slice(&x.to_le_bytes());
                    usb[offset + 2..offset + 4].copy_from_slice(&y.to_le_bytes());
                    let before = stick.monitored_read(42, 1, &usb, &monitor).unwrap();
                    assert_eq!(stick.changes(before, |_, _| false), [(Signal::Stick(expected), true)]);
                    let sample = monitor.lock().unwrap().held[&42];
                    assert_eq!(sample.xinput_axes, axes);
                    assert_eq!(sample.direction, sample.xinput);
                    assert_eq!(stick.update(1, &report(0, 0, false)), [(Signal::Stick(expected), false)]);
                }
            }
        }
        let mut stick = Stick::default();
        stick.settings.mode = Some(StickMode::Analog);
        stick.settings.orientation = Some(Orientation::Default);
        let hid_up = [11, 0xfc, 0x7f, 0xff, 0];
        assert_eq!(stick.update(0, &hid_up), [(Signal::Stick(Up), true)]);
        stick.tuning.turn = StickTurn::Right;
        assert!(stick.update(1, &report(0, max, false)).is_empty());
        assert!(stick.update(0, &[11, 0]).is_empty());
        assert_eq!(stick.update(1, &report(0, 0, false)), [(Signal::Stick(Up), false)]);
        assert_eq!(stick.update(0, &hid_up), [(Signal::Stick(Right), true)]);
    }

    #[test]
    fn pure_analog_needs_no_orientation_read_for_calibration() {
        let mut stick = Stick::default();
        let x = report(i16::MAX, 0, false);
        let right = Signal::Stick(Cardinal::Right);
        stick.settings.mode = Some(StickMode::Analog);
        assert_eq!(stick.update(1, &x), [(right, true)]);
        assert_eq!(stick.update(1, &report(0, 0, false)), [(right, false)]);
    }

    #[test]
    fn changing_modes_releases_only_the_previous_gesture_without_a_new_report() {
        let mut stick = Stick::default();
        let monitor = Mutex::new(Monitor::default());
        let analog = StickSettings { mode: Some(StickMode::Analog), ..Default::default() };
        let eight = StickSettings { mode: Some(StickMode::EightWay), ..Default::default() };
        let four = StickSettings { mode: Some(StickMode::FourWay), ..Default::default() };
        let defaults = StickTuning::default();
        stick.configure(42, (analog, defaults), &monitor);
        let hid_up = [11, 0xfc, 0x7f, 0xff, 0];
        let up = Signal::Stick(Cardinal::Up);
        assert_eq!(stick.update(0, &hid_up), [(up, true)]);
        assert!(stick.configure(42, (analog, defaults), &monitor).is_none());
        let before = stick.configure(42, (eight, defaults), &monitor).unwrap();
        assert_eq!(stick.changes(before, |_, _| false), [(up, false)]);
        assert!(stick.update(0, &hid_up).is_empty());
        let mut usb = report(0, 0, false);
        usb[2] = 9;
        let before = stick.read(1, &usb).unwrap();
        let diagonal = Signal::StickDiagonal(Diagonal::UpRight);
        assert_eq!(stick.changes(before, |_, _| true), [(diagonal, true)]);
        let before = stick.configure(42, (four, defaults), &monitor).unwrap();
        assert_eq!(stick.changes(before, |_, _| false), [(diagonal, false)]);
        assert!(stick.release().is_empty());
    }

    #[test]
    fn dpad_uses_only_the_live_modes_directions_and_releases_on_loss() {
        use Cardinal::*;
        let mut stick = Stick::default();
        stick.settings.mode = Some(StickMode::FourWay);
        let mut usb = report(i16::MAX, i16::MAX, false);
        assert!(stick.update(1, &usb).is_empty());
        usb[2] = 1;
        assert_eq!(stick.update(1, &usb), [(Signal::Stick(Up), true)]);
        usb[2] = 8;
        assert_eq!(stick.update(1, &usb), [(Signal::Stick(Up), false), (Signal::Stick(Right), true)]);
        usb[2] = 9;
        assert_eq!(stick.update(1, &usb), [(Signal::Stick(Right), false)]);
        stick.settings.mode = Some(StickMode::EightWay);
        stick.tuning.cardinal_only = true;
        stick.tuning.turn = StickTurn::Half;
        assert_eq!(stick.update(1, &usb), [(Signal::Stick(Up), true), (Signal::Stick(Right), true)]);
        assert!(stick.update(0, &[11, 0]).is_empty());
        assert_eq!(stick.update(1, &[]), [(Signal::Stick(Up), false), (Signal::Stick(Right), false)]);
        for invalid in [3, 12, 15] {
            usb[2] = invalid;
            assert!(stick.update(1, &usb).is_empty());
        }
        usb[2] = 4;
        stick.tuning.dpad_turn = StickTurn::Right;
        assert_eq!(stick.update(1, &usb), [(Signal::Stick(Up), true)]);
        stick.tuning.dpad_turn = StickTurn::None;
        assert!(stick.update(1, &usb).is_empty());
        assert_eq!(stick.release(), [(Signal::Stick(Up), false)]);
        assert!(stick.release().is_empty());
    }

    #[test]
    fn both_xinput_pairs_keep_legacy_calibration_without_a_known_mode() {
        use Cardinal::*;
        // Synthetic reports exercise the mapper independently of firmware orientation.
        for (side, offset) in [(StickSide::Left, 6), (StickSide::Right, 10)] {
            let mut stick =
                Stick { settings: StickSettings { side: Some(side), ..Default::default() }, ..Default::default() };
            for (x, y, expected) in [
                (24000i16, 0i16, vec![Up]),
                (24000, -24000, vec![Up, Right]),
                (0, -24000, vec![Right]),
                (-24000, -24000, vec![Down, Right]),
                (-24000, 0, vec![Down]),
                (-24000, 24000, vec![Down, Left]),
                (0, 24000, vec![Left]),
                (24000, 24000, vec![Up, Left]),
            ] {
                let mut usb = [0u8; 20];
                usb[1] = 0x14;
                let center = usb;
                usb[offset..offset + 2].copy_from_slice(&x.to_le_bytes());
                usb[offset + 2..offset + 4].copy_from_slice(&y.to_le_bytes());
                let edges = |down| expected.iter().map(|&axis| (Signal::Stick(axis), down)).collect::<Vec<_>>();
                assert_eq!(stick.update(1, &usb), edges(true));
                assert_eq!(stick.update(1, &center), edges(false));
            }
        }
    }

    #[test]
    fn changing_sides_releases_the_old_thumb_binding_on_the_next_report() {
        let b = Key::from_name("b").unwrap();
        let device = "razer:TEST";
        let target = DeviceId::from(device);
        let mut router = Router::new(
            Profile {
                name: "Test".into(),
                layers: vec![Layer::new("base", "Base").bind(device, "stick:click", Action::keys(&[b]))],
            },
            [],
        );
        let mut stick = Stick::default();
        let mut usb = [0u8; 20];
        usb[..3].copy_from_slice(&[0, 0x14, 0x40]);
        for (side, expected) in [(StickSide::Left, Output::KeyDown(b)), (StickSide::Right, Output::KeyUp(b))] {
            stick.settings.side = Some(side);
            let changes = stick.update(1, &usb);
            let [(Signal::StickClick, down)] = changes.as_slice() else { panic!() };
            assert_eq!(router.stick(&target, Signal::StickClick, *down).0, Verdict::Replace(vec![(expected, 0)]));
            assert!(stick.update(1, &usb).is_empty());
        }
        assert!(stick.release().is_empty());
        assert!(router.reset().is_empty());
    }

    #[test]
    fn both_channels_agree_on_orientation_without_double_press_or_premature_release() {
        let mut stick = Stick::default();
        let up = Signal::Stick(Cardinal::Up);
        let right = Signal::Stick(Cardinal::Right);
        let hid = [11, 0xfb, 0x7f, 0xff, 0];
        let mut usb = [0u8; 20];
        usb[1] = 0x14;
        usb[10..12].copy_from_slice(&i16::MAX.to_le_bytes());
        assert_eq!(stick.update(0, &hid), [(up, true)]);
        assert!(stick.update(0, &hid).is_empty());
        assert!(stick.update(1, &usb).is_empty());
        assert!(stick.update(0, &[11, 0]).is_empty());
        usb[12..14].copy_from_slice(&i16::MIN.to_le_bytes());
        usb[2] = 0x80;
        assert_eq!(stick.update(1, &usb), [(right, true), (Signal::StickClick, true)]);
        assert!(stick.update(1, &usb[..6]).is_empty());
        assert_eq!(stick.release(), [(up, false), (right, false), (Signal::StickClick, false)]);
        assert!(stick.release().is_empty());
        assert_eq!(stick.update(0, &[11, 0xfc, 0x80, 0, 0]), [(right, true)]);
        assert_eq!(stick.update(0, &[11, 0]), [(right, false)]);
    }

    #[test]
    fn xinput_click_routes_while_only_hid_reports_motion() {
        let b = Key::from_name("b").unwrap();
        let device = "razer:TEST";
        let target = DeviceId::from(device);
        let profile = Profile {
            name: "Test".into(),
            layers: vec![Layer::new("base", "Base").bind(device, "stick:click", Action::keys(&[b]))],
        };
        assert!(needed(&profile));
        let mut router = Router::new(profile, []);
        let mut stick = Stick::default();
        let up = Signal::Stick(Cardinal::Up);
        let hid = [11, 0xfb, 0x7f, 0xff, 0];
        // Tartarus V2 Pro: right thumb button, both XInput sticks centered.
        let mut usb = [0u8; 20];
        usb[1] = 0x14;
        assert_eq!(stick.update(0, &hid), [(up, true)]);
        for (mask, down, output) in [(0x80, true, Output::KeyDown(b)), (0, false, Output::KeyUp(b))] {
            usb[2] = mask;
            let changes = stick.update(1, &usb);
            assert_eq!(changes, [(Signal::StickClick, down)]);
            let (signal, pressed) = changes[0];
            assert_eq!(router.stick(&target, signal, pressed).0, Verdict::Replace(vec![(output, 0)]));
            assert!(stick.update(0, &hid).is_empty());
            assert!(stick.update(1, &usb).is_empty());
        }
        assert_eq!(stick.update(0, &[11, 0]), [(up, false)]);
        assert!(router.reset().is_empty());
    }

    #[test]
    fn failed_xinput_read_releases_only_that_channel_and_accepts_reconnection() {
        let mut stick = Stick::default();
        let up = Signal::Stick(Cardinal::Up);
        let mut usb = [0u8; 20];
        usb[1] = 0x14;
        usb[2] = 0x80;
        usb[10..12].copy_from_slice(&i16::MAX.to_le_bytes());
        assert_eq!(stick.update(0, &[11, 0xfb, 0x7f, 0xff, 0]), [(up, true)]);
        assert_eq!(stick.update(1, &usb), [(Signal::StickClick, true)]);
        assert_eq!(stick.update(1, &[]), [(Signal::StickClick, false)]);
        assert!(stick.update(1, &[]).is_empty());
        assert_eq!(stick.update(1, &usb), [(Signal::StickClick, true)]);
        assert_eq!(stick.release(), [(up, false), (Signal::StickClick, false)]);
    }

    #[test]
    fn stick_uses_the_same_bindings_and_releases_on_profile_change() {
        let device = "razer:TEST";
        let target = DeviceId::from(device);
        let empty = Profile { name: "Empty".into(), layers: vec![Layer::new("base", "Base")] };
        assert!(!needed(&empty));
        let profile = Profile {
            name: "Test".into(),
            layers: vec![Layer::new("base", "Base").bind(device, "stick:up", Action::keys(&[Key::W]))],
        };
        assert!(needed(&profile));
        let mut router = Router::new(profile, []);
        let up = Signal::Stick(Cardinal::Up);
        assert_eq!(router.stick(&target, up, true).0, Verdict::Replace(vec![(Output::KeyDown(Key::W), 0)]));
        assert_eq!(router.set_profile(None, empty), vec![(Output::KeyUp(Key::W), 0)]);
        assert!(router.reset().is_empty());
    }
}
