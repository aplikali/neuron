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
        if change == ProfileChange::Activate {
            routing.select(id);
        }
        app.notify();
        let active = routing.snapshot().active.as_deref() == Some(id);
        if (change == ProfileChange::Activate && !active)
            || (active && self.config.load_settings().active_profile.as_deref() != Some(id))
        {
            return Err("Activation non confirmée dans les réglages. Actualise les profils.".into());
        }
        Ok(active)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saves_reach_the_running_catalogue_without_a_reload() {
        use neuron_core::{Action, Key, LayerEngine, Output};
        use neuron_script::{Host, Scripts};
        use std::sync::Arc;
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
        let dir = std::env::temp_dir().join(format!(
            "neuron-story-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir_all(dir.join("scripts")).unwrap();
        let scripts = Arc::new(Scripts::start(dir.join("scripts"), Arc::new(Silent)));
        let app = crate::Engine::new(dir.clone(), scripts, |_| {});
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
