//! Keeps input routing in line with the configuration folder and the menu bar: which profile is
//! active, whether Neuron is paused, and whether macOS lets Neuron see input at all.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use neuron_core::{Layer, Profile};
use neuron_io::config::{Config, ProfileId, Profiles, Settings};
use neuron_io::input::{InputError, InputService, accessibility_granted};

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
    settings: Settings,
    service: Option<InputService>,
    status: Status,
}

impl State {
    /// Falls back to the first profile by name when the active one is unset or gone.
    fn fix_active(&mut self) {
        let valid = self.settings.active_profile.as_ref().is_some_and(|id| self.profiles.valid.contains_key(id));
        if !valid {
            self.settings.active_profile = self.profiles.ids_by_name().first().map(|id| (*id).clone());
        }
    }

    fn active_profile(&self) -> Option<Profile> {
        self.settings.active_profile.as_ref().and_then(|id| self.profiles.valid.get(id)).cloned()
    }
}

impl Routing {
    /// Reads the configuration folder. On first launch it gets one empty profile, so every device
    /// keeps working as usual until a profile says otherwise.
    pub fn new(dir: PathBuf) -> Routing {
        let config = Config::new(dir);
        let mut profiles = config.load_profiles().unwrap_or_default();
        if profiles.valid.is_empty() && profiles.errors.is_empty() {
            let default = Profile { name: "Par défaut".into(), layers: vec![Layer::new("base", "Base")] };
            let _ = config.save_profile("default", &default);
            profiles.valid.insert("default".into(), default);
        }
        let settings = config.load_settings();
        let mut state = State { profiles, settings, service: None, status: Status::Paused };
        state.fix_active();
        Routing { config, state: Mutex::new(state) }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn profiles_dir(&self) -> PathBuf {
        self.config.profiles_dir()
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
        let Some(profile) = state.active_profile() else {
            state.status = Status::Failed("aucun profil lisible".into());
            return;
        };
        if !prompt && !accessibility_granted(false) {
            state.status = Status::NeedsAccess;
            return;
        }
        match InputService::start(profile, neuron_devices::models::builtin(), None) {
            Ok(service) => {
                state.service = Some(service);
                state.status = Status::Active;
            }
            Err(InputError::AccessibilityDenied) => state.status = Status::NeedsAccess,
            Err(e) => state.status = Status::Failed(e.to_string()),
        }
    }

    /// Starts routing once the user has granted the permission. Returns whether anything changed.
    pub fn retry_access(&self) -> bool {
        let mut state = self.state();
        if state.status != Status::NeedsAccess || !accessibility_granted(false) {
            return false;
        }
        Self::start_locked(&mut state, false);
        true
    }

    pub fn select(&self, id: &str) {
        let mut state = self.state();
        let Some(profile) = state.profiles.valid.get(id).cloned() else {
            return;
        };
        state.settings.active_profile = Some(id.to_string());
        let _ = self.config.save_settings(&state.settings);
        if let Some(service) = &state.service {
            service.set_profile(profile);
        }
    }

    pub fn toggle_pause(&self) {
        let mut state = self.state();
        state.settings.paused = !state.settings.paused;
        let _ = self.config.save_settings(&state.settings);
        if state.settings.paused {
            // Dropping the service releases what Neuron holds down and removes the tap.
            state.service = None;
            state.status = Status::Paused;
        } else {
            Self::start_locked(&mut state, true);
        }
    }

    /// Reads the profiles folder again, after the user edited a file.
    pub fn reload(&self) {
        let mut state = self.state();
        if let Ok(profiles) = self.config.load_profiles() {
            state.profiles = profiles;
        }
        state.fix_active();
        match (&state.service, state.active_profile()) {
            (Some(service), Some(profile)) => service.set_profile(profile),
            (None, _) => Self::start_locked(&mut state, false),
            (Some(_), None) => {
                state.service = None;
                state.status = Status::Failed("aucun profil lisible".into());
            }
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
        }
    }
}
