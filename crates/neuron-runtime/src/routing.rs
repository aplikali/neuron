//! Keeps input routing in line with the configuration folder and the menu bar: which profile is
//! active, whether Neuron is paused, and whether macOS lets Neuron see input at all.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::{Duration, Instant};

use neuron_core::{
    Action, DeviceId, DeviceModel, InputId, Layer, LayerId, LayerMode, Output, Profile, ScriptRunner, Sends, Shortcuts,
    Signal,
};
use neuron_io::config::{
    AppProfile, Config, ProfileId, Profiles, Settings, StickTuning, Switching, UnreadableSettings,
};
use neuron_io::input::{
    Hooks, InputError, InputService, Observer, Requests, accessibility_granted, input_monitoring_granted,
    restore_caps_lock,
};
use neuron_io::{DeviceService, DeviceStatus, OnboardStatus};
use neuron_script::Scripts;
use serde::Serialize;

use crate::{ordered_profiles, unit_models};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Active,
    Paused,
    /// A failed trial, missing permission or interrupted event tap. Never persisted.
    Interrupted,
    /// macOS does not let Neuron see input yet (Accessibility permission).
    NeedsAccess,
    Failed(String),
}

/// What the menu bar shows.
pub struct Snapshot {
    pub status: Status,
    pub paused: bool,
    pub active: Option<ProfileId>,
    /// Profiles by name: (id, name).
    pub profiles: Vec<(ProfileId, String)>,
    /// Profile files that could not be read.
    pub broken: Vec<ProfileId>,
    /// `shortcuts.json` could not be read, so no shortcut applies.
    pub shortcuts_broken: bool,
    /// `settings.json` could not be read at launch, so Neuron started paused, without the settings.
    pub settings_broken: bool,
    /// The layers of the active profile, from bottom to top.
    pub layers: Vec<LayerInfo>,
    /// The layer in effect, while routing runs.
    pub current_layer: Option<LayerId>,
    /// The current layer was selected manually.
    pub manual_layer: bool,
}

/// What an input tells the app.
pub enum InputEvent {
    /// The layer in effect changed.
    LayerChanged,
    /// A `profile` action asks for this profile.
    Profile(ProfileId),
    /// A device whose buttons Neuron reads was used: it may use another profile now, chosen on the
    /// device itself, which says nothing of it. At most every `USED_PAUSE` per device, or every
    /// `UNEXPECTED_PAUSE` when it sent a signal none of its inputs sends, as Neuron knows them.
    Used(DeviceId),
    /// Neuron sees the events of the device at this address for the first time (`units::address`):
    /// it was just connected, or Neuron just started. It may be another unit than the one last met
    /// there.
    Appeared(DeviceId),
}

/// How often a device in use is checked for another profile in use (`InputEvent::Used`).
const USED_PAUSE: Duration = Duration::from_secs(5);
/// How often when it sends signals none of its inputs sends, as after such a switch.
const UNEXPECTED_PAUSE: Duration = Duration::from_secs(1);

/// What a device's buttons send in the profile it uses, as last read.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Setting {
    active: u8,
    sends: BTreeMap<InputId, Sends>,
    /// When the read that gave it started.
    read_from: Instant,
}

impl Setting {
    /// What a read that started at `read_from` found, `onboard`, given what Neuron knew: a button
    /// the device did not answer about keeps what it sent in the same profile. None when the read
    /// started before the one Neuron knows.
    fn read(known: Option<&Setting>, onboard: &OnboardStatus, read_from: Instant) -> Option<Setting> {
        if known.is_some_and(|known| known.read_from > read_from) {
            return None;
        }
        let mut sends = onboard.sends();
        if let Some(known) = known.filter(|known| known.active == onboard.active) {
            for (input, sent) in &known.sends {
                sends.entry(input.clone()).or_insert_with(|| sent.clone());
            }
        }
        Some(Setting { active: onboard.active, sends, read_from })
    }
}

/// A layer and the inputs that engage it.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LayerInfo {
    pub id: String,
    pub name: String,
    pub engaged_by: Vec<Engager>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Engager {
    pub mode: LayerMode,
    /// The device's name, or its id without a model.
    pub device: String,
    /// The input's label, or its id without a model.
    pub input: String,
}

/// Each layer of `profile`, with the inputs whose layer actions engage it.
fn layers_of(profile: &Profile, models: &[(DeviceId, DeviceModel)]) -> Vec<LayerInfo> {
    let models: BTreeMap<&DeviceId, &DeviceModel> = models.iter().map(|(id, model)| (id, model)).collect();
    let bindings: Vec<_> = (profile.layers.iter())
        .flat_map(|layer| layer.devices.iter())
        .flat_map(|(device, inputs)| inputs.iter().map(move |(input, action)| (device, input, action)))
        .collect();
    (profile.layers.iter())
        .map(|layer| {
            let engaged_by = (bindings.iter())
                .filter_map(|(device, input, action)| match action {
                    Action::Layer { mode, layer: target } if target == &layer.id => {
                        let model = models.get(device).copied();
                        Some(Engager {
                            mode: *mode,
                            device: model.map_or_else(|| device.to_string(), |m| m.name.clone()),
                            input: (model.and_then(|m| m.input(input)))
                                .map_or_else(|| input.to_string(), |i| i.label.clone()),
                        })
                    }
                    _ => None,
                })
                .collect();
            LayerInfo { id: layer.id.to_string(), name: layer.name.clone(), engaged_by }
        })
        .collect()
}

impl Snapshot {
    pub fn active_name(&self) -> Option<&str> {
        let active = self.active.as_ref()?;
        self.profiles.iter().find(|(id, _)| id == active).map(|(_, name)| name.as_str())
    }
}

/// What `Routing::learn` changed.
#[derive(Default)]
pub struct Learned {
    /// The devices as the app shows them: it reads them again.
    pub shown: bool,
    /// Each connection whose configuration went to the unit on it, with that unit.
    pub renamed: Vec<(String, String)>,
}

pub struct Routing {
    config: Config,
    state: Mutex<State>,
}

struct State {
    profiles: Profiles,
    shortcuts: Result<Shortcuts, String>,
    settings: Settings,
    /// Why Neuron did not launch with the user's settings, until it quits.
    unreadable_settings: Option<UnreadableSettings>,
    frontmost: Option<String>,
    manual_override: bool,
    service: Option<InputService>,
    /// `Config::caps_lock_file`.
    caps_lock_file: PathBuf,
    scripts: Arc<Scripts>,
    status: Status,
    require_monitoring: bool,
    /// Told what inputs ask of the app (`InputEvent`).
    events: mpsc::Sender<InputEvent>,
    // A rendezvous channel prevents queued writes when the user holds or repeats a key.
    tartarus: Option<mpsc::SyncSender<crate::tartarus::Request>>,
    /// Where `device` actions go.
    devices: DeviceService,
    /// The device models shipped with Neuron, by connection.
    models: Vec<(DeviceId, DeviceModel)>,
    /// The devices whose buttons Neuron reads, as events name them: the observer of routing tells
    /// the app when they are used.
    read: Arc<Mutex<BTreeSet<DeviceId>>>,
    /// What each device's buttons send, where the device keeps its own settings (`Routing::learn`).
    settings_of: BTreeMap<DeviceId, Setting>,
    /// The editor is recording a combination: shortcuts let every key through.
    shortcuts_suspended: bool,
}

impl State {
    fn check_device_id(&self, device: &str) -> Result<(), String> {
        // A receiver may have acquired a serial since the editor opened.
        if device.contains('@') || self.settings.units.on(device, None).is_some() {
            return Err("L’identité de l’appareil a changé. Actualise la liste et réessaie.".into());
        }
        Ok(())
    }

    fn paused(&self) -> bool {
        self.settings.paused || self.status == Status::Interrupted
    }

    /// Falls back to the first profile by name when the active one is unset or gone. Returns
    /// whether the active profile changed, so that it can be saved: the next launch must not pick
    /// another one.
    fn fix_active(&mut self) -> bool {
        let valid = self.settings.active_profile.as_ref().is_some_and(|id| self.profiles.valid.contains_key(id));
        if valid {
            return false;
        }
        let first = self.profiles.ids_by_name().first().map(|id| (*id).clone());
        let changed = first != self.settings.active_profile;
        self.settings.active_profile = first;
        changed
    }

    fn active_id(&self) -> Option<&ProfileId> {
        if !self.paused()
            && !self.manual_override
            && let Some(link) = self.frontmost.as_ref().and_then(|id| self.settings.applications.get(id))
            && self.profiles.valid.contains_key(&link.profile)
        {
            return Some(&link.profile);
        }
        self.settings.active_profile.as_ref()
    }

    fn active_profile(&self) -> Option<(ProfileId, Profile)> {
        let id = self.active_id()?;
        self.profiles.valid.get(id).map(|profile| (id.clone(), profile.clone()))
    }

    /// The device models, by connection and by each unit Neuron has met: the model of the
    /// connection it was last seen on.
    fn unit_models(&self) -> Vec<(DeviceId, DeviceModel)> {
        unit_models(&self.models, &self.settings.units)
    }

    /// The device models as the devices are set now (`DeviceModel::as_set`), which routing tells
    /// the inputs by.
    fn models_as_set(&self) -> Vec<(DeviceId, DeviceModel)> {
        (self.unit_models().into_iter())
            .map(|(id, model)| match self.settings_of.get(&id) {
                Some(setting) => (id, model.as_set(&setting.sends)),
                None => (id, model),
            })
            .collect()
    }

    /// The unit at each address and on each connection, which events name (`Units::by_address`).
    fn units(&self) -> BTreeMap<DeviceId, DeviceId> {
        (self.settings.units.by_address().into_iter())
            .map(|(address, unit)| (DeviceId::new(address), DeviceId::new(unit)))
            .collect()
    }

    /// Tells routing the units Neuron has met: events name them, and the devices whose buttons
    /// Neuron reads include them.
    fn apply_units(&mut self) {
        *self.read.lock().unwrap_or_else(PoisonError::into_inner) = (self.unit_models().into_iter())
            .filter(|(_, model)| model.inputs.iter().any(|input| input.button.is_some()))
            .map(|(id, _)| id)
            .collect();
        if let Some(service) = &self.service {
            service.set_units(self.units());
            service.set_models(self.models_as_set());
        }
    }

    /// Gives what the configuration says of the device `from`, a connection, to `to`, the unit read
    /// on it (`units`): its bindings, its `device` actions and shortcuts, and its settings, where the
    /// unit has none yet. Returns whether anything changed. Profiles and shortcuts apply at once.
    /// Each file changes once saved, and only if it did not change since Neuron read it: else the
    /// next scan tries again, after the user reloads it.
    fn rename_device(&mut self, config: &Config, from: &str, to: &str) -> bool {
        let (from, to) = (DeviceId::from(from), DeviceId::from(to));
        let mut changed = false;
        let mut settings = self.settings.clone();
        if settings.rename_device(&from.0, &to.0) {
            match config.save_settings(&settings) {
                Ok(()) => {
                    self.settings = settings;
                    changed = true;
                }
                Err(e) => eprintln!("[config] settings: {e}"),
            }
        }
        for (id, profile) in &mut self.profiles.valid {
            let mut renamed = profile.clone();
            if !renamed.rename_device(&from, &to) || config.load_profile(id).as_ref() != Ok(profile) {
                continue;
            }
            match config.save_profile(id, &renamed) {
                Ok(()) => {
                    *profile = renamed;
                    changed = true;
                }
                Err(e) => eprintln!("[config] profile {id}: {e}"),
            }
        }
        if let Ok(shortcuts) = &self.shortcuts {
            let mut renamed = shortcuts.clone();
            if renamed.rename_device(&from, &to) && config.load_shortcuts().as_ref() == Ok(shortcuts) {
                match config.save_shortcuts(&renamed) {
                    Ok(()) => {
                        self.shortcuts = Ok(renamed);
                        changed = true;
                    }
                    Err(e) => eprintln!("[config] shortcuts: {e}"),
                }
            }
        }
        if changed && let Some(service) = &self.service {
            service.set_shortcuts(self.shortcuts());
            if let Some((id, profile)) = self.active_profile() {
                service.set_profile(id, profile);
            }
        }
        changed
    }

    /// The shortcuts routing applies: none while the editor records a combination.
    fn shortcuts(&self) -> Shortcuts {
        if self.shortcuts_suspended {
            return Shortcuts::default();
        }
        self.shortcuts.clone().unwrap_or_default()
    }
}

impl Routing {
    /// Reads the configuration folder. On first launch it gets one empty profile, so every device
    /// keeps working as usual until a profile says otherwise.
    /// `events` is told what inputs ask of the app (`InputEvent`).
    pub fn new(
        dir: PathBuf,
        scripts: Arc<Scripts>,
        events: mpsc::Sender<InputEvent>,
        devices: DeviceService,
    ) -> Routing {
        let config = Config::new(dir);
        let loaded = config.load_profiles();
        let first_launch = matches!(&loaded, Ok(profiles) if profiles.valid.is_empty() && profiles.errors.is_empty());
        // A folder that cannot be read gives no profile, which the menu reports.
        let mut profiles = loaded.unwrap_or_default();
        let models = neuron_devices::models::builtin();
        if first_launch {
            let default = Profile { name: "Par défaut".into(), layers: vec![Layer::new("base", "Base")] };
            let _ = config.save_profile("default", &default);
            profiles.valid.insert("default".into(), default);
        }
        if let Err(e) = config.adopt_neuron_profiles() {
            eprintln!("[config] Neuron's old profiles on the mice: {e}");
        }
        let (settings, unreadable_settings) = config.open_settings();
        if let Some(UnreadableSettings { kept, message }) = &unreadable_settings {
            eprintln!("[config] settings: {message}, kept as {kept}");
        }
        // Here rather than when routing starts: Neuron may launch paused.
        restore_caps_lock(config.caps_lock_file());
        devices.set_units(settings.units.clone());
        let shortcuts = config.load_shortcuts();
        let mut state = State {
            profiles,
            shortcuts,
            settings,
            unreadable_settings,
            frontmost: None,
            manual_override: false,
            service: None,
            caps_lock_file: config.caps_lock_file(),
            scripts,
            status: Status::Paused,
            require_monitoring: false,
            events,
            tartarus: None,
            devices,
            models,
            read: Arc::default(),
            settings_of: BTreeMap::new(),
            shortcuts_suspended: false,
        };
        state.apply_units();
        // Without a file, the next launch would not be paused.
        if state.fix_active() || state.unreadable_settings.is_some() {
            let _ = config.save_settings(&state.settings);
        }
        if state.settings.paused {
            state.scripts.unload();
        }
        Routing { config, state: Mutex::new(state) }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn set_tartarus_handler(&self, tx: mpsc::SyncSender<crate::tartarus::Request>) {
        self.state().tartarus = Some(tx);
    }

    pub(crate) fn remote_tartarus(&self, id: String, action: neuron_core::TartarusAction) -> Result<(), String> {
        // Drop the routing lock before waiting. A local stick command needs it to save settings.
        let tx = self.state().tartarus.clone().ok_or("Commandes du Tartarus indisponibles.")?;
        let (reply, result) = mpsc::channel();
        tx.try_send(crate::tartarus::Request { id, action, reply: Some(reply) })
            .map_err(|_| "Une commande du Tartarus est déjà en cours ou le service est arrêté.")?;
        result.recv().map_err(|_| "Lecture interrompue. Vérifie le pavé avant de réessayer.")?
    }

    pub fn config_dir(&self) -> PathBuf {
        self.config.dir().to_path_buf()
    }

    /// Starts routing unless paused or already running. With `prompt`, macOS shows its
    /// Accessibility dialog when the permission is missing.
    pub fn start(&self, prompt: bool) {
        let mut state = self.state();
        Self::start_locked(&mut state, prompt);
    }

    /// The desktop app uses both an event tap and IOHIDDeviceOpen. Keep checking
    /// both permissions on every later resume, including remote commands.
    pub(crate) fn start_desktop(&self) {
        let mut state = self.state();
        state.require_monitoring = true;
        Self::start_locked(&mut state, false);
    }

    fn start_locked(state: &mut State, prompt: bool) {
        if state.status == Status::Interrupted {
            return;
        }
        if state.settings.paused {
            state.status = Status::Paused;
            return;
        }
        if state.service.is_some() {
            return;
        }
        let Some((id, profile)) = state.active_profile() else {
            state.status = Status::Failed("aucun profil lisible".into());
            return;
        };
        // Unit tests can exercise pause/resume without requesting input access or installing a tap.
        if cfg!(test) {
            return;
        }
        if state.require_monitoring && (!input_monitoring_granted() || !accessibility_granted(false)) {
            Self::pause_for_safety(state);
            return;
        }
        if !prompt && !state.require_monitoring && !accessibility_granted(false) {
            state.status = Status::NeedsAccess;
            return;
        }
        let scripts: Arc<dyn ScriptRunner> = state.scripts.clone();
        let models = state.models_as_set();
        // The devices whose buttons Neuron reads: they may use another profile, chosen on the device
        // since, all the more when they send a signal none of their inputs sends. A modifier may be
        // part of a combination.
        let told: Mutex<HashMap<DeviceId, Instant>> = Mutex::default();
        let read = state.read.clone();
        // The observer runs on the input thread, in the middle of an event, and so do the requests,
        // unless a profile switch or routing stopping releases something: what they ask for is
        // done elsewhere. Device commands go straight to the device thread, so that the releases of
        // routing stopping are queued before Neuron quits.
        let events = state.events.clone();
        let observer: Observer = Box::new(move |trace| {
            if trace.layer_changed {
                let _ = events.send(InputEvent::LayerChanged);
            }
            if let Some(connection) = &trace.appeared {
                let _ = events.send(InputEvent::Appeared(connection.clone()));
            }
            if let Some(device) = &trace.device
                && trace.pressed
                && read.lock().unwrap_or_else(PoisonError::into_inner).contains(device)
            {
                // Explicit signal bindings are expected even when no button owns the signal.
                let unexpected = trace.outputs.is_none()
                    && trace.input == InputId::from(trace.signal)
                    && !matches!(trace.signal, Signal::Key(key) if key.is_modifier());
                let pause = if unexpected { UNEXPECTED_PAUSE } else { USED_PAUSE };
                let mut told = told.lock().unwrap_or_else(PoisonError::into_inner);
                if told.get(device).is_none_or(|at| at.elapsed() >= pause) {
                    told.insert(device.clone(), Instant::now());
                    let _ = events.send(InputEvent::Used(device.clone()));
                }
            }
        });
        let (events, devices) = (state.events.clone(), state.devices.clone());
        let tartarus = state.tartarus.clone();
        let requests: Requests = Box::new(move |output| match output {
            Output::Device { device, command: neuron_core::DeviceCommand::Tartarus { action } } => {
                if let Some(tx) = &tartarus {
                    let _ =
                        tx.try_send(crate::tartarus::Request { id: device.0.clone(), action: *action, reply: None });
                }
            }
            Output::Profile(id) => {
                let _ = events.send(InputEvent::Profile(id.clone()));
            }
            Output::Device { device, command } => devices.command(&device.0, *command, false),
            Output::DeviceRelease { device, command } => devices.command(&device.0, *command, true),
            _ => {}
        });
        let service = InputService::start(
            (id, profile),
            state.devices.stick_inputs(&state.settings),
            state.shortcuts(),
            models,
            state.caps_lock_file.clone(),
            Hooks { scripts: Some(scripts), observer: Some(observer), requests: Some(requests) },
        );
        match service {
            Ok(service) => {
                // Events name the units Neuron has met.
                service.set_units(state.units());
                state.service = Some(service);
                state.status = Status::Active;
            }
            Err(InputError::AccessibilityDenied) if state.require_monitoring => Self::pause_for_safety(state),
            Err(InputError::AccessibilityDenied) => state.status = Status::NeedsAccess,
            Err(e) => state.status = Status::Failed(e.to_string()),
        }
    }

    /// Stop interception without writing the user’s settings on a timeout.
    pub fn safety_pause(&self) {
        Self::pause_for_safety(&mut self.state());
    }

    fn pause_for_safety(state: &mut State) {
        state.service = None;
        state.status = Status::Interrupted;
        state.scripts.unload();
    }

    /// Follows the Accessibility permission while Neuron runs: starts routing once it is granted,
    /// and stops it, saying so, when it is taken away. Returns whether anything changed.
    pub fn check_access(&self) -> bool {
        let mut state = self.state();
        if let Some(service) = &state.service {
            if service.interrupted()
                || (state.require_monitoring && (!input_monitoring_granted() || !accessibility_granted(false)))
            {
                Self::pause_for_safety(&mut state);
                return true;
            }
            if state.require_monitoring {
                return false;
            }
        }
        match state.status {
            Status::NeedsAccess if accessibility_granted(false) => {
                Self::start_locked(&mut state, false);
                true
            }
            Status::Active if !accessibility_granted(false) => {
                state.service = None;
                state.status = Status::NeedsAccess;
                true
            }
            _ => false,
        }
    }

    pub(crate) fn active_id(&self) -> Option<ProfileId> {
        self.state().active_id().cloned()
    }

    pub fn applications(&self) -> BTreeMap<String, AppProfile> {
        self.state().settings.applications.clone()
    }

    pub fn save_applications(
        &self,
        expected: &BTreeMap<String, AppProfile>,
        links: BTreeMap<String, AppProfile>,
    ) -> Result<(), String> {
        let mut state = self.state();
        if &state.settings.applications != expected {
            return Err("Les associations ont changé. Rouvre la liste des applications.".into());
        }
        if self.config.load_settings() != state.settings {
            return Err("Les réglages ont changé sur le disque. Relance Neuron pour les relire.".into());
        }
        let profiles = self.config.load_profiles().map_err(|e| e.to_string())?;
        for (bundle, link) in &links {
            if expected.get(bundle) != Some(link)
                && (!state.profiles.valid.contains_key(&link.profile) || !profiles.valid.contains_key(&link.profile))
            {
                return Err("Le profil n’est plus disponible. Actualise les profils.".into());
            }
        }
        let previous = state.active_id().cloned();
        let mut settings = state.settings.clone();
        settings.applications = links;
        self.config.save_settings(&settings).map_err(|e| e.to_string())?;
        state.settings = settings;
        Self::apply_selection(&state, previous);
        Ok(())
    }

    /// Focus is ephemeral. Repeated notifications must not undo an explicit selection.
    pub fn set_frontmost(&self, bundle: Option<String>) -> bool {
        let mut state = self.state();
        if state.frontmost == bundle {
            return false;
        }
        let previous = state.active_id().cloned();
        state.frontmost = bundle;
        state.manual_override = false;
        Self::apply_selection(&state, previous)
    }

    fn apply_selection(state: &State, previous: Option<ProfileId>) -> bool {
        if state.active_id() == previous.as_ref() {
            return false;
        }
        if let Some(service) = &state.service
            && let Some((id, profile)) = state.active_profile()
        {
            service.set_profile(id, profile);
        }
        // Nothing a script started under the previous profile reaches the next one.
        Self::reload_scripts(state);
        true
    }

    /// Choosing a different profile overrides the app until focus moves. Selecting
    /// the checked item again must not make a temporary profile permanent.
    pub fn select(&self, id: &str) -> bool {
        let mut state = self.state();
        let previous = state.active_id().cloned();
        if previous.as_deref() == Some(id) || !state.profiles.valid.contains_key(id) {
            return false;
        }
        if state.settings.active_profile.as_deref() != Some(id) {
            let mut settings = state.settings.clone();
            settings.active_profile = Some(id.to_string());
            if let Err(e) = self.config.save_settings(&settings) {
                eprintln!("[profile] {e}");
                return false;
            }
            state.settings = settings;
        }
        state.manual_override = true;
        Self::apply_selection(&state, previous)
    }

    /// Only the desktop confirmation flow may restart a safety stop.
    /// Its independent watchdog must be armed before the tap is installed.
    pub fn start_trial(&self) {
        let mut state = self.state();
        state.require_monitoring = true;
        if state.paused() {
            state.status = Status::Paused;
            state.scripts.reload();
        }
        if state.settings.paused {
            state.settings.paused = false;
            let _ = self.config.save_settings(&state.settings);
        }
        Self::start_locked(&mut state, false);
    }

    pub fn toggle_pause(&self) {
        let mut state = self.state();
        if state.status == Status::Interrupted {
            return;
        }
        if state.service.as_ref().is_some_and(|s| s.interrupted()) {
            Self::pause_for_safety(&mut state);
            return;
        }
        state.settings.paused = !state.settings.paused;
        let _ = self.config.save_settings(&state.settings);
        if state.settings.paused {
            // Dropping the service releases what Neuron holds down and removes the tap.
            state.service = None;
            state.status = Status::Paused;
            // Paused, scripts do nothing: no module is loaded and no timer fires.
            state.scripts.unload();
        } else {
            state.scripts.reload();
            Self::start_locked(&mut state, true);
        }
    }

    /// Reads the profiles, the shortcuts and the scripts again, after the user edited a file.
    pub fn reload(&self) {
        let mut state = self.state();
        if !state.paused() {
            state.scripts.reload();
        }
        if let Ok(profiles) = self.config.load_profiles() {
            state.profiles = profiles;
        }
        state.shortcuts = self.config.load_shortcuts();
        if state.fix_active() {
            let _ = self.config.save_settings(&state.settings);
        }
        match (&state.service, state.active_profile()) {
            (Some(service), Some((id, profile))) => {
                service.set_shortcuts(state.shortcuts());
                service.set_profile(id, profile);
            }
            (None, _) => Self::start_locked(&mut state, false),
            (Some(_), None) => {
                state.service = None;
                state.status = Status::Failed("aucun profil lisible".into());
            }
        }
    }

    /// Every readable profile, by name, for the editor.
    pub fn profiles(&self) -> Vec<(ProfileId, Profile)> {
        let state = self.state();
        ordered_profiles(&state.profiles)
    }

    /// Saves an edited profile; the active profile applies at once, unless only its name changed.
    pub fn save_profile(&self, id: &str, profile: Profile) -> Result<(), String> {
        let mut state = self.state();
        if !state.profiles.contains(id) {
            return Err(format!("le profil {id} n’existe plus"));
        }
        if profile.layers.is_empty() {
            return Err("un profil garde au moins son layer de base".into());
        }
        self.config.save_profile(id, &profile).map_err(|e| e.to_string())?;
        Self::install_profile(&mut state, id, profile);
        Ok(())
    }

    fn install_profile(state: &mut State, id: &str, profile: Profile) {
        state.profiles.errors.retain(|error| error.id != id);
        let layers_changed = state.profiles.valid.get(id).is_none_or(|old| old.layers != profile.layers);
        let previous = state.active_id().cloned();
        state.profiles.valid.insert(id.to_string(), profile.clone());
        if previous.as_ref() != state.active_id() {
            Self::apply_selection(state, previous);
        } else if state.active_id().is_some_and(|active| active == id)
            && layers_changed
            && let Some(service) = &state.service
        {
            // Releases what Neuron holds and goes back to the base layer.
            service.set_profile(id.to_string(), profile);
        }
    }

    /// The editor has already persisted the profile. Read only the requested entry into the
    /// live catalogue. A restored file can make a missing application target active
    /// again. Only a change of effective profile reloads scripts here.
    pub fn sync_profile(&self, id: &str, removed: bool) -> Result<(), String> {
        let mut state = self.state();
        // Enumerate the folder so a command can only refer to an actual profile ID.
        let mut present = false;
        let filename = format!("{id}.json");
        for entry in std::fs::read_dir(self.config.profiles_dir()).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            if entry.file_name().to_str() == Some(&filename) {
                present = entry.file_type().map_err(|e| e.to_string())?.is_file();
                break;
            }
        }
        if removed {
            if present
                || state.settings.active_profile.as_deref() == Some(id)
                || state.active_id().is_some_and(|a| a == id)
            {
                return Err("La suppression du profil ne peut pas être confirmée.".into());
            }
            state.profiles.valid.remove(id);
            state.profiles.errors.retain(|error| error.id != id);
        } else {
            if !present {
                return Err("Le profil est introuvable.".into());
            }
            let profile = self.config.load_profile(id)?;
            if profile.layers.is_empty() {
                return Err("Le profil n’a pas de couche de base.".into());
            }
            Self::install_profile(&mut state, id, profile);
        }
        Ok(())
    }

    /// Creates a profile named `name` with only a base layer, and returns its id.
    pub fn create_profile(&self, name: &str) -> Result<ProfileId, String> {
        let mut state = self.state();
        let profile = Profile { name: name.to_string(), layers: vec![Layer::new("base", "Base")] };
        let mut taken: Vec<_> = state.settings.applications.values().map(|link| link.profile.clone()).collect();
        let id = loop {
            let id = state.profiles.new_id(name, &taken);
            match self.config.create_profile(&id, &profile) {
                Ok(()) => break id,
                // A file the folder did not have when it was read, or one differing only by case.
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => taken.push(id),
                Err(e) => return Err(e.to_string()),
            }
        };
        Self::install_profile(&mut state, &id, profile);
        Ok(id)
    }

    /// Deletes a profile, except the last one. When it was active, the first one by name takes
    /// over.
    pub fn delete_profile(&self, id: &str) -> Result<(), String> {
        let mut state = self.state();
        if !state.profiles.valid.contains_key(id) {
            return Err(format!("le profil {id} n’existe plus"));
        }
        if state.settings.applications.values().any(|link| link.profile == id) {
            return Err("Détache les applications de ce profil avant de le supprimer.".into());
        }
        if state.profiles.valid.len() == 1 {
            return Err("le dernier profil ne peut pas être supprimé".into());
        }
        self.config.delete_profile(id).map_err(|e| e.to_string())?;
        state.profiles.valid.remove(id);
        if state.fix_active() {
            let _ = self.config.save_settings(&state.settings);
            if let (Some(service), Some((id, profile))) = (&state.service, state.active_profile()) {
                service.set_profile(id, profile);
            }
            // Paused, scripts stay unloaded.
            if !state.paused() {
                state.scripts.reload();
            }
        }
        Ok(())
    }

    /// The shortcut list, or why `shortcuts.json` could not be read.
    pub fn shortcuts(&self) -> Result<Shortcuts, String> {
        self.state().shortcuts.clone()
    }

    /// Saves the shortcut list, which applies at once. The file is left alone when it changed
    /// since it was read or saved (edited by hand, or no longer readable): reloading the
    /// configuration reads it again.
    pub fn save_shortcuts(&self, shortcuts: Shortcuts) -> Result<(), String> {
        self.write_shortcuts(None, shortcuts)
    }

    /// The editor can outlive a reload or a device identification that updated both the
    /// catalogue and the file. Check its snapshot under the same lock as the write.
    pub fn save_shortcuts_if_current(&self, expected: &Shortcuts, shortcuts: Shortcuts) -> Result<(), String> {
        self.write_shortcuts(Some(expected), shortcuts)
    }

    fn write_shortcuts(&self, expected: Option<&Shortcuts>, shortcuts: Shortcuts) -> Result<(), String> {
        let mut state = self.state();
        if let Err(e) = &state.shortcuts {
            return Err(format!(
                "shortcuts.json ne peut pas être lu ({e}) : corrige-le, puis recharge la configuration"
            ));
        }
        if expected.is_some_and(|old| state.shortcuts.as_ref().ok() != Some(old)) {
            return Err("Les raccourcis ont changé. Ferme et rouvre la liste avant de réessayer.".into());
        }
        if self.config.load_shortcuts() != state.shortcuts {
            return Err("shortcuts.json a changé sur le disque : recharge la configuration pour le relire".into());
        }
        self.config.save_shortcuts(&shortcuts).map_err(|e| e.to_string())?;
        state.shortcuts = Ok(shortcuts);
        if let Some(service) = &state.service {
            service.set_shortcuts(state.shortcuts());
        }
        Ok(())
    }

    /// While the editor records a combination, shortcuts let every key through, so that a
    /// combination already in use can be recorded too.
    pub fn suspend_shortcuts(&self, suspended: bool) {
        let mut state = self.state();
        state.shortcuts_suspended = suspended;
        if let Some(service) = &state.service {
            service.set_shortcuts(state.shortcuts());
        }
    }

    /// The script modules, by name, with their code.
    pub fn scripts(&self) -> Vec<(String, String)> {
        self.config.load_scripts().unwrap_or_default()
    }

    /// Saves a module; modules load again, so its new code applies at once.
    pub fn save_script(&self, name: &str, code: &str) -> Result<(), String> {
        let state = self.state();
        self.config.save_script(name, code).map_err(|e| e.to_string())?;
        Self::reload_scripts(&state);
        Ok(())
    }

    pub fn create_script(&self, name: &str, code: &str) -> Result<(), String> {
        let state = self.state();
        self.config.create_script(name, code).map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => format!("le module {name} existe déjà"),
            std::io::ErrorKind::InvalidInput => {
                "un nom de module commence par une lettre, puis lettres, chiffres ou _".to_string()
            }
            _ => e.to_string(),
        })?;
        Self::reload_scripts(&state);
        Ok(())
    }

    pub fn delete_script(&self, name: &str) -> Result<(), String> {
        let state = self.state();
        self.config.delete_script(name).map_err(|e| e.to_string())?;
        Self::reload_scripts(&state);
        Ok(())
    }

    /// Update or delete the file the editor actually read. Serialize the
    /// comparison with other in-process writes and reload only on success.
    pub fn change_script_if_current(&self, name: &str, expected: &str, code: Option<&str>) -> Result<(), String> {
        let state = self.state();
        let conflict = match self.config.read_script(name) {
            Ok(current) if current == expected => None,
            Ok(_) => Some("a changé sur le disque"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some("a été supprimé du disque"),
            Err(e) => return Err(format!("Lecture de {name}.js impossible · {e}")),
        };
        if let Some(reason) = conflict {
            return Err(format!(
                "{name}.js {reason}. Si tu as des modifications, copie-les puis choisis « Abandonner le brouillon ». Sinon, actualise avec ⌘R."
            ));
        }
        match code {
            Some(code) => self.config.save_script(name, code),
            None => self.config.delete_script(name),
        }
        .map_err(|e| e.to_string())?;
        Self::reload_scripts(&state);
        Ok(())
    }

    /// Paused, modules stay unloaded.
    fn reload_scripts(state: &State) {
        if !state.paused() {
            state.scripts.reload();
        }
    }

    /// Posts what a script produced outside of a call, such as from a timer.
    pub fn post_outputs(&self, outputs: Vec<Output>) {
        if let Some(service) = &self.state().service {
            service.post_outputs(outputs);
        }
    }

    /// Selects `layer` in the active profile as a `move_to` action would.
    /// The base layer goes back to normal.
    pub fn pick_layer(&self, layer: &str) {
        if let Some(service) = &self.state().service {
            service.move_to_layer(&LayerId::from(layer));
        }
    }

    /// What Neuron does with each device's profiles when routing starts and stops, by device id.
    pub fn device_switching(&self) -> BTreeMap<String, Switching> {
        self.state().settings.devices.clone()
    }

    /// Sets what Neuron does with `device`'s profiles when routing starts and stops, from the next
    /// start or stop on.
    /// Kept only once saved.
    pub fn set_device_switching(&self, device: &str, switching: Switching) -> Result<(), String> {
        let mut state = self.state();
        state.check_device_id(device)?;
        let mut settings = state.settings.clone();
        // An older rule stored under a connection must not reappear after reset.
        for (connection, unit) in settings.units.sole() {
            if unit == device {
                settings.devices.remove(connection);
            }
        }
        if switching == Switching::default() {
            settings.devices.remove(device);
        } else {
            settings.devices.insert(device.to_string(), switching);
        }
        self.config.save_settings(&settings).map_err(|e| e.to_string())?;
        state.settings = settings;
        Ok(())
    }

    /// Observe an already routed port. Opening diagnostics must never start routing or claim USB.
    pub fn observe_stick(
        &self,
        address: &str,
        send: impl Fn(neuron_io::input::StickActivity) -> bool + Send + 'static,
    ) -> Result<(), &'static str> {
        let Some(("1532:02eb", Some(location))) = neuron_io::units::split_address(address) else {
            return Err("Port du pavé inconnu. Actualise avec ⌘R.");
        };
        let state = self.state();
        let service = state.service.as_ref().ok_or("Reprends le routage pour observer le stick.")?;
        if !service.observe_stick(location, send) {
            return Err(
                "Vérifie que le profil Neuron actif contient une affectation du stick et que la surveillance de l’entrée est autorisée.",
            );
        }
        Ok(())
    }

    /// Software mapping for a specific onboard slot. Saving never activates that slot.
    pub fn set_stick_tuning(
        &self,
        device: &str,
        slot: u8,
        original: StickTuning,
        tuning: StickTuning,
    ) -> Result<(), String> {
        self.update_stick_tuning(device, slot, |current| (original == current).then_some(tuning))
    }

    pub(crate) fn update_stick_tuning(
        &self,
        device: &str,
        slot: u8,
        update: impl FnOnce(StickTuning) -> Option<StickTuning>,
    ) -> Result<(), String> {
        let mut state = self.state();
        state.check_device_id(device)?;
        let current =
            state.settings.stick_tuning.get(device).and_then(|slots| slots.get(&slot)).copied().unwrap_or_default();
        let tuning = update(current).ok_or("Le réglage du stick a changé. Rouvre les réglages.")?;
        if !(1..=4).contains(&slot) || !(StickTuning::MIN..=StickTuning::MAX).contains(&tuning.deadzone) {
            return Err("Vérifie le profil et la zone morte.".into());
        }
        let mut settings = state.settings.clone();
        if self.config.load_settings() != settings {
            return Err("Les réglages ont changé sur le disque. Relance Neuron avant de réessayer.".into());
        }
        // A setting stored before the serial was known must not reappear after reset.
        let mut remove = |id: &str| {
            if let Some(slots) = settings.stick_tuning.get_mut(id) {
                slots.remove(&slot);
                if slots.is_empty() {
                    settings.stick_tuning.remove(id);
                }
            }
        };
        for (connection, unit) in settings.units.sole() {
            if unit == device {
                remove(connection);
            }
        }
        if tuning == StickTuning::default() {
            remove(device);
        } else {
            settings.stick_tuning.entry(device.to_string()).or_default().insert(slot, tuning);
        }
        if settings == state.settings {
            return Ok(());
        }
        self.config.save_settings(&settings).map_err(|e| e.to_string())?;
        state.settings = settings;
        if let Some(service) = &state.service {
            service.set_stick_inputs(state.devices.stick_inputs(&state.settings));
        }
        Ok(())
    }

    /// The names given to each keyboard's own layers and each mouse's own profiles, by device id and
    /// number from 1.
    pub fn layer_names(&self) -> BTreeMap<String, BTreeMap<u8, String>> {
        self.state().settings.layer_names.clone()
    }

    /// Names `layer` (from 1) of the keyboard `device`, or profile `layer` of a mouse; an empty name
    /// removes the name. Kept only once saved.
    pub fn set_layer_name(&self, device: &str, layer: u8, name: &str) -> Result<(), String> {
        let mut state = self.state();
        let mut settings = state.settings.clone();
        let names = settings.layer_names.entry(device.to_string()).or_default();
        match name.trim() {
            "" => names.remove(&layer),
            name => names.insert(layer, name.to_string()),
        };
        if names.is_empty() {
            settings.layer_names.remove(device);
        }
        self.config.save_settings(&settings).map_err(|e| e.to_string())?;
        state.settings = settings;
        Ok(())
    }

    /// The names the user gave devices, by device id.
    pub fn device_names(&self) -> BTreeMap<String, String> {
        self.state().settings.device_names.clone()
    }

    /// Names the device `device`; an empty name gives it back its model's. Kept only once saved.
    pub fn set_device_name(&self, device: &str, name: &str) -> Result<(), String> {
        let mut state = self.state();
        state.check_device_id(device)?;
        let mut settings = state.settings.clone();
        // Inventory also displays legacy names from an unambiguous connection.
        // They must not reappear after an explicit rename or reset.
        for (connection, unit) in settings.units.sole() {
            if unit == device {
                settings.device_names.remove(connection);
            }
        }
        match name.trim() {
            "" => settings.device_names.remove(device),
            name => settings.device_names.insert(device.to_string(), name.to_string()),
        };
        self.config.save_settings(&settings).map_err(|e| e.to_string())?;
        state.settings = settings;
        Ok(())
    }

    /// The device models, by connection and by unit (`State::unit_models`).
    pub fn models(&self) -> Vec<(DeviceId, DeviceModel)> {
        self.state().unit_models()
    }

    /// The connection each unit Neuron has met was last seen on, which its model and drawing go by.
    pub fn unit_connections(&self) -> BTreeMap<String, String> {
        let state = self.state();
        let mut connections = BTreeMap::new();
        for met in state.settings.units.iter() {
            connections.entry(met.unit.clone()).or_insert_with(|| met.connection.clone());
        }
        connections
    }

    /// Takes what the buttons of each device in `statuses` send in the profile it uses, as a read
    /// that started at `read_from` found them: routing tells the buttons by it from now on
    /// (`DeviceModel::as_set`). A device read without its buttons keeps what Neuron knew of them,
    /// and a button it did not answer about what it sent in the same profile. A read that started
    /// before the one Neuron knows is left out: the device may have changed in between.
    ///
    /// Notes the units the scans met (`units`), and gives each one what the configuration says of a
    /// connection it is the only unit met on (`Units::sole`), as a mouse named by its connection
    /// before Neuron read its serial number: also one the scan listed on another connection, as a
    /// mouse on its cable and over Bluetooth.
    pub fn learn(&self, statuses: &[DeviceStatus], read_from: Instant) -> Learned {
        let mut state = self.state();
        let mut learned = Learned::default();
        let units = state.devices.units();
        if units != state.settings.units {
            state.settings.units = units;
            let _ = self.config.save_settings(&state.settings);
            state.apply_units();
            learned.shown = true;
        }
        let sole: Vec<(String, String)> = (state.settings.units.sole().into_iter())
            .map(|(connection, unit)| (connection.to_string(), unit.to_string()))
            .collect();
        for (connection, unit) in sole {
            if state.rename_device(&self.config, &connection, &unit) {
                learned.shown = true;
                learned.renamed.push((connection, unit));
            }
        }
        let mut changed = false;
        for status in statuses {
            let Some(onboard) = status.onboard.as_ref().filter(|onboard| !onboard.items.is_empty()) else {
                continue;
            };
            let device = DeviceId::new(status.id.clone());
            let known = state.settings_of.get(&device);
            let Some(setting) = Setting::read(known, onboard, read_from) else {
                continue;
            };
            changed |= known.is_none_or(|known| known.sends != setting.sends);
            state.settings_of.insert(device, setting);
        }
        if let Some(service) = &state.service {
            service.set_stick_inputs(state.devices.stick_inputs(&state.settings));
            if changed {
                service.set_models(state.models_as_set());
            }
        }
        learned
    }

    /// The profile `device` used when Neuron last read its buttons (`learn`).
    pub fn learned_profile(&self, device: &str) -> Option<u8> {
        self.state().settings_of.get(&DeviceId::from(device)).map(|setting| setting.active)
    }

    /// Whether a readable profile has the id `id`.
    pub fn has_profile(&self, id: &str) -> bool {
        self.state().profiles.valid.contains_key(id)
    }

    /// Whether the active profile has a layer `id`.
    pub fn has_layer(&self, id: &str) -> bool {
        let id = LayerId::from(id);
        self.state().active_profile().is_some_and(|(_, profile)| profile.layers.iter().any(|layer| layer.id == id))
    }

    /// Whether routing is paused by the user or a safety stop.
    pub fn paused(&self) -> bool {
        self.state().paused()
    }

    /// Whether routing runs: not paused, and allowed to see input.
    pub fn running(&self) -> bool {
        self.state().service.as_ref().is_some_and(|s| !s.interrupted())
    }

    /// Stops routing for good, when Neuron quits.
    pub fn stop(&self) {
        self.state().service = None;
    }

    pub(crate) fn unreadable_settings(&self) -> Option<UnreadableSettings> {
        self.state().unreadable_settings.clone()
    }

    pub fn snapshot(&self) -> Snapshot {
        let state = self.state();
        let profiles = &state.profiles;
        let layer = state.service.as_ref().and_then(InputService::current_layer);
        Snapshot {
            status: state.status.clone(),
            paused: state.paused(),
            active: state.active_id().cloned(),
            profiles: profiles
                .ids_by_name()
                .into_iter()
                .map(|id| (id.clone(), profiles.valid[id].name.clone()))
                .collect(),
            broken: profiles.errors.iter().map(|e| e.id.clone()).collect(),
            shortcuts_broken: state.shortcuts.is_err(),
            settings_broken: state.unreadable_settings.is_some(),
            layers: (state.active_profile())
                .map(|(_, profile)| layers_of(&profile, &state.unit_models()))
                .unwrap_or_default(),
            manual_layer: layer.as_ref().is_some_and(|(_, picked)| *picked),
            current_layer: layer.map(|(id, _)| id),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use neuron_io::SetupItem;

    /// A mouse on `active`, whose button below the wheel sends Q, or did not answer.
    fn onboard(active: u8, answered: bool) -> OnboardStatus {
        let q = Signal::Key(neuron_core::Key::from_name("q").unwrap());
        let item = SetupItem {
            input: "below_wheel".into(),
            current: if answered { "key:q" } else { "unreadable" }.into(),
            action: answered.then_some(neuron_devices::razer::mapping::Action::Key {
                modifiers: 0,
                key: neuron_core::Key::from_name("q").unwrap(),
            }),
            signal: answered.then_some(q),
            shares: None,
            revealable: true,
        };
        OnboardStatus { slots: 5, profiles: vec![1, 2], active, items: vec![item], buttons: Vec::new() }
    }

    #[test]
    fn a_read_keeps_what_it_missed_and_an_older_one_gives_way() {
        let start = Instant::now();
        let later = start + Duration::from_secs(1);
        let known = Setting::read(None, &onboard(2, true), start).unwrap();
        let q = known.sends[&InputId::from("below_wheel")].clone();
        // The button did not answer this time, in the same profile: it still sends Q.
        let again = Setting::read(Some(&known), &onboard(2, false), later).unwrap();
        assert_eq!(again.sends.get(&InputId::from("below_wheel")), Some(&q));
        // In another profile, what it sent in the first one says nothing.
        let other = Setting::read(Some(&known), &onboard(1, false), later).unwrap();
        assert!(other.sends.is_empty());
        // A read that started before the one known is left out.
        assert_eq!(Setting::read(Some(&again), &onboard(1, true), start), None);
    }
}
