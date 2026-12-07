//! Buttons a device's neutral configuration sets on the device itself (`InputDef::onboard`). The
//! wheel tilts of the Razer mice send keys instead of a repeated sideways scroll, so that Neuron
//! sees when a tilt starts and ends; the button below the Naga's wheel sends a key instead of
//! switching the scroll mode. Neuron reads these buttons at each scan, and writes them only when
//! the user asks, after saving what they did so that it can be put back.

use std::thread;
use std::time::Duration;

use hidapi::HidApi;
use neuron_core::{DeviceModel, InputId};
use neuron_devices::razer::mapping::{Action, ButtonRecord, RECORD_LEN};
use neuron_devices::razer::report::{commands, decode};
use serde::Serialize;

use crate::config::Config;
use crate::razer::{Error, RazerControl};

type Record = [u8; RECORD_LEN];

/// One button the neutral configuration sets on the device, as it is now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupItem {
    pub input: InputId,
    /// The button already sends what the model expects.
    pub ready: bool,
    /// What the button does now: what it sends (`key:f18`, `button:4`), or what the device does
    /// itself (`scroll_left`, `scroll_mode`…), as `Action::describe` says.
    pub current: String,
}

/// A button to set: its input, its number on the device, and the action it needs.
struct Target {
    input: InputId,
    button: u8,
    action: Action,
}

fn targets(model: &DeviceModel) -> Vec<Target> {
    model
        .inputs
        .iter()
        .filter_map(|input| {
            Some(Target { input: input.id.clone(), button: input.onboard?, action: Action::sending(input.signal?)? })
        })
        .collect()
}

/// The onboard profile the device uses; the first one when the device does not say.
fn profile(control: &RazerControl) -> u8 {
    control
        .call(&commands::active_profile(), 1)
        .ok()
        .map(|reply| decode::active_profile(&reply))
        .filter(|profile| (1..=5).contains(profile))
        .unwrap_or(1)
}

fn read_record(control: &RazerControl, profile: u8, button: u8) -> Result<Record, Error> {
    let reply = control.call(&commands::button_mapping(profile, button), 1)?;
    let record: Record = reply.args[..RECORD_LEN].try_into().expect("a reply holds 80 bytes");
    // A late reply about another button answers the same command.
    if record[0] != profile || record[1] != button {
        return Err(Error::NoReply);
    }
    Ok(record)
}

/// Writes `record` and reads it back.
fn write_record(control: &RazerControl, record: &Record) -> Result<(), String> {
    let failed = |e: Error| format!("button {:#04x}: {e}", record[1]);
    control.call(&commands::set_button_mapping(record), 1).map_err(failed)?;
    thread::sleep(Duration::from_millis(40));
    let stored = read_record(control, record[0], record[1]).map_err(failed)?;
    if ButtonRecord::from_bytes(&stored).action != ButtonRecord::from_bytes(record).action {
        return Err(format!("button {:#04x} did not keep the new setting", record[1]));
    }
    Ok(())
}

/// The state of each button `model` sets on the device. A button that cannot be read is left out.
pub(crate) fn setup(control: &RazerControl, model: &DeviceModel) -> Vec<SetupItem> {
    let targets = targets(model);
    if targets.is_empty() {
        return Vec::new();
    }
    let profile = profile(control);
    targets
        .into_iter()
        .filter_map(|target| {
            let current = ButtonRecord::from_bytes(&read_record(control, profile, target.button).ok()?).action;
            Some(SetupItem { input: target.input, ready: current == target.action, current: current.describe() })
        })
        .collect()
}

/// Opens the control channel of the Razer device `device` (`1532:00e8`) and finds its model.
fn open<'m>(
    api: &HidApi,
    device: &str,
    models: &'m [(neuron_core::DeviceId, DeviceModel)],
) -> Result<(RazerControl, &'m DeviceModel), String> {
    let model = models.iter().find(|(id, _)| id.0 == device).map(|(_, model)| model);
    let model = model.ok_or_else(|| format!("{device}: no model"))?;
    let ids = device.split_once(':').and_then(|(vendor, product)| {
        Some((u16::from_str_radix(vendor, 16).ok()?, u16::from_str_radix(product, 16).ok()?))
    });
    let (vendor, product) = ids.ok_or_else(|| format!("{device}: not a device id"))?;
    match RazerControl::open(api, vendor, product) {
        Ok((_, None)) => Err(Error::Asleep.to_string()),
        Ok((control, Some(_))) => Ok((control, model)),
        Err(e) => Err(e.to_string()),
    }
}

/// Sets every button the model of `device` sets on the device. Before the first write, what the
/// buttons did is added to the backup in `config`, unless it is there already: a backup is never
/// replaced by Neuron's own settings.
pub(crate) fn prepare(
    api: &HidApi,
    device: &str,
    models: &[(neuron_core::DeviceId, DeviceModel)],
    config: &Config,
) -> Result<(), String> {
    let (control, model) = open(api, device, models)?;
    let profile = profile(&control);
    let mut backup = config.load_onboard_backup(device).map_err(|e| e.to_string())?;
    let mut writes = Vec::new();
    for target in targets(model) {
        let record = read_record(&control, profile, target.button).map_err(|e| e.to_string())?;
        if ButtonRecord::from_bytes(&record).action == target.action {
            continue;
        }
        if !backup.iter().any(|kept| kept[..2] == record[..2]) {
            backup.push(record);
        }
        writes.push(ButtonRecord::new(profile, target.button, target.action).to_bytes());
    }
    if writes.is_empty() {
        return Ok(());
    }
    config.save_onboard_backup(device, &backup).map_err(|e| e.to_string())?;
    writes.iter().try_for_each(|record| write_record(&control, record))
}

/// Puts back what the buttons of `device` did before Neuron set them, as the backup in `config`
/// keeps it, and forgets each one once it is back.
pub(crate) fn restore(
    api: &HidApi,
    device: &str,
    models: &[(neuron_core::DeviceId, DeviceModel)],
    config: &Config,
) -> Result<(), String> {
    let (control, _) = open(api, device, models)?;
    let mut backup = config.load_onboard_backup(device).map_err(|e| e.to_string())?;
    while let Some(record) = backup.first().copied() {
        write_record(&control, &record)?;
        backup.remove(0);
        config.save_onboard_backup(device, &backup).map_err(|e| e.to_string())?;
    }
    Ok(())
}
