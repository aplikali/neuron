//! Neuron's own profile in the memory of a device whose model sets buttons on the device itself
//! (`InputDef::onboard`). The Razer mice hold up to five profiles. Neuron takes the last slot and
//! leaves the others alone: in its profile, each such button sends a key of its own, so that
//! Neuron sees it (the wheel tilts send F13 and F16 instead of a repeated sideways scroll, which
//! never says when a tilt starts or ends). Neuron creates its profile only when the user asks,
//! uses it while it runs, and puts back the profile the device used before when it quits.

use std::thread;
use std::time::Duration;

use hidapi::HidApi;
use neuron_core::{DeviceId, DeviceModel, InputId, Signal};
use neuron_devices::razer::mapping::{Action, ButtonRecord, RECORD_LEN, naga_v3_pro};
use neuron_devices::razer::report::{commands, decode};
use serde::Serialize;

use crate::config::{Config, OnboardProfile};
use crate::razer::{Error, RazerControl};

type Record = [u8; RECORD_LEN];

/// One button Neuron's profile sets, as it is now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupItem {
    pub input: InputId,
    /// The button sends what the model expects.
    pub ready: bool,
    /// What the button does: what it sends (`key:f18`, `button:4`), or what the device does itself
    /// (`scroll_left`, `scroll_mode`…), as `Action::describe` says; `unreadable` when the device
    /// did not answer.
    pub current: String,
    /// What the input stood for, named as `current` is, for a keyboard key Neuron's layer tells
    /// apart from another one: what it does on the keyboard's default layer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// The key it sends in Neuron's layer, for such a key: the app has no model for the keyboard
    /// until the layer is written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sends: Option<Signal>,
}

/// The profiles of a device whose model sets buttons on the device itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardStatus {
    /// How many profiles the device can hold: Neuron's goes in the last slot.
    pub slots: u8,
    /// The slot of each profile the device holds.
    pub profiles: Vec<u8>,
    /// The slot of the profile in use.
    pub active: u8,
    /// The profile in the last slot is Neuron's, as the configuration folder records it.
    pub owned: bool,
    /// The buttons Neuron's profile sets, as they are in the profile in use.
    pub items: Vec<SetupItem>,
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

/// (slots, the slot of each profile held, the slot in use).
fn read_profiles(control: &RazerControl) -> Result<(u8, Vec<u8>, u8), Error> {
    let (slots, profiles) = decode::profiles(&control.call(&commands::profiles(), 1)?);
    let active = decode::active_profile(&control.call(&commands::active_profile(), 1)?);
    Ok((slots, profiles, active))
}

/// The profile to go back to when Neuron leaves its own: the one used before, if the device still
/// holds it, else the first other one.
fn way_back(previous: Option<u8>, profiles: &[u8], slot: u8) -> Option<u8> {
    previous
        .filter(|profile| *profile != slot && profiles.contains(profile))
        .or_else(|| profiles.iter().copied().find(|&profile| profile != slot))
}

fn set_active(control: &RazerControl, slot: u8) -> Result<(), String> {
    control.call(&commands::set_active_profile(slot), 1).map_err(|e| format!("profile {slot}: {e}"))?;
    match read_profiles(control) {
        Ok((_, _, active)) if active == slot => Ok(()),
        _ => Err(format!("the device did not switch to profile {slot}")),
    }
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

/// Writes `record` and checks that the device keeps its action.
fn write_record(control: &RazerControl, record: &Record) -> Result<(), String> {
    // The primary button is never written: a wrong mapping would leave no way to click.
    if record[1] == naga_v3_pro::LEFT_CLICK {
        return Err("Neuron never changes the primary button".into());
    }
    let failed = |e: Error| format!("button {:#04x}: {e}", record[1]);
    control.call(&commands::set_button_mapping(record), 1).map_err(failed)?;
    thread::sleep(Duration::from_millis(40));
    let stored = read_record(control, record[0], record[1]).map_err(failed)?;
    if ButtonRecord::from_bytes(&stored).action != ButtonRecord::from_bytes(record).action {
        return Err(format!("button {:#04x} did not keep the new setting", record[1]));
    }
    Ok(())
}

/// The DPI stages of `profile`, as `dpi_stages` reads them: `[profile, active stage, count,
/// 7 bytes per stage…]`.
pub(crate) fn read_dpi_stages(control: &RazerControl, profile: u8) -> Result<Vec<u8>, String> {
    // A late reply about another profile answers the same command: ask again.
    for _ in 0..3 {
        let reply = control.call(&commands::dpi_stages(profile), 1).map_err(|e| format!("DPI stages: {e}"))?;
        let (stage, count) = (reply.args[1], reply.args[2]);
        if reply.args[0] != profile {
            continue;
        }
        if !(1..=5).contains(&count) || !(1..=count).contains(&stage) {
            return Err(format!("profile {profile}: {count} DPI stages, stage {stage} in use"));
        }
        return Ok(reply.args[..3 + usize::from(count) * 7].to_vec());
    }
    Err(format!("profile {profile}: no DPI stages"))
}

/// Gives `profile` the DPI stages `table`, read from it or from another profile.
pub(crate) fn write_dpi_stages(control: &RazerControl, profile: u8, mut table: Vec<u8>) -> Result<(), String> {
    table[0] = profile;
    control.call(&commands::set_dpi_stages(&table), 1).map_err(|e| format!("DPI stages: {e}"))?;
    if read_dpi_stages(control, profile)? != table {
        return Err("the device did not keep the DPI stages".into());
    }
    Ok(())
}

/// Writes the buttons of Neuron's profile in `slot` that do not send their key yet.
fn write_buttons(control: &RazerControl, slot: u8, model: &DeviceModel) -> Result<(), String> {
    for target in targets(model) {
        let record = read_record(control, slot, target.button).map_err(text)?;
        if ButtonRecord::from_bytes(&record).action != target.action {
            write_record(control, &ButtonRecord::new(slot, target.button, target.action).to_bytes())?;
        }
    }
    Ok(())
}

/// Whether the profile in `slot` still looks like Neuron's: one of its buttons sends Neuron's key.
/// A profile made in that slot by other software since is not Neuron's to change or delete. Mouse
/// buttons do not count: back and forward are common settings, Neuron's keys are not.
fn holds_neuron_buttons(control: &RazerControl, slot: u8, model: &DeviceModel) -> bool {
    targets(model).iter().filter(|target| matches!(target.action, Action::Key { .. })).any(|target| {
        read_record(control, slot, target.button)
            .is_ok_and(|record| ButtonRecord::from_bytes(&record).action == target.action)
    })
}

/// The profiles of the device, with the buttons `model` sets as they are in the profile in use.
pub(crate) fn status(control: &RazerControl, model: &DeviceModel) -> Option<OnboardStatus> {
    let targets = targets(model);
    if targets.is_empty() {
        return None;
    }
    let (slots, profiles, active) = read_profiles(control).ok()?;
    let items = targets
        .into_iter()
        .map(|target| match read_record(control, active, target.button) {
            Ok(record) => {
                let current = ButtonRecord::from_bytes(&record).action;
                SetupItem {
                    input: target.input,
                    ready: current == target.action,
                    current: current.describe(),
                    role: None,
                    sends: None,
                }
            }
            Err(_) => {
                SetupItem { input: target.input, ready: false, current: "unreadable".into(), role: None, sends: None }
            }
        })
        .collect();
    Some(OnboardStatus { slots, profiles, active, owned: false, items })
}

/// The USB vendor and product ids of `device` (`1532:00e8`).
pub(crate) fn ids(device: &str) -> Result<(u16, u16), String> {
    let ids = device.split_once(':').and_then(|(vendor, product)| {
        Some((u16::from_str_radix(vendor, 16).ok()?, u16::from_str_radix(product, 16).ok()?))
    });
    ids.ok_or_else(|| format!("{device}: not a device id"))
}

/// Opens the control channel of the Razer device `device` (`1532:00e8`).
fn open(api: &HidApi, device: &str) -> Result<RazerControl, String> {
    let (vendor, product) = ids(device)?;
    match RazerControl::open(api, vendor, product) {
        Ok((_, None)) => Err(Error::Asleep.to_string()),
        Ok((control, Some(_))) => Ok(control),
        Err(e) => Err(e.to_string()),
    }
}

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn model_of<'m>(models: &'m [(DeviceId, DeviceModel)], device: &str) -> Result<&'m DeviceModel, String> {
    models.iter().find(|(id, _)| id.0 == device).map(|(_, model)| model).ok_or_else(|| format!("{device}: no model"))
}

/// Creates Neuron's profile in the last slot of `device`, or brings it up to date, and switches
/// the device to it. A profile in that slot that is not Neuron's is replaced only with `replace`.
pub(crate) fn prepare(
    api: &HidApi,
    device: &str,
    models: &[(DeviceId, DeviceModel)],
    config: &Config,
    replace: bool,
) -> Result<(), String> {
    let model = model_of(models, device)?;
    let control = open(api, device)?;
    let (slot, profiles, active) = read_profiles(&control).map_err(text)?;
    let held = profiles.contains(&slot);
    let recorded = config.load_onboard_profile(device).map_err(text)?.is_some_and(|kept| kept.slot == slot);
    if held && recorded && holds_neuron_buttons(&control, slot, model) {
        write_buttons(&control, slot, model)?;
        return switch_to(&control, device, model, config);
    }
    if held && !replace {
        return Err(format!("profile {slot} is not Neuron's"));
    }
    // The pointer speed in use, read before anything changes: from the volatile copy of the
    // profile in use, whose stage `dpi` actions may have moved.
    let dpi = read_dpi_stages(&control, commands::LIVE)?;
    let mut back = active;
    if held {
        // Deleting the profile in use would make the device pick another one: pick it first.
        if active == slot {
            back = way_back(None, &profiles, slot).ok_or("the device holds no other profile")?;
            set_active(&control, back)?;
        }
        control.call(&commands::delete_profile(slot), 1).map_err(|e| format!("profile {slot}: {e}"))?;
    }
    control.call(&commands::create_profile(slot), 1).map_err(|e| format!("profile {slot}: {e}"))?;
    if !read_profiles(&control).map_err(text)?.1.contains(&slot) {
        return Err(format!("the device did not create profile {slot}"));
    }
    write_dpi_stages(&control, slot, dpi)?;
    write_buttons(&control, slot, model)?;
    // Recorded once complete: after a failure, the next attempt starts over.
    config
        .save_onboard_profile(device, Some(OnboardProfile { slot, previous: Some(back), model: None, layer: None }))
        .map_err(text)?;
    switch_to(&control, device, model, config)
}

/// Switches the device to Neuron's profile, remembering the profile it used. A profile that no
/// longer looks like Neuron's is forgotten instead.
fn switch_to(control: &RazerControl, device: &str, model: &DeviceModel, config: &Config) -> Result<(), String> {
    let Some(mut kept) = config.load_onboard_profile(device).map_err(text)? else { return Ok(()) };
    let (_, profiles, active) = read_profiles(control).map_err(text)?;
    if active == kept.slot && holds_neuron_buttons(control, kept.slot, model) {
        return Ok(());
    }
    if !profiles.contains(&kept.slot) || !holds_neuron_buttons(control, kept.slot, model) {
        return config.save_onboard_profile(device, None).map_err(text);
    }
    kept.previous = Some(active);
    let slot = kept.slot;
    config.save_onboard_profile(device, Some(kept)).map_err(text)?;
    set_active(control, slot)
}

/// Switches `device` to Neuron's profile, if it holds one.
pub(crate) fn enter(
    api: &HidApi,
    device: &str,
    models: &[(DeviceId, DeviceModel)],
    config: &Config,
) -> Result<(), String> {
    if config.load_onboard_profile(device).map_err(text)?.is_none() {
        return Ok(());
    }
    switch_to(&open(api, device)?, device, model_of(models, device)?, config)
}

/// Switches `device` back to the profile it used before Neuron's, unless the user picked another
/// one since.
pub(crate) fn leave(api: &HidApi, device: &str, config: &Config) -> Result<(), String> {
    let Some(kept) = config.load_onboard_profile(device).map_err(text)? else { return Ok(()) };
    let control = open(api, device)?;
    let (_, profiles, active) = read_profiles(&control).map_err(text)?;
    if active != kept.slot {
        return Ok(());
    }
    let back = way_back(kept.previous, &profiles, kept.slot).ok_or("the device holds no other profile")?;
    set_active(&control, back)
}

/// The profile `device` uses, for a mouse switched when routing starts (`config::Switching`).
pub(crate) fn active_profile(api: &HidApi, device: &str) -> Result<u8, String> {
    let control = crate::dpi::open(api, device)?;
    read_profiles(&control).map(|(_, _, active)| active).map_err(text)
}

/// Puts the profile `profile` of `device` in use, for a `profile` command
/// (`DeviceCommand::Profile`) or when routing starts or stops (`config::Switching`), only while
/// the device uses the profile `from`, if given. Returns the profile it used, or `None` when it
/// used another one than `from`. A mouse the press just woke up gets the same tries as for a DPI
/// command.
pub(crate) fn use_profile(api: &HidApi, device: &str, profile: u8, from: Option<u8>) -> Result<Option<u8>, String> {
    let control = crate::dpi::open(api, device)?;
    let (_, profiles, active) = read_profiles(&control).map_err(text)?;
    if from.is_some_and(|from| from != active) {
        return Ok(None);
    }
    if !profiles.contains(&profile) {
        return Err(format!("the device holds no profile {profile}"));
    }
    if active != profile {
        set_active(&control, profile)?;
    }
    Ok(Some(active))
}

/// Deletes Neuron's profile from `device`, after switching back to the profile used before.
pub(crate) fn remove(
    api: &HidApi,
    device: &str,
    models: &[(DeviceId, DeviceModel)],
    config: &Config,
) -> Result<(), String> {
    let Some(kept) = config.load_onboard_profile(device).map_err(text)? else { return Ok(()) };
    let model = model_of(models, device)?;
    leave(api, device, config)?;
    let control = open(api, device)?;
    let (_, profiles, active) = read_profiles(&control).map_err(text)?;
    if profiles.contains(&kept.slot) {
        if !holds_neuron_buttons(&control, kept.slot, model) {
            config.save_onboard_profile(device, None).map_err(text)?;
            return Err(format!("profile {} is no longer Neuron's: it stays", kept.slot));
        }
        if active == kept.slot {
            return Err("the device still uses Neuron's profile".into());
        }
        control.call(&commands::delete_profile(kept.slot), 1).map_err(|e| format!("profile {}: {e}", kept.slot))?;
        if read_profiles(&control).map_err(text)?.1.contains(&kept.slot) {
            return Err(format!("the device did not delete profile {}", kept.slot));
        }
    }
    config.save_onboard_profile(device, None).map_err(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neuron_leaves_its_profile_for_the_one_used_before() {
        // The Basilisk holds profiles 1, 3 and Neuron's 5.
        assert_eq!(way_back(Some(3), &[1, 3, 5], 5), Some(3));
        // The profile used before was deleted since, or never known: the first other one.
        assert_eq!(way_back(Some(2), &[1, 3, 5], 5), Some(1));
        assert_eq!(way_back(None, &[1, 3, 5], 5), Some(1));
        assert_eq!(way_back(Some(5), &[3, 5], 5), Some(3));
        assert_eq!(way_back(None, &[5], 5), None);
    }
}
