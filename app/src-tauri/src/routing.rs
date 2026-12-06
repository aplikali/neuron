//! Keeps input routing in line with the configuration folder and the menu bar: which profile is
//! active, whether Neuron is paused, and whether macOS lets Neuron see input at all.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use neuron_core::{Layer, Output, Profile, ScriptRunner, Shortcuts};
use neuron_io::config::{Config, ProfileId, Profiles, Settings};
use neuron_io::input::{InputError, InputService, accessibility_granted};
use neuron_script::Scripts;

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
}

impl Routing {
    /// Reads the configuration folder. On first launch it gets one empty profile, so every device
    /// keeps working as usual until a profile says otherwise.
    pub fn new(dir: PathBuf, scripts: Arc<Scripts>) -> Routing {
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
        let mut state = State { profiles, shortcuts, settings, service: None, scripts, status: Status::Paused };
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
        match InputService::start(id, profile, state.shortcuts(), models, Some(scripts), None) {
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
        }
    }
}
