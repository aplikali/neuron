//! Explicit profile-file operations.
//! The caller retains the file version from before unit/model normalization.
use neuron_core::{Action, Profile};
use neuron_io::config::{Config, Profiles};
use std::io;

#[derive(Clone)]
pub struct ProfileStore {
    pub(crate) config: Config,
    pub(crate) engine: Option<std::sync::Arc<crate::Engine>>,
}

impl ProfileStore {
    pub fn new(dir: impl Into<std::path::PathBuf>) -> Self {
        Self { config: Config::new(dir), engine: None }
    }

    pub(crate) fn current(&self, id: &str, expected: &Profile) -> Result<Profiles, String> {
        // Only ids enumerated by Config may be used for writes.
        let profiles = self.config.load_profiles().map_err(|e| e.to_string())?;
        if profiles.valid.get(id) != Some(expected) {
            // A sleeping receiver may have identified itself while this draft was open.
            // Accept only the exact migration that Routing performs, never unrelated edits.
            let migrated = self.for_known_units(expected);
            if profiles.valid.get(id) == Some(&migrated) {
                return Ok(profiles);
            }
            return Err(
                "Le fichier a changé ou a disparu. Duplique ton brouillon pour le conserver ou recharge le profil."
                    .into(),
            );
        }
        Ok(profiles)
    }

    fn for_known_units(&self, profile: &Profile) -> Profile {
        let mut migrated = profile.clone();
        for (from, to) in self.config.load_settings().units.sole() {
            migrated.rename_device(&from.into(), &to.into());
        }
        migrated
    }

    /// Create without overwriting an existing file, including case-insensitive collisions.
    pub fn save(&self, existing: Option<(&str, &Profile)>, profile: &Profile) -> Result<String, String> {
        if profile.name.trim().is_empty() || profile.layers.iter().any(|l| l.name.trim().is_empty()) {
            return Err("Donne un nom au profil et à chaque couche.".into());
        }
        if !profile.problems().is_empty() {
            return Err("Vérifie les identifiants des couches et les actions qui les ciblent.".into());
        }
        let profiles = match existing {
            Some((id, expected)) => self.current(id, expected)?,
            None => self.config.load_profiles().map_err(|e| e.to_string())?,
        };
        // A target may have disappeared while the draft was open. Allow unrelated
        // edits to profiles that already had a dangling reference on disk.
        let mut migrated = None;
        for layer in &profile.layers {
            for (device, bindings) in &layer.devices {
                for (input, action) in bindings {
                    if let Action::Profile { profile: target } = action
                        && profiles.valid.get(target).is_none_or(|p| p.layers.is_empty())
                    {
                        let same = |old: &Profile| {
                            old.layers
                                .iter()
                                .find(|l| l.id == layer.id)
                                .and_then(|l| l.devices.get(device))
                                .and_then(|b| b.get(input))
                                == Some(action)
                        };
                        // The editor can show the unit ID before it reaches disk.
                        if let Some((_, old)) = existing
                            && (same(old) || same(migrated.get_or_insert_with(|| self.for_known_units(old))))
                        {
                            continue;
                        }
                        return Err(format!("Le profil « {target} » est introuvable. Choisis un autre profil cible."));
                    }
                }
            }
        }
        if let Some((id, expected)) = existing {
            if expected.layers.iter().any(|old| profile.layer_index(&old.id).is_none()) {
                let shortcuts = self.config.load_shortcuts()?;
                for shortcut in shortcuts.shortcuts {
                    if let Action::Layer { layer, .. } = shortcut.action
                        && shortcut.profiles.as_ref().is_none_or(|ids| ids.iter().any(|p| p == id))
                        && let Some(i) = expected.layer_index(&layer)
                        && profile.layer_index(&layer).is_none()
                    {
                        return Err(format!(
                            "Un raccourci utilise encore la couche « {} ». Modifie le raccourci ou annule la suppression.",
                            expected.layers[i].name
                        ));
                    }
                }
            }
            self.config.save_profile(id, &self.for_known_units(profile)).map_err(|e| e.to_string())?;
            return Ok(id.into());
        }
        // A missing file may still be linked to an app. Don't silently attach its
        // old links to an unrelated new profile with the same name.
        let mut taken: Vec<_> =
            self.config.load_settings().applications.into_values().map(|link| link.profile).collect();
        loop {
            let id = profiles.new_id(&profile.name, &taken);
            match self.config.create_profile(&id, profile) {
                Ok(()) => return Ok(id),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => taken.push(id),
                Err(e) => return Err(e.to_string()),
            }
        }
    }

    pub fn delete(&self, id: &str, expected: &Profile) -> Result<(), String> {
        let profiles = self.current(id, expected)?;
        if profiles.valid.len() <= 1 {
            return Err("Conserve au moins un profil.".into());
        }
        let settings = self.config.load_settings();
        if settings.applications.values().any(|link| link.profile == id) {
            return Err("Détache les applications de ce profil avant de le supprimer.".into());
        }
        let active = settings
            .active_profile
            .as_ref()
            .filter(|p| profiles.valid.contains_key(*p))
            .or_else(|| profiles.ids_by_name().first().copied());
        if active.is_some_and(|p| p == id) {
            return Err("Active un autre profil dans Neuron avant de supprimer celui-ci.".into());
        }
        let points_to = |a: &Action| matches!(a, Action::Profile{profile} if profile == id);
        let shortcuts = self.config.load_shortcuts()?;
        if shortcuts
            .shortcuts
            .iter()
            .any(|s| points_to(&s.action) || s.profiles.as_ref().is_some_and(|ids| ids.iter().any(|v| v == id)))
            || profiles.valid.iter().any(|(key, p)| {
                key != id && p.layers.iter().flat_map(|l| l.devices.values()).flat_map(|b| b.values()).any(points_to)
            })
        {
            return Err("Un raccourci ou un autre profil utilise encore ce profil.".into());
        }
        self.config.delete_profile(id).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use neuron_core::{Layer, LayerMode};

    #[test]
    fn renaming_a_legacy_profile_preserves_existing_missing_targets_after_unit_discovery() {
        let path = std::env::temp_dir().join(format!(
            "neuron-legacy-target-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir(&path).unwrap();
        let store = ProfileStore::new(&path);
        let missing = Action::Profile { profile: "gone".into() };
        let old = Profile {
            name: "Original".into(),
            layers: vec![Layer::new("base", "Base").bind("1532:00ab", "back", missing.clone())],
        };
        store.config.create_profile("original", &old).unwrap();
        let mut settings = store.config.load_settings();
        settings.units.met("razer:TEST", "1532:00ab", None);
        store.config.save_settings(&settings).unwrap();
        let mut draft = old.clone();
        assert!(draft.rename_device(&"1532:00ab".into(), &"razer:TEST".into()));
        draft.name = "Renamed".into();
        let mut invalid = draft.clone();
        invalid.layers[0] = invalid.layers[0].clone().bind("razer:TEST", "forward", missing);
        assert!(store.save(Some(("original", &old)), &invalid).is_err());
        store.save(Some(("original", &old)), &draft).unwrap();
        assert_eq!(store.config.load_profile("original").unwrap(), draft);
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn saving_checks_the_disk_and_protects_active_and_referenced_profiles() {
        let path = std::env::temp_dir().join(format!(
            "studio-profile-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir(&path).unwrap();
        let store = ProfileStore::new(&path);
        let base = Profile { name: "Bureau".into(), layers: vec![Layer::new("base", "Base")] };
        let id = store.save(None, &base).unwrap();
        assert!(store.delete(&id, &base).is_err());
        let copy = store.save(None, &base).unwrap();
        assert_ne!(id, copy);
        assert!(store.delete(&id, &base).is_err());
        let linked = Profile {
            name: "Bureau".into(),
            layers: vec![Layer::new("base", "Base").bind("mouse", "back", Action::Profile { profile: copy.clone() })],
        };
        store.save(Some((&id, &base)), &linked).unwrap();
        assert!(store.delete(&copy, &base).is_err());
        assert!(store.save(Some((&id, &base)), &base).is_err());
        assert_eq!(store.config.load_profile(&id).unwrap(), linked);
        assert!(store.save(Some(("../other", &base)), &base).is_err());
        let invalid = Profile {
            name: "Other".into(),
            layers: vec![Layer::new("base", "Base").bind("mouse", "back", Action::layer(LayerMode::MoveTo, "missing"))],
        };
        assert!(store.save(None, &invalid).is_err());
        store.save(Some((&id, &linked)), &base).unwrap();
        let mut layered = base.clone();
        layered.layers.push(Layer::new("nav", "Navigation"));
        store.save(Some((&copy, &base)), &layered).unwrap();
        let shortcuts = neuron_core::Shortcuts {
            shortcuts: vec![neuron_core::Shortcut {
                modifiers: neuron_core::Modifiers::NONE,
                key: neuron_core::Key::Q,
                on: Default::default(),
                profiles: Some(vec![copy.clone()]),
                devices: None,
                action: Action::layer(LayerMode::Hold, "nav"),
            }],
        };
        store.config.save_shortcuts(&shortcuts).unwrap();
        assert!(store.save(Some((&copy, &layered)), &base).is_err());
        assert!(store.delete(&copy, &layered).is_err());
        store.config.save_shortcuts(&Default::default()).unwrap();
        store.delete(&copy, &layered).unwrap();
        assert!(store.save(Some((&id, &base)), &linked).is_err());
        assert!(store.save(None, &linked).is_err());
        assert_eq!(store.config.load_profile(&id).unwrap(), base);
        assert!(!path.join("settings.json").exists());
        let mut old = base.clone();
        old.layers[0] = Layer::new("base", "Base").bind("1532:00ab", "back", Action::Disabled);
        store.save(Some((&id, &base)), &old).unwrap();
        let mut settings = store.config.load_settings();
        settings.units.met("razer:TEST", "1532:00ab", None);
        store.config.save_settings(&settings).unwrap();
        let mut migrated = old.clone();
        assert!(migrated.rename_device(&"1532:00ab".into(), &"razer:TEST".into()));
        store.config.save_profile(&id, &migrated).unwrap();
        let mut draft = old.clone();
        draft.name = "Modifié".into();
        store.save(Some((&id, &old)), &draft).unwrap();
        migrated.name = draft.name.clone();
        assert_eq!(store.config.load_profile(&id).unwrap(), migrated);
        assert!(store.current(&id, &old).is_err());
        assert!(store.current(&id, &draft).is_ok());
        std::fs::remove_dir_all(path).unwrap();
    }
}
