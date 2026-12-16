//! Application state independent of the window toolkit.
mod hardware;
mod inventory;
pub use hardware::{HardwareCommand, StoredActions};
mod engine;
mod profiles;
mod tartarus;
pub use engine::{Change, Engine};
pub use tartarus::tartarus_action_available;
pub mod changes;
pub mod remote;
pub use profiles::ProfileStore;
pub mod routing;
pub use inventory::{Inventory, Reader};
use neuron_core::Profile;
use neuron_core::{DeviceId, DeviceModel};
pub use neuron_io::onboard::seen as observable;
pub use neuron_io::{ButtonActions, ButtonChange, DeviceKind, DeviceStatus, KeyChange, OnboardStatus};
use neuron_io::{
    Units,
    config::{ProfileId, Profiles},
};
use std::collections::BTreeMap;

fn ordered_profiles(profiles: &Profiles) -> Vec<(ProfileId, Profile)> {
    profiles.ids_by_name().into_iter().map(|id| (id.clone(), profiles.valid[id].clone())).collect()
}

fn unit_models(builtin: &[(DeviceId, DeviceModel)], units: &Units) -> Vec<(DeviceId, DeviceModel)> {
    let mut models = builtin.to_vec();
    for met in units.iter() {
        let unit = DeviceId::new(met.unit.clone());
        let model = builtin.iter().find(|(id, _)| id.0 == met.connection).map(|(_, model)| model);
        if let Some(model) = model
            && !models.iter().any(|(id, _)| id == &unit)
        {
            models.push((unit, model.clone()));
        }
    }
    models
}

/// Preserve custom names, disambiguating identical units by their shortest useful serial suffix.
pub fn device_titles(devices: &[DeviceStatus], given: &BTreeMap<String, String>) -> Vec<String> {
    distinct_device_titles(devices.iter().map(|d| (d.id.as_str(), given.get(&d.id).unwrap_or(&d.name).as_str())))
}

/// Recompute ambiguity suffixes from the current names without rereading the hardware.
pub fn distinct_device_titles<'a>(devices: impl Iterator<Item = (&'a str, &'a str)>) -> Vec<String> {
    let devices: Vec<_> = devices.collect();
    devices
        .iter()
        .map(|&(id, title)| {
            let twins: Vec<&str> = devices
                .iter()
                .filter(|&&(other, other_title)| other_title == title && other != id)
                .map(|&(other, _)| other.strip_prefix("razer:").unwrap_or(other))
                .collect();
            match id.strip_prefix("razer:").filter(|_| !twins.is_empty()) {
                Some(serial) => format!("{title} · {}", serial_end(serial, &twins)),
                None => title.to_owned(),
            }
        })
        .collect()
}
/// The end of `serial` that tells it from `others`: its last four characters, more when another one
/// ends the same. Hand-edited profiles can also contain non-ASCII identifiers.
pub fn serial_end<'a>(serial: &'a str, others: &[&str]) -> &'a str {
    let shared = others
        .iter()
        .map(|other| serial.chars().rev().zip(other.chars().rev()).take_while(|(a, b)| a == b).count())
        .max()
        .unwrap_or(0);
    let start = serial.char_indices().rev().nth(shared.max(3)).map_or(0, |(i, _)| i);
    &serial[start..]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_devices_of_one_name_are_told_apart_by_the_end_of_their_serial_numbers() {
        assert_eq!(serial_end("PM2524H29500804", &["PM2414H26300793"]), "0804");
        assert_eq!(serial_end("PM2524H29500804", &["PM2414H26310804"]), "00804");
        assert_eq!(serial_end("AB1", &["CD1"]), "AB1");
        assert_eq!(serial_end("dé123", &[]), "é123");
    }
}
