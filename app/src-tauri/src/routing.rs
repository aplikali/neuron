//! Keeps input routing in line with the configuration folder and the menu bar: which profile is
//! active, whether Neuron is paused, and whether macOS lets Neuron see input at all.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};

use neuron_core::{Action, DeviceId, DeviceModel, Layer, LayerId, LayerMode, Output, Profile, ScriptRunner, Shortcuts};
use neuron_io::config::{Config, ProfileId, Profiles, Settings};
use neuron_io::input::{InputError, InputService, Observer, accessibility_granted};
use neuron_script::Scripts;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Active,
    Paused,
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
    /// The layers of the active profile, from bottom to top.
    pub layers: Vec<LayerInfo>,
    /// The layer in effect, while routing runs.
    pub current_layer: Option<LayerId>,
    /// The layer in effect was picked in the popover rather than engaged by an input.
    pub manual_layer: bool,
}

/// A layer as the popover shows it: its name, and the inputs that engage it.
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
fn layers_of(profile: &Profile) -> Vec<LayerInfo> {
    let models: BTreeMap<DeviceId, DeviceModel> = neuron_devices::models::builtin().into_iter().collect();
    let bindings: Vec<_> = (profile.layers.iter())
        .flat_map(|layer| layer.devices.iter())
        .flat_map(|(device, inputs)| inputs.iter().map(move |(input, action)| (device, input, action)))
        .collect();
    (profile.layers.iter())
        .map(|layer| {
            let engaged_by = (bindings.iter())
                .filter_map(|(device, input, action)| match action {
                    Action::Layer { mode, layer: target } if target == &layer.id => {
                        let model = models.get(*device);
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

pub struct Routing {
    config: Config,
    state: Mutex<State>,
}

struct State {
    profiles: Profiles,
    shortcuts: Result<Shortcuts, String>,
    settings: Settings,
    service: Option<InputService>,
    scripts: Arc<Scripts>,
    status: Status,
    /// The layer in effect, as the input service last reported it.
    current_layer: Option<LayerId>,
    /// `current_layer` was picked in the popover, and no input changed the layers since.
    manual_layer: bool,
    /// Where the input service reports layer changes.
    layer_events: mpsc::Sender<Option<LayerId>>,
}

impl State {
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

    fn active_profile(&self) -> Option<(ProfileId, Profile)> {
        let id = self.settings.active_profile.as_ref()?;
        self.profiles.valid.get(id).map(|profile| (id.clone(), profile.clone()))
    }

    fn shortcuts(&self) -> Shortcuts {
        self.shortcuts.clone().unwrap_or_default()
    }

    /// Routing starts again from the base layer.
    fn forget_layer(&mut self) {
        self.current_layer = None;
        self.manual_layer = false;
    }
}

impl Routing {
    /// Reads the configuration folder. On first launch it gets one empty profile, so every device
    /// keeps working as usual until a profile says otherwise.
    /// Layer changes are sent to `layer_events`, so that the app can follow them.
    pub fn new(dir: PathBuf, scripts: Arc<Scripts>, layer_events: mpsc::Sender<Option<LayerId>>) -> Routing {
        let config = Config::new(dir);
        let loaded = config.load_profiles();
        let first_launch = matches!(&loaded, Ok(profiles) if profiles.valid.is_empty() && profiles.errors.is_empty());
        // A folder that cannot be read gives no profile, which the menu reports.
        let mut profiles = loaded.unwrap_or_default();
        if first_launch {
            let default = Profile { name: "Par défaut".into(), layers: vec![Layer::new("base", "Base")] };
            let _ = config.save_profile("default", &default);
            profiles.valid.insert("default".into(), default);
        }
        let settings = config.load_settings();
        let shortcuts = config.load_shortcuts();
        let mut state = State {
            profiles,
            shortcuts,
            settings,
            service: None,
            scripts,
            status: Status::Paused,
            current_layer: None,
            manual_layer: false,
            layer_events,
        };
        if state.fix_active() {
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

    pub fn config_dir(&self) -> PathBuf {
        self.config.dir().to_path_buf()
    }

    /// Starts routing unless paused or already running. With `prompt`, macOS shows its
    /// Accessibility dialog when the permission is missing.
    pub fn start(&self, prompt: bool) {
        let mut state = self.state();
        Self::start_locked(&mut state, prompt);
    }

    fn start_locked(state: &mut State, prompt: bool) {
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
        if !prompt && !accessibility_granted(false) {
            state.status = Status::NeedsAccess;
            return;
        }
        let scripts: Arc<dyn ScriptRunner> = state.scripts.clone();
        let models = neuron_devices::models::builtin();
        let events = state.layer_events.clone();
        let observer: Observer = Box::new(move |trace| {
            if trace.layer_changed {
                let _ = events.send(trace.layer.clone());
            }
        });
        state.forget_layer();
        match InputService::start(id, profile, state.shortcuts(), models, Some(scripts), Some(observer)) {
            Ok(service) => {
                state.service = Some(service);
                state.status = Status::Active;
            }
            Err(InputError::AccessibilityDenied) => state.status = Status::NeedsAccess,
            Err(e) => state.status = Status::Failed(e.to_string()),
        }
    }

    /// Follows the Accessibility permission while Neuron runs: starts routing once it is granted,
    /// and stops it, saying so, when it is taken away. Returns whether anything changed.
    pub fn check_access(&self) -> bool {
        let mut state = self.state();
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

    pub fn select(&self, id: &str) {
        let mut state = self.state();
        let Some(profile) = state.profiles.valid.get(id).cloned() else {
            return;
        };
        state.settings.active_profile = Some(id.to_string());
        let _ = self.config.save_settings(&state.settings);
        if let Some(service) = &state.service {
            service.set_profile(id.to_string(), profile);
        }
        state.forget_layer();
        // Nothing a script started under the previous profile reaches the next one.
        state.scripts.reload();
    }

    pub fn toggle_pause(&self) {
        let mut state = self.state();
        state.settings.paused = !state.settings.paused;
        let _ = self.config.save_settings(&state.settings);
        if state.settings.paused {
            // Dropping the service releases what Neuron holds down and removes the tap.
            state.service = None;
            state.status = Status::Paused;
            state.forget_layer();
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
        if !state.settings.paused {
            state.scripts.reload();
        }
        if let Ok(profiles) = self.config.load_profiles() {
            state.profiles = profiles;
        }
        state.shortcuts = self.config.load_shortcuts();
        if state.fix_active() {
            let _ = self.config.save_settings(&state.settings);
        }
        state.forget_layer();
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

    /// Posts what a script produced outside of a call, such as from a timer.
    pub fn post_outputs(&self, outputs: Vec<Output>) {
        if let Some(service) = &self.state().service {
            service.post_outputs(outputs);
        }
    }

    /// Records the layer in effect, as reported by the input service: an input changed it.
    pub fn set_current_layer(&self, layer: Option<LayerId>) {
        let mut state = self.state();
        state.current_layer = layer;
        state.manual_layer = false;
    }

    /// Puts `layer` of the active profile in effect, from the popover, until an input changes the
    /// layers or another one is picked. The base layer goes back to normal.
    pub fn pick_layer(&self, layer: &str) {
        let mut state = self.state();
        let Some(service) = &state.service else {
            return;
        };
        let current = service.move_to_layer(&LayerId::from(layer));
        let base = state.active_profile().and_then(|(_, profile)| profile.layers.first().map(|l| l.id.clone()));
        state.manual_layer = current.is_some() && current != base;
        state.current_layer = current;
    }

    /// Stops routing for good, when Neuron quits.
    pub fn stop(&self) {
        self.state().service = None;
    }

    pub fn snapshot(&self) -> Snapshot {
        let state = self.state();
        let profiles = &state.profiles;
        Snapshot {
            status: state.status.clone(),
            paused: state.settings.paused,
            active: state.settings.active_profile.clone(),
            profiles: profiles
                .ids_by_name()
                .into_iter()
                .map(|id| (id.clone(), profiles.valid[id].name.clone()))
                .collect(),
            broken: profiles.errors.iter().map(|e| e.id.clone()).collect(),
            shortcuts_broken: state.shortcuts.is_err(),
            layers: state.active_profile().map(|(_, profile)| layers_of(&profile)).unwrap_or_default(),
            current_layer: if state.service.is_some() { state.current_layer.clone() } else { None },
            manual_layer: state.service.is_some() && state.manual_layer,
        }
    }
}
