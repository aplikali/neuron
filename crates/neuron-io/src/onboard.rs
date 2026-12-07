//! Buttons a device's neutral configuration sets on the device itself (`InputDef::onboard`). The
//! wheel tilts of the Razer mice send keys instead of a repeated sideways scroll, so that Neuron
//! sees when a tilt starts and ends; the button below the Naga's wheel sends a key instead of
//! switching the scroll mode. Neuron reads these buttons at each scan, and writes them only when
//! the user asks, after saving what they did so that it can be put back.

use std::thread;
use std::time::Duration;

use hidapi::HidApi;
use neuron_core::{DeviceModel, InputId};
use neuron_devices::razer::mapping::{Action, ButtonRecord, RECORD_LEN, naga_v3_pro};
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
    /// itself (`scroll_left`, `scroll_mode`…), as `Action::describe` says; `unreadable` when the
    /// device did not answer.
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
    // A late reply about another button answers the same command: ask again.
    for _ in 0..3 {
        let reply = control.call(&commands::button_mapping(profile, button), 1)?;
        let record: Record = reply.args[..RECORD_LEN].try_into().expect("a reply holds 80 bytes");
        if record[0] == profile && record[1] == button {
            return Ok(record);
        }
    }
    Err(Error::NoReply)
}

/// Writes `record` and returns what the device then holds for that button.
fn write_record(control: &RazerControl, record: &Record) -> Result<Record, String> {
    // The primary button is never written: a wrong mapping would leave no way to click.
    if record[1] == naga_v3_pro::LEFT_CLICK {
        return Err("Neuron never changes the primary button".into());
    }
    let failed = |e: Error| format!("button {:#04x}: {e}", record[1]);
    control.call(&commands::set_button_mapping(record), 1).map_err(failed)?;
    thread::sleep(Duration::from_millis(40));
    read_record(control, record[0], record[1]).map_err(failed)
}

fn not_kept(record: &Record) -> String {
    format!("button {:#04x} did not keep the new setting", record[1])
}

/// The state of each button `model` sets on the device.
pub(crate) fn setup(control: &RazerControl, model: &DeviceModel) -> Vec<SetupItem> {
    let targets = targets(model);
    if targets.is_empty() {
        return Vec::new();
    }
    let profile = profile(control);
    targets
        .into_iter()
        .map(|target| match read_record(control, profile, target.button) {
            Ok(record) => {
                let current = ButtonRecord::from_bytes(&record).action;
                SetupItem { input: target.input, ready: current == target.action, current: current.describe() }
            }
            Err(_) => SetupItem { input: target.input, ready: false, current: "unreadable".into() },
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
    for record in &writes {
        let stored = write_record(&control, record)?;
        if ButtonRecord::from_bytes(&stored).action != ButtonRecord::from_bytes(record).action {
            return Err(not_kept(record));
        }
    }
    Ok(())
}

/// Puts back what the buttons of `device` did before Neuron set them, as the backup in `config`
/// keeps it, and forgets each one once the device holds it again.
pub(crate) fn restore(
    api: &HidApi,
    device: &str,
    models: &[(neuron_core::DeviceId, DeviceModel)],
    config: &Config,
) -> Result<(), String> {
    let (control, model) = open(api, device, models)?;
    let mut backup = config.load_onboard_backup(device).map_err(|e| e.to_string())?;
    // Only buttons the model sets are written back, whatever the file holds.
    let buttons: Vec<u8> = model.inputs.iter().filter_map(|input| input.onboard).collect();
    if let Some(record) = backup.iter().find(|record| !(1..=5).contains(&record[0]) || !buttons.contains(&record[1])) {
        return Err(format!("the backup holds a record Neuron does not set: {record:02x?}"));
    }
    while let Some(record) = backup.first().copied() {
        // Byte 2 of a read is a property of the button, but in a write it picks the layer: the
        // original goes back to the normal layer, where it was read, and the rest must match.
        let mut write = record;
        write[2] = 0;
        let stored = write_record(&control, &write)?;
        if stored[..2] != record[..2] || stored[3..] != record[3..] {
            return Err(not_kept(&record));
        }
        backup.remove(0);
        config.save_onboard_backup(device, &backup).map_err(|e| e.to_string())?;
    }
    Ok(())
}
