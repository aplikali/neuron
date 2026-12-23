//! Profile changes are applied in process, after checking the version on disk.
use crate::{ProfileStore, routing::Status};
use neuron_core::Profile;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ProfileChange {
    Saved,
    Removed,
    Activate,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HostStatus {
    Active,
    Paused,
    Interrupted,
    NeedsAccess,
    Failed,
    Unavailable,
    Unknown,
}

impl From<&Status> for HostStatus {
    fn from(status: &Status) -> Self {
        match status {
            Status::Active => Self::Active,
            Status::Paused => Self::Paused,
            Status::Interrupted => Self::Interrupted,
            Status::NeedsAccess => Self::NeedsAccess,
            Status::Failed(_) => Self::Failed,
        }
    }
}

impl ProfileStore {
    pub fn host_status(&self) -> HostStatus {
        self.engine.as_ref().map_or(HostStatus::Unavailable, |app| (&app.routing.snapshot().status).into())
    }

    /// Selection and routing status are independent. Saving while paused must not resume routing.
    pub fn sync(&self, id: &str, change: ProfileChange, expected: Option<&Profile>) -> Result<bool, String> {
        if let Some(profile) = expected {
            self.current(id, profile)?;
        }
        let app = self.engine.as_ref().ok_or("Moteur indisponible.")?;
        let routing = &app.routing;
        routing.sync_profile(id, change == ProfileChange::Removed)?;
        let switch = change == ProfileChange::Activate && routing.active_id().as_deref() != Some(id);
        if switch {
            routing.select(id);
        }
        app.notify();
        let active = routing.active_id().as_deref() == Some(id);
        if switch && (!active || self.config.load_settings().active_profile.as_deref() != Some(id)) {
            return Err("Activation non confirmée dans les réglages. Actualise les profils.".into());
        }
        Ok(active)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn isolated_engine() -> (std::path::PathBuf, Arc<crate::Engine>) {
        let dir = isolated_dir();
        let app = engine_in(&dir);
        (dir, app)
    }

    fn isolated_dir() -> std::path::PathBuf {
        // Parallel tests can start on the same clock tick. Claim each directory exclusively.
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("neuron-story-{}-{id}", std::process::id()));
            match std::fs::create_dir(&path) {
                Ok(()) => break path,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("cannot create test directory: {e}"),
            }
        };
        std::fs::create_dir(dir.join("scripts")).unwrap();
        dir
    }

    fn engine_in(dir: &std::path::Path) -> Arc<crate::Engine> {
        use neuron_core::Output;
        use neuron_script::{Host, Scripts};
        // A temporary config, no HID scan, no OS input service and no real event posting.
        struct Silent;
        impl Host for Silent {
            fn post(&self, _: Vec<Output>) {}
            fn hud_list(&self, _: Vec<String>, _: usize) {}
            fn hud_text(&self, _: String) {}
            fn hud_hide(&self) {}
            fn log(&self, _: String) {}
            fn error(&self, _: String) {}
        }
        let scripts = Arc::new(Scripts::start(dir.join("scripts"), Arc::new(Silent)));
        crate::Engine::new(dir.to_path_buf(), scripts, |_| {})
    }

    #[test]
    fn unreadable_settings_survive_the_launch_and_keep_routing_paused() {
        let dir = isolated_dir();
        // A trailing comma, as after an edit by hand.
        let broken = r#"{ "paused": true, "device_names": { "razer:TEST": "Office" }, }"#;
        std::fs::write(dir.join("settings.json"), broken).unwrap();
        let kept = || -> Vec<String> {
            (std::fs::read_dir(&dir).unwrap())
                .map(|entry| entry.unwrap().path())
                .filter(|path| path.is_file())
                .map(|path| std::fs::read_to_string(path).unwrap())
                .filter(|text| text == broken)
                .collect()
        };

        let app = engine_in(&dir);
        app.routing.start(false);
        assert_eq!(app.routing.snapshot().status, crate::routing::Status::Paused);
        assert!(app.routing.snapshot().settings_broken);
        let errors = app.reader().cached().errors;
        assert!(matches!(&errors[..], [error] if error.contains("settings-unreadable-")), "{errors:?}");
        assert_eq!(kept(), [broken]);
        drop(app);

        // The file is readable again: Neuron stays paused until the user resumes.
        let app = engine_in(&dir);
        assert!(app.routing.paused() && !app.routing.snapshot().settings_broken);
        assert!(app.reader().cached().errors.is_empty());
        app.routing.toggle_pause();
        assert_eq!(kept(), [broken]);
        drop(app);
        assert!(!engine_in(&dir).routing.paused());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_paused_launch_puts_caps_lock_back_after_a_crash() {
        let dir = isolated_dir();
        std::fs::write(dir.join("settings.json"), r#"{ "paused": true }"#).unwrap();
        // No device has these ids: the system is asked for its mapping, and nothing is written.
        let file = dir.join("caps-lock.json");
        std::fs::write(&file, r#"{ "fffe:fffe": [] }"#).unwrap();
        let app = engine_in(&dir);
        assert!(app.routing.paused() && !file.exists());
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn application_profiles_follow_focus_without_replacing_the_manual_profile() {
        use neuron_io::config::{AppProfile, Config};
        let (dir, app) = isolated_engine();
        let config = Config::new(dir.clone());
        let routing = &app.routing;
        let store = app.reader().profile_store();
        let game = routing.create_profile("Game").unwrap();
        let work = routing.create_profile("Work").unwrap();
        let link = |profile: &String| AppProfile { name: profile.clone(), profile: profile.clone() };
        let links: std::collections::BTreeMap<_, _> =
            [("com.example.game".into(), link(&game)), ("com.example.work".into(), link(&work))].into();
        routing.save_applications(&Default::default(), links.clone()).unwrap();
        assert!(routing.save_applications(&Default::default(), Default::default()).is_err());
        assert_eq!(config.load_settings().applications, links);
        let saved = config.load_settings();
        let mut external = saved.clone();
        external.device_names.insert("test".into(), "Edited elsewhere".into());
        config.save_settings(&external).unwrap();
        assert!(routing.save_applications(&links, Default::default()).is_err());
        assert_eq!(config.load_settings(), external);
        config.save_settings(&saved).unwrap();
        assert!(routing.set_frontmost(Some("com.example.game".into())));
        assert_eq!(routing.snapshot().active, Some(game.clone()));
        assert_eq!(app.reader().cached().active, Some(game.clone()));
        assert_eq!(config.load_settings().active_profile.as_deref(), Some("default"));
        let original = config.load_profile(&game).unwrap();
        assert!(!routing.select(&game));
        assert!(store.sync(&game, ProfileChange::Activate, Some(&original)).unwrap());
        assert_eq!(config.load_settings().active_profile.as_deref(), Some("default"));
        assert!(store.sync(&game, ProfileChange::Saved, Some(&original)).unwrap());
        assert!(store.delete(&game, &original).is_err());
        assert!(routing.delete_profile(&game).is_err());
        assert!(routing.set_frontmost(Some("com.example.work".into())));
        assert_eq!(routing.snapshot().active, Some(work.clone()));
        assert!(routing.set_frontmost(Some("com.example.other".into())));
        assert_eq!(routing.active_id().as_deref(), Some("default"));

        assert!(routing.set_frontmost(Some("com.example.game".into())));
        assert!(routing.select("default"));
        assert!(!routing.set_frontmost(Some("com.example.game".into())));
        assert_eq!(routing.active_id().as_deref(), Some("default"));
        routing.set_frontmost(None);
        assert!(routing.set_frontmost(Some("com.example.game".into())));
        assert!(routing.select(&work));
        routing.set_frontmost(None);
        assert_eq!(routing.active_id(), Some(work.clone()));
        assert_eq!(config.load_settings().active_profile, Some(work.clone()));
        assert!(routing.set_frontmost(Some("com.example.game".into())));
        routing.save_applications(&links, Default::default()).unwrap();
        assert_eq!(routing.active_id(), Some(work.clone()));
        routing.save_applications(&Default::default(), links).unwrap();
        assert_eq!(routing.active_id(), Some(game.clone()));
        routing.toggle_pause();
        assert!(routing.paused());
        assert_eq!(routing.active_id(), Some(work.clone()));
        routing.toggle_pause();
        assert!(!routing.paused() && !routing.running());
        assert_eq!(routing.active_id(), Some(game));
        routing.safety_pause();
        assert!(!routing.set_frontmost(None));
        assert!(!routing.set_frontmost(Some("com.example.game".into())));
        assert_eq!(routing.active_id(), Some(work));
        assert!(routing.paused() && !routing.running());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn new_profiles_do_not_inherit_missing_application_targets() {
        use neuron_io::config::{AppProfile, Config};
        let (dir, app) = isolated_engine();
        let routing = &app.routing;
        let id = routing.create_profile("Game").unwrap();
        let link = AppProfile { name: "Game".into(), profile: id.clone() };
        routing.save_applications(&Default::default(), [("example.game".into(), link)].into()).unwrap();
        let config = Config::new(dir.clone());
        let profile = config.load_profile(&id).unwrap();
        config.delete_profile(&id).unwrap();
        routing.sync_profile(&id, true).unwrap();
        assert!(!routing.set_frontmost(Some("example.game".into())));
        assert_ne!(app.reader().profile_store().save(None, &profile).unwrap(), id);
        assert_ne!(routing.create_profile("Game").unwrap(), id);
        assert_eq!(routing.active_id().as_deref(), Some("default"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn saves_reach_the_running_catalogue_without_a_reload() {
        use neuron_core::{Action, Key, LayerEngine, Output};
        let (dir, app) = isolated_engine();
        let routing = &app.routing;
        let store = app.reader().profile_store();
        let (id, original) = routing.profiles().pop().unwrap();
        let mut edited = original.clone();
        let key = Key::from_name("a").unwrap();
        let device = neuron_core::DeviceId::from("razer:TEST");
        let signal = neuron_core::InputId::from("button:5");
        edited.layers[0]
            .devices
            .entry(device.clone())
            .or_default()
            .insert(signal.clone(), Action::Keys { keys: vec![key] });
        store.save(Some((&id, &original)), &edited).unwrap();
        assert_eq!(routing.profiles()[0].1, original);
        // Routing wasn't started: the catalogue still updates, but the editor must not claim it is live.
        assert!(store.sync(&id, ProfileChange::Saved, Some(&edited)).unwrap());
        assert_eq!(store.host_status(), HostStatus::Paused);
        let mut engine = LayerEngine::new(routing.profiles()[0].1.clone());
        assert_eq!(engine.press(&device, &signal).outputs, vec![Output::KeyDown(key)]);
        assert_eq!(engine.release(&device, &signal).outputs, vec![Output::KeyUp(key)]);
        let other = store.save(None, &original).unwrap();
        assert!(!store.sync(&other, ProfileChange::Saved, Some(&original)).unwrap());
        assert!(routing.has_profile(&other));
        assert_eq!(routing.snapshot().active.as_deref(), Some(id.as_str()));
        store.delete(&other, &original).unwrap();
        assert!(!store.sync(&other, ProfileChange::Removed, None).unwrap());
        assert!(!routing.has_profile(&other));

        assert!(routing.sync_profile("../default", false).is_err());
        assert!(routing.sync_profile(&id, true).is_err());
        let empty = routing.shortcuts().unwrap();
        let mut updated = empty.clone();
        updated.shortcuts.push(neuron_core::Shortcut {
            key,
            on: neuron_core::Trigger::Double,
            modifiers: Default::default(),
            devices: Some(vec![device]),
            profiles: Some(vec![id]),
            action: Action::Disabled,
        });
        routing.save_shortcuts_if_current(&empty, updated.clone()).unwrap();
        assert_eq!(routing.shortcuts().unwrap(), updated);
        assert!(routing.save_shortcuts_if_current(&empty, empty.clone()).is_err());
        assert_eq!(neuron_io::config::Config::new(dir.clone()).load_shortcuts().unwrap(), updated);
        let path = dir.join("shortcuts.json");
        std::fs::write(&path, "broken").unwrap();
        assert!(routing.save_shortcuts_if_current(&updated, empty).is_err());
        assert_eq!(std::fs::read_to_string(path).unwrap(), "broken");
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
