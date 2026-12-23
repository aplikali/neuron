//! The editor shares device identity, transport and routing with the background engine.
use super::*;
use neuron_io::{
    DeviceService,
    config::{Config, Settings, Switching, UnreadableSettings},
    units,
};
use std::sync::Arc;

#[derive(Clone)]
pub struct Reader {
    pub engine: Arc<Engine>,
    pub(super) config: Config,
    pub(super) devices: DeviceService,
}

pub struct Inventory {
    pub devices: Vec<DeviceStatus>,
    pub units: Units,
    pub switching: BTreeMap<String, Switching>,
    pub stick_tuning: BTreeMap<String, BTreeMap<u8, neuron_io::config::StickTuning>>,
    pub device_names: BTreeMap<String, String>,
    pub profiles: Vec<(ProfileId, Profile)>,
    pub originals: BTreeMap<ProfileId, Profile>,
    pub active: Option<ProfileId>,
    pub layer_names: BTreeMap<String, BTreeMap<u8, String>>,
    pub errors: Vec<String>,
}

impl Reader {
    pub fn backup_configuration(&self) -> std::io::Result<std::path::PathBuf> {
        self.config.backup_configuration()
    }

    /// Read both layers of one onboard slot without changing the profile in use.
    /// Clones share the scan's device service and its unit-to-receiver resolution.
    pub fn razer_buttons(&self, unit: &str, slot: u8) -> Result<Vec<ButtonActions>, String> {
        self.devices.buttons(unit, slot).map(|p| p.buttons)
    }

    pub fn script_files(&self) -> Result<Vec<(String, String)>, String> {
        self.config.load_scripts().map_err(|e| e.to_string())
    }

    pub fn profile_store(&self) -> ProfileStore {
        ProfileStore { config: self.config.clone(), engine: Some(self.engine.clone()) }
    }

    /// Blocking. Reuse this reader for all refreshes to retain the transport threads and identities.
    pub fn refresh(&self) -> Inventory {
        self.refresh_device(None)
    }

    pub fn refresh_device(&self, device: Option<&str>) -> Inventory {
        let start = std::time::Instant::now();
        let readings = self.devices.scan(device);
        self.engine.learn(&readings, start);
        self.cached()
    }

    /// The engine already scanned after an external profile change.
    pub fn cached(&self) -> Inventory {
        let devices = self.devices.last_read_by_address();
        let mut settings = self.config.load_settings();
        settings.units = self.devices.units();
        let mut errors = Vec::new();
        if let Some(UnreadableSettings { kept, message }) = self.engine.routing.unreadable_settings() {
            errors.push(format!("Réglages illisibles, remis par défaut.\nFichier gardé : {kept}\n{message}"));
        }
        let profiles = self.config.load_profiles().unwrap_or_else(|e| {
            errors.push(e.to_string());
            Profiles::default()
        });
        let mut inventory = Inventory::from_parts(devices, settings, profiles);
        inventory.active = self.engine.routing.active_id();
        inventory.errors.extend(errors);
        inventory
    }
}

// Two silent receivers can both inherit the last serial on their shared connection, notably
// when settings predate USB locations. Never attribute a profile to an ambiguous receiver.
// Address IDs live only in this view and are replaced when the device identifies itself.
fn distinguish_receivers(mut readings: Vec<DeviceStatus>, known: &Units) -> Vec<DeviceStatus> {
    let mut counts = BTreeMap::new();
    for d in &readings {
        *counts.entry(d.connection.clone()).or_insert(0usize) += 1;
    }
    for d in &mut readings {
        if counts[&d.connection] >= 2 && d.location.is_some() && !known.confirmed(d) {
            d.id = d.address();
        }
    }
    units::once_each(readings)
}

impl Inventory {
    fn from_parts(devices: Vec<DeviceStatus>, mut settings: Settings, mut profiles: Profiles) -> Self {
        let devices = distinguish_receivers(devices, &settings.units);
        let originals = profiles.valid.clone();
        let units = settings.units.clone();
        for (connection, unit) in units.sole() {
            settings.rename_device(connection, unit);
            for profile in profiles.valid.values_mut() {
                profile.rename_device(&connection.into(), &unit.into());
            }
        }
        Self {
            devices,
            units,
            originals,
            switching: settings.devices,
            stick_tuning: settings.stick_tuning,
            device_names: settings.device_names,
            profiles: ordered_profiles(&profiles),
            active: settings
                .active_profile
                .filter(|id| profiles.valid.contains_key(id))
                .or_else(|| profiles.ids_by_name().first().map(|id| (*id).clone())),
            layer_names: settings.layer_names,
            errors: profiles.errors.into_iter().map(|e| format!("{} · {}", e.id, e.message)).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use neuron_core::{Action, Layer};

    #[test]
    fn ambiguous_receivers_are_visible_without_borrowing_a_serial() {
        let connection = "1532:00ab";
        let a = "razer:LEFT1234";
        let mut known = Units::default();
        known.met(a, connection, None);
        let receiver = |location| DeviceStatus {
            connection: connection.into(),
            location: Some(location),
            asleep: true,
            id: a.into(),
            ..Default::default()
        };
        let both = distinguish_receivers(vec![receiver(1), receiver(2)], &known);
        assert_eq!(both.len(), 2);
        assert!(both.iter().all(|d| d.id == d.address()));
        known.met(a, connection, Some(2));
        let one = distinguish_receivers(vec![receiver(1), receiver(2)], &known);
        assert_eq!(one[0].id, one[0].address());
        assert_eq!(one[1].id, a);
    }

    #[test]
    fn legacy_names_and_buttons_follow_only_unambiguous_units() {
        let connection = "1532:00ab";
        let a = "razer:LEFT1234";
        let b = "razer:RIGHT1234";
        let mut settings = Settings::default();
        settings.units.met(a, connection, Some(1));
        settings.device_names.insert(connection.into(), "Office".into());
        let mut profiles = Profiles::default();
        profiles.valid.insert(
            "default".into(),
            Profile {
                name: "Default".into(),
                layers: vec![Layer::new("base", "Base").bind(connection, "button:4", Action::Disabled)],
            },
        );
        let mouse = |id: &str| DeviceStatus {
            id: id.into(),
            connection: connection.into(),
            name: "Basilisk".into(),
            ..Default::default()
        };
        let single = Inventory::from_parts(vec![mouse(a)], settings.clone(), profiles.clone());
        assert_eq!(device_titles(&single.devices, &single.device_names), ["Office"]);
        assert_eq!(single.active.as_deref(), Some("default"));
        assert!(single.profiles[0].1.lookup(0, &a.into(), &"button:4".into()).is_some());

        settings.units.met(b, connection, Some(2));
        let twins = Inventory::from_parts(vec![mouse(a), mouse(b)], settings, profiles);
        let titles = device_titles(&twins.devices, &twins.device_names);
        assert_ne!(titles[0], titles[1]);
        for id in [a, b] {
            assert!(twins.profiles[0].1.lookup(0, &id.into(), &"button:4".into()).is_none());
        }
    }
}
