//! The profiles in the memory of a Razer device whose model knows its buttons: those it holds and
//! the one in use, switching between them, and each button's record. The Razer mice hold up to
//! five profiles, all the user's.
//!
//! Neuron tells a button by what it sends in the profile in use (`SetupItem::signal`,
//! `DeviceModel::as_set`): a key or a mouse button set there is the button. A button that does
//! something itself there (a DPI step, a sideways scroll, a combination), or sends what another
//! button sends, reaches Neuron only once the profile makes it send a signal of its own: the
//! model's, which "Faire voir ce bouton à Neuron" writes (the wheel tilts send F13 and F16 instead
//! of a repeated sideways scroll, which never says when a tilt starts or ends).

use std::thread;
use std::time::Duration;

use hidapi::HidApi;
use std::collections::BTreeMap;

use neuron_core::{DeviceModel, InputId, Signal};
use neuron_devices::razer::mapping::{Action, ButtonRecord, RECORD_LEN};
use neuron_devices::razer::report::{Status, commands, decode};
use serde::Serialize;

use crate::razer::{Error, RazerControl};

pub(crate) type Record = [u8; RECORD_LEN];

/// A button the model knows the device's number of, as the profile in use sets it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupItem {
    pub input: InputId,
    /// What the button does: what it sends (`key:f18`, `button:4`), or what the device does itself
    /// (`scroll_left`, `scroll_mode`…), as `Action::describe` says; `unreadable` when the device
    /// did not answer.
    pub current: String,
    /// The action itself, which the page hands back with a request to make Neuron see the button:
    /// none when the device did not answer.
    pub action: Option<Action>,
    /// The signal Neuron tells the button by (`DeviceModel::as_set`): none when Neuron does not see
    /// it. The model's own when the device did not answer.
    pub signal: Option<Signal>,
    /// The input Neuron takes the button for, which sends the same signal.
    pub shares: Option<InputId>,
}

/// The profiles of a device whose model knows its buttons, or the layers of a Dygma keyboard
/// (`items` empty).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardStatus {
    /// How many profiles the device can hold.
    pub slots: u8,
    /// The slot of each profile the device holds.
    pub profiles: Vec<u8>,
    /// The slot of the profile in use.
    pub active: u8,
    /// The buttons the model knows the device's number of, as the profile in use sets them.
    pub items: Vec<SetupItem>,
}

impl OnboardStatus {
    /// What each button sends in the profile in use, for `DeviceModel::as_set`: the buttons the
    /// device did not answer about are left out.
    pub fn sends(&self) -> BTreeMap<InputId, Option<Signal>> {
        (self.items.iter()).filter(|item| item.action.is_some()).map(|item| (item.input.clone(), item.signal)).collect()
    }
}

/// (slots, the slot of each profile held, the slot in use).
pub(crate) fn read_profiles(control: &RazerControl) -> Result<(u8, Vec<u8>, u8), Error> {
    let (slots, profiles) = decode::profiles(&control.call(&commands::profiles(), 1)?);
    let active = decode::active_profile(&control.call(&commands::active_profile(), 1)?);
    Ok((slots, profiles, active))
}

/// The profile to switch to before deleting the one in `slot`: the first other one.
pub(crate) fn other_profile(profiles: &[u8], slot: u8) -> Option<u8> {
    profiles.iter().copied().find(|&profile| profile != slot)
}

pub(crate) fn set_active(control: &RazerControl, slot: u8) -> Result<(), String> {
    control.call(&commands::set_active_profile(slot), 1).map_err(|e| format!("profile {slot}: {e}"))?;
    match read_profiles(control) {
        Ok((_, _, active)) if active == slot => Ok(()),
        _ => Err(format!("the device did not switch to profile {slot}")),
    }
}

/// How a device's profiles hold what its buttons do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Keymap {
    /// A mouse's buttons, which the device lists (`02/84`): records read with `02/8C` and written
    /// with `02/0C`.
    Buttons,
    /// A keypad's keys (the Tartarus V2 Pro), which its model lists: records read with `02/8D`,
    /// and written with `02/12` along with an analog key's actuation and release points, as
    /// `02/92` reads them, or with `02/0D` for another key.
    Keys,
}

impl Keymap {
    /// How the Razer device with the product id `product_id` holds its buttons.
    pub(crate) fn of(product_id: u16) -> Keymap {
        if neuron_devices::razer::holds_keys(product_id) { Keymap::Keys } else { Keymap::Buttons }
    }
}

/// The record of `button` in `profile`, on the Hypershift layer or the normal one.
pub(crate) fn read_record_on(
    control: &RazerControl,
    keymap: Keymap,
    profile: u8,
    button: u8,
    hypershift: bool,
) -> Result<Record, Error> {
    let command = match keymap {
        Keymap::Buttons => commands::button_mapping_on(profile, button, hypershift),
        Keymap::Keys => commands::key_mapping(profile, button, hypershift),
    };
    // A keypad's reply names the layer, a mouse's does not (see `mapping`).
    let layer = |record: &Record| keymap == Keymap::Buttons || record[2] == u8::from(hypershift);
    // A late reply about another button answers the same command: ask again.
    for _ in 0..3 {
        let reply = control.call(&command, 1)?;
        let record: Record = reply.args[..RECORD_LEN].try_into().expect("a reply holds 80 bytes");
        if record[0] == profile && record[1] == button && layer(&record) {
            return Ok(record);
        }
    }
    Err(Error::NoReply)
}

/// The actuation and release points of a keypad's analog key, in the profile and on the layer of
/// `record`; `None` for a key without them, which answers "failed".
fn analog_points(control: &RazerControl, record: &Record) -> Result<Option<[u8; 2]>, Error> {
    let command = commands::analog_key_mapping(record[0], record[1], record[2] != 0);
    // A late reply about another key or layer answers the same command: ask again.
    for _ in 0..3 {
        match control.call(&command, 1) {
            Ok(reply) if reply.args[..3] == record[..3] => return Ok(Some([reply.args[3], reply.args[4]])),
            Ok(_) => {}
            Err(Error::Status(Status::Failed)) => return Ok(None),
            Err(e) => return Err(e),
        }
    }
    Err(Error::NoReply)
}

/// Writes `record`, on the layer its mode byte names, and checks that the device keeps its action,
/// and an analog key its points.
pub(crate) fn write_record(control: &RazerControl, keymap: Keymap, record: &Record) -> Result<(), String> {
    let failed = |e: Error| format!("button {:#04x}: {e}", record[1]);
    let mut record = *record;
    // A keypad holds Hypershift as type 0x11 where a mouse holds 0x0C (`Action::Hypershift`).
    if keymap == Keymap::Keys && record[3..] == [0x0C, 0x01, 0x01, 0, 0, 0, 0] {
        record[3] = 0x11;
    }
    let record = &record;
    let points = match keymap {
        Keymap::Buttons => None,
        Keymap::Keys => analog_points(control, record).map_err(failed)?,
    };
    let command = match (keymap, points) {
        (Keymap::Buttons, _) => commands::set_button_mapping(record),
        (Keymap::Keys, Some(points)) => commands::set_analog_key_mapping(record, points),
        (Keymap::Keys, None) => commands::set_key_mapping(record),
    };
    control.call(&command, 1).map_err(failed)?;
    thread::sleep(Duration::from_millis(40));
    let stored = read_record_on(control, keymap, record[0], record[1], record[2] != 0).map_err(failed)?;
    if ButtonRecord::from_bytes(&stored).action != ButtonRecord::from_bytes(record).action {
        return Err(format!("button {:#04x} did not keep the new setting", record[1]));
    }
    if points.is_some() && analog_points(control, record).map_err(failed)? != points {
        return Err(format!("key {:#04x} did not keep its actuation and release points", record[1]));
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

/// The profiles of the device, with its buttons as the profile in use sets them. None for a device
/// whose model knows none of its buttons.
pub(crate) fn status(control: &RazerControl, model: &DeviceModel, keymap: Keymap) -> Option<OnboardStatus> {
    if model.inputs.iter().all(|input| input.button.is_none()) {
        return None;
    }
    let (slots, profiles, active) = read_profiles(control).ok()?;
    let items = items(model, |button| read_record_on(control, keymap, active, button, false).map_err(text));
    Some(OnboardStatus { slots, profiles, active, items })
}

/// The buttons `model` knows the device's number of, as the profile in use sets them: `read` gives
/// a button's record there, on the normal layer.
pub(crate) fn items(model: &DeviceModel, mut read: impl FnMut(u8) -> Result<Record, String>) -> Vec<SetupItem> {
    let actions: Vec<(InputId, Option<Action>)> = (model.inputs.iter())
        .filter_map(|input| {
            Some((input.id.clone(), read(input.button?).ok().map(|r| ButtonRecord::from_bytes(&r).action)))
        })
        .collect();
    let sends =
        (actions.iter()).filter_map(|(input, action)| Some((input.clone(), action.as_ref()?.signal()))).collect();
    let set = model.as_set(&sends);
    (actions.into_iter())
        .map(|(input, action)| {
            let signal = set.input(&input).and_then(|def| def.signal);
            let sent = action.as_ref().and_then(Action::signal);
            let shares = sent.filter(|_| signal.is_none()).map(|sent| set.input_for(sent));
            let current = action.as_ref().map_or_else(|| "unreadable".into(), Action::describe);
            SetupItem { input, current, action, signal, shares }
        })
        .collect()
}

/// The USB vendor and product ids of `device` (`1532:00e8`).
pub(crate) fn ids(device: &str) -> Result<(u16, u16), String> {
    let ids = device.split_once(':').and_then(|(vendor, product)| {
        Some((u16::from_str_radix(vendor, 16).ok()?, u16::from_str_radix(product, 16).ok()?))
    });
    ids.ok_or_else(|| format!("{device}: not a device id"))
}

/// Opens the control channel of the Razer device `device` (`1532:00e8`).
pub(crate) fn open(api: &HidApi, device: &str) -> Result<RazerControl, String> {
    let (vendor, product) = ids(device)?;
    match RazerControl::open(api, vendor, product) {
        Ok((_, None)) => Err(Error::Asleep.to_string()),
        Ok((control, Some(_))) => Ok(control),
        Err(e) => Err(e.to_string()),
    }
}

pub(crate) fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_deleted_in_use_gives_way_to_another_one() {
        assert_eq!(other_profile(&[1, 3, 5], 5), Some(1));
        assert_eq!(other_profile(&[1, 3, 5], 1), Some(3));
        assert_eq!(other_profile(&[5], 5), None);
    }

    /// The maintainer's Basilisk V3 Pro over Bluetooth, profile 2, on 2026-12-11.
    #[test]
    fn each_button_is_told_by_what_it_sends_in_the_profile_in_use() {
        let models = neuron_devices::models::builtin();
        let model = &models.iter().find(|(id, _)| id.0 == "068e:00ac").unwrap().1;
        let record = |text: &str| -> Record {
            let bytes: Vec<u8> = text.split(' ').map(|b| u8::from_str_radix(b, 16).unwrap()).collect();
            bytes.try_into().unwrap()
        };
        let items = items(model, |button| match button {
            // The scroll mode button set to Q, the DPI button to mouse button 4, as the back button.
            0x6a => Ok(record("02 6a 00 02 02 00 14 00 00 00")),
            0x60 => Ok(record("02 60 00 01 01 04 00 00 00 00")),
            // The left tilt scrolls sideways; the trigger did not answer.
            0x34 => Ok(record("02 34 01 0e 03 68 00 14 00 00")),
            0x0f => Err("no reply".into()),
            // The others send what the model gives them.
            0x09 | 0x0a | 1..=5 => Ok(record(&format!("02 {button:02x} 00 01 01 {button:02x} 00 00 00 00"))),
            _ => Ok(record(&format!("02 {button:02x} 00 00 01 00 00 00 00 00"))),
        });
        let item = |input: &str| items.iter().find(|item| item.input == InputId::from(input)).unwrap();
        let q = Signal::Key(neuron_core::Key::from_name("q").unwrap());
        assert_eq!((item("scroll_mode").signal, &item("scroll_mode").shares), (Some(q), &None));
        assert_eq!(item("back").signal, Some(Signal::Button(4)));
        assert_eq!((item("dpi_cycle").signal, &item("dpi_cycle").shares), (None, &Some("back".into())));
        assert_eq!((item("tilt_left").signal, &item("tilt_left").shares), (None, &None));
        assert_eq!(item("tilt_left").current, "scroll_left");
        assert_eq!(item("wheel_up").signal, Some(Signal::Wheel(neuron_core::Cardinal::Up)));
        // Not read: the model's signal, which `sends` leaves out.
        assert_eq!((item("trigger").current.as_str(), item("trigger").action.as_ref()), ("unreadable", None));
        assert_eq!(items.len(), 13, "every button the model numbers");
        let status = OnboardStatus { slots: 5, profiles: vec![1, 2], active: 2, items: items.clone() };
        assert!(!status.sends().contains_key(&InputId::from("trigger")));
        assert_eq!(model.as_set(&status.sends()).input_for(q), InputId::from("scroll_mode"));
    }
}
