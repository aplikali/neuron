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

use neuron_core::{DeviceModel, InputDef, InputId, Sends, Signal};
use neuron_devices::razer::mapping::{Action, ButtonRecord, RECORD_LEN};
use neuron_devices::razer::report::{Command, Reply, Status, commands, decode};
use neuron_devices::razer::tartarus;
use serde::Serialize;

use crate::razer::{Error, RazerControl};
use crate::razer_buttons::{self, ButtonActions};
use crate::units;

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
    /// Another input that sends the same signal, at times at least: the one Neuron takes the
    /// button for, if any.
    pub shares: Option<InputId>,
    /// "Faire voir ce bouton à Neuron" can make the button send the model's signal (`reveal`).
    pub revealable: bool,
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
    /// What each button does in the profile in use, on both layers, as the device page reads a
    /// profile (`razer_buttons::read`): the page shows it without asking the device again. Empty
    /// when a button did not answer, and on a keyboard.
    pub buttons: Vec<ButtonActions>,
}

impl OnboardStatus {
    /// The signal Neuron tells each button by in the profile in use, for `DeviceModel::as_set`:
    /// the buttons the device did not answer about are left out.
    pub fn sends(&self) -> BTreeMap<InputId, Sends> {
        (self.items.iter())
            .filter(|item| item.action.is_some())
            .map(|item| (item.input.clone(), Sends::from(item.signal)))
            .collect()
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
pub(crate) fn analog_points(control: &RazerControl, record: &Record) -> Result<Option<[u8; 2]>, Error> {
    read_analog_points([record[0], record[1], record[2]], |command| control.call(command, 1))
}

pub(crate) fn read_analog_points(
    header: [u8; 3],
    mut call: impl FnMut(&Command) -> Result<Reply, Error>,
) -> Result<Option<[u8; 2]>, Error> {
    let command = commands::analog_key_mapping(header[0], header[1], header[2] != 0);
    // A late reply about another key or layer answers the same command: ask again.
    for _ in 0..3 {
        match call(&command) {
            Ok(reply) if reply.args[..3] == header => return Ok(Some([reply.args[3], reply.args[4]])),
            Ok(_) => {}
            Err(Error::Status(Status::Failed)) => return Ok(None),
            Err(e) => return Err(e),
        }
    }
    Err(Error::NoReply)
}

pub(crate) fn live_keymap(control: &RazerControl) -> Option<u8> {
    let reply = control.call(&tartarus::selected(commands::LIVE), 0).ok()?;
    tartarus::selection(commands::LIVE, reply.payload()?)
}

pub(crate) fn check_keymap(control: &RazerControl, profile: u8, keymap: u8) -> Result<(), String> {
    if !tartarus::matches_live(profile, keymap, |c| Some(control.call(&c, 0).ok()?.payload()?.to_vec())) {
        return Err("Profil ou disposition du Tartarus modifiés ou illisibles. Actualise avec ⌘R.".into());
    }
    Ok(())
}

// A physical keymap switch can leave 02/92 and keypad writes aimed at
// another keymap. Never copy those actuation points into the live one.
pub(crate) fn check_editing_keymap(control: &RazerControl, profile: u8, keymap: u8) -> Result<(), String> {
    check_keymap(control, profile, keymap)?;
    if tartarus::editing_keymap(|c| Some(control.call(&c, 0).ok()?.payload()?.to_vec())) != Some(keymap) {
        return Err("Disposition d’édition incertaine. Sélectionne une autre disposition dans Neuron puis reviens sur celle-ci avant d’enregistrer.".into());
    }
    Ok(())
}

/// Writes `record`, on the layer its mode byte names, and checks that the device keeps its action,
/// and an analog key its points.
pub(crate) fn write_record(
    control: &RazerControl,
    keymap: Keymap,
    record: &Record,
    expected: Option<u8>,
) -> Result<(), String> {
    let failed = |e: Error| format!("button {:#04x}: {e}", record[1]);
    let mut record = *record;
    // A keypad holds Hypershift as type 0x11 where a mouse holds 0x0C (`Action::Hypershift`).
    if keymap == Keymap::Keys && record[3..] == [0x0C, 0x01, 0x01, 0, 0, 0, 0] {
        record[3] = 0x11;
    }
    let record = &record;
    if let Some(n) = expected {
        check_editing_keymap(control, record[0], n)?;
    }
    let points = match keymap {
        Keymap::Buttons => None,
        Keymap::Keys => analog_points(control, record).map_err(failed)?,
    };
    let command = match (keymap, points) {
        (Keymap::Buttons, _) => commands::set_button_mapping(record),
        (Keymap::Keys, Some(points)) => commands::set_analog_key_mapping(record, points),
        (Keymap::Keys, None) => commands::set_key_mapping(record),
    };
    if let Some(n) = expected {
        check_editing_keymap(control, record[0], n)?;
    }
    control.call(&command, u32::from(expected.is_none())).map_err(failed)?;
    thread::sleep(Duration::from_millis(40));
    let stored = read_record_on(control, keymap, record[0], record[1], record[2] != 0).map_err(failed)?;
    if ButtonRecord::from_bytes(&stored).action != ButtonRecord::from_bytes(record).action {
        return Err(format!("button {:#04x} did not keep the new setting", record[1]));
    }
    if points.is_some() && analog_points(control, record).map_err(failed)? != points {
        return Err(format!("key {:#04x} did not keep its actuation and release points", record[1]));
    }
    if let Some(n) = expected {
        check_editing_keymap(control, record[0], n)?;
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
    let known: Vec<u8> = model.inputs.iter().filter_map(|input| input.button).collect();
    if known.is_empty() {
        return None;
    }
    let (slots, profiles, active) = read_profiles(control).ok()?;
    // The buttons the device page reads (`razer_buttons::buttons`): those a mouse lists, a keypad's
    // its model's. Read along with the model's, which are usually the same.
    let listed = match keymap {
        Keymap::Keys => known.clone(),
        Keymap::Buttons => {
            control.call(&commands::buttons(), 1).map(|reply| decode::buttons(&reply)).unwrap_or_default()
        }
    };
    let mut buttons = known.clone();
    buttons.extend(listed.iter().filter(|button| !known.contains(button)));
    // Every button of one layer before the other's: a late reply about a button on one layer looks
    // the same as on the other (`razer_buttons::records`).
    let layer = |hypershift| -> BTreeMap<u8, Result<Record, String>> {
        let read = |button| read_record_on(control, keymap, active, button, hypershift).map_err(text);
        buttons.iter().map(|&button| (button, read(button))).collect()
    };
    let (normal, hypershift) = (layer(false), layer(true));
    let items = items(model, |button| {
        let normal = normal[&button].clone()?;
        Ok([normal, hypershift[&button].clone().unwrap_or(normal)])
    });
    // As `razer_buttons::records` reads them, which needs two buttons to tell the layers apart.
    let records: Option<Vec<(u8, [Record; 2])>> = (listed.len() >= 2)
        .then(|| {
            (listed.iter())
                .map(|button| Some((*button, [normal[button].clone().ok()?, hypershift[button].clone().ok()?])))
                .collect()
        })
        .flatten();
    let buttons = records.map(|records| razer_buttons::status(active, &records).buttons).unwrap_or_default();
    Some(OnboardStatus { slots, profiles, active, items, buttons })
}

/// The buttons `model` knows the device's number of, as the profile in use sets them: `read` gives
/// a button's records there, on the normal layer and on the Hypershift one.
pub(crate) fn items(model: &DeviceModel, mut read: impl FnMut(u8) -> Result<[Record; 2], String>) -> Vec<SetupItem> {
    let actions: Vec<(&InputDef, Option<[Action; 2]>)> = (model.inputs.iter())
        .filter_map(|input| {
            let records = read(input.button?).ok();
            Some((input, records.map(|layers| layers.map(|record| ButtonRecord::from_bytes(&record).action))))
        })
        .collect();
    let sends: BTreeMap<InputId, Sends> = (actions.iter())
        .filter_map(|(input, layers)| {
            let [normal, hypershift] = layers.as_ref()?;
            let also = [normal, hypershift].into_iter().flat_map(Action::signals).filter(seen).collect();
            Some((input.id.clone(), Sends { signal: normal.signal().filter(seen), also }))
        })
        .collect();
    let set = model.as_set(&sends);
    (actions.into_iter())
        .map(|(def, layers)| {
            let input = def.id.clone();
            let signal = set.input(&input).and_then(|def| def.signal);
            let action = layers.map(|[normal, _]| normal);
            let sent = action.as_ref().and_then(Action::signal).filter(seen);
            // The input Neuron takes the signal for, or else another one that sends it at times.
            let other = |sent: Signal| {
                Some(set.input_for(sent)).filter(|owner| *owner != InputId::from(sent)).or_else(|| {
                    (sends.iter())
                        .find(|(id, sends)| **id != input && (sends.signal == Some(sent) || sends.also.contains(&sent)))
                        .map(|(id, _)| id.clone())
                })
            };
            let shares = sent.filter(|_| signal.is_none()).and_then(other);
            let current = action.as_ref().map_or_else(|| "unreadable".into(), Action::describe);
            SetupItem { input, current, action, signal, shares, revealable: revealing(def).is_some() }
        })
        .collect()
}

/// Whether the event tap can see `signal`: a key it has a code for.
pub fn seen(signal: &Signal) -> bool {
    match signal {
        Signal::Key(key) => crate::input::keycode::code_for_key(*key).is_some(),
        _ => true,
    }
}

/// The action "Faire voir ce bouton à Neuron" writes on `input`, the model's signal: none for an
/// input that has no number on the device, or a signal no button can be set to send. The left
/// click is set in the device page, which warns first.
pub fn revealing(input: &InputDef) -> Option<(u8, Action)> {
    let signal = input.signal.filter(|signal| *signal != Signal::Button(1))?;
    Some((input.button?, Action::sending(signal)?))
}

/// The USB vendor and product ids of `device` (`1532:00e8`).
/// The vendor and product ids of the device at `device`, an address or a connection
/// (`units::address`).
pub(crate) fn ids(device: &str) -> Result<(u16, u16), String> {
    let ids = units::split_address(device).and_then(|(connection, _)| {
        let (vendor, product) = connection.split_once(':')?;
        Some((u16::from_str_radix(vendor, 16).ok()?, u16::from_str_radix(product, 16).ok()?))
    });
    ids.ok_or_else(|| format!("{device}: not a device id"))
}

/// Where the device at `device` is plugged in, when its address says (`units::address`).
pub(crate) fn location(device: &str) -> Option<u32> {
    units::split_address(device).and_then(|(_, location)| location)
}

/// Opens the control channel of the Razer device at `device` (`1532:00ab@02144140`).
pub(crate) fn open(api: &HidApi, device: &str) -> Result<RazerControl, String> {
    let (vendor, product) = ids(device)?;
    match RazerControl::open(api, vendor, product, location(device)) {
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

/// A successful read can rule out a switch before any write is attempted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileSwitch {
    /// The requested slot is now in use. Carries the previous slot.
    Selected(u8),
    /// The current slot differed from the one required for a restore.
    Skipped,
    /// The device reported its slots and the requested one was absent.
    Missing(u8),
}

impl ProfileSwitch {
    /// Explicit commands report a missing slot to their caller.
    pub(crate) fn checked(self) -> Result<Option<u8>, String> {
        match self {
            Self::Selected(previous) => Ok(Some(previous)),
            Self::Skipped => Ok(None),
            Self::Missing(slot) => Err(format!("the device holds no profile {slot}")),
        }
    }
}

/// USB and Bluetooth must agree on when an absent slot is conclusive.
pub(crate) fn select_profile(
    slots: u8,
    profiles: &[u8],
    active: u8,
    profile: u8,
    from: Option<u8>,
    activate: impl FnOnce(u8) -> Result<(), String>,
) -> Result<ProfileSwitch, String> {
    if from.is_some_and(|from| from != active) {
        return Ok(ProfileSwitch::Skipped);
    }
    if !profiles.contains(&profile) {
        if !profiles.contains(&active)
            || profiles.iter().enumerate().any(|(i, n)| !(1..=slots).contains(n) || profiles[..i].contains(n))
        {
            return Err("inconsistent onboard profile list".into());
        }
        return Ok(ProfileSwitch::Missing(profile));
    }
    if active != profile {
        activate(profile)?;
    }
    Ok(ProfileSwitch::Selected(active))
}

/// Puts the profile `profile` of `device` in use, for a `profile` command
/// (`DeviceCommand::Profile`) or when routing starts or stops (`config::Switching`), only while
/// the device uses the profile `from`, if given. A mouse the press just woke up gets the same
/// tries as for a DPI command.
pub(crate) fn use_profile(api: &HidApi, device: &str, profile: u8, from: Option<u8>) -> Result<ProfileSwitch, String> {
    let control = crate::dpi::open(api, device)?;
    let (slots, profiles, active) = read_profiles(&control).map_err(text)?;
    select_profile(slots, &profiles, active, profile, from, |slot| set_active(&control, slot))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_manual_profile_change_skips_restore_even_when_the_previous_slot_is_missing() {
        let result = select_profile(5, &[1, 3], 3, 2, Some(1), |_| panic!("unexpected write"));
        assert_eq!(result, Ok(ProfileSwitch::Skipped));
        assert_eq!(result.unwrap().checked(), Ok(None));
    }

    #[test]
    fn a_missing_profile_requires_a_consistent_read_and_never_writes() {
        let select = |held: &[u8]| select_profile(5, held, 3, 2, None, |_| panic!("unexpected write"));
        let missing = select(&[1, 3, 5]).unwrap();
        assert_eq!(missing, ProfileSwitch::Missing(2));
        assert_eq!(missing.checked().unwrap_err(), "the device holds no profile 2");
        for held in [&[][..], &[1, 5], &[3, 3], &[3, 6]] {
            assert!(select(held).is_err());
        }
        assert_eq!(select_profile(5, &[1, 3], 3, 1, None, |_| Err("asleep".into())), Err("asleep".into()));
    }

    #[test]
    fn a_profile_deleted_in_use_gives_way_to_another_one() {
        assert_eq!(other_profile(&[1, 3, 5], 5), Some(1));
        assert_eq!(other_profile(&[1, 3, 5], 1), Some(3));
        assert_eq!(other_profile(&[5], 5), None);
    }

    /// The maintainer's Basilisk V3 Pro over Bluetooth, profile 2, on 2026-12-11: its Hypershift
    /// layer set with Synapse (Ctrl and an arrow, sideways notches).
    #[test]
    fn each_button_is_told_by_what_it_sends_in_the_profile_in_use() {
        use neuron_devices::razer::ble;
        let models = neuron_devices::models::builtin();
        let model = &models.iter().find(|(id, _)| id.0 == "068e:00ac").unwrap().1;
        let payload = |text: &str| -> Vec<u8> { text.split(' ').map(|b| u8::from_str_radix(b, 16).unwrap()).collect() };
        let read = |forward: &str| {
            let forward = forward.to_string();
            move |button: u8| -> Result<[Record; 2], String> {
                let reply = match button {
                    // Q, Ctrl+↓ under Hypershift; mouse button 4, the next track.
                    0x6a => payload("6a 00 02 02 02 02 00 01 14 51 00 00 00 00 00 00"),
                    0x60 => payload("60 00 01 0a 01 02 04 00 00 b5 00 00 00 00 00 00"),
                    // A sideways scroll, Ctrl+←; a click, Ctrl+↑; a notch up, one to the left.
                    0x34 => payload("34 01 0e 02 01 02 68 01 00 50 14 00 00 00 00 00"),
                    0x03 => payload("03 01 01 02 01 02 03 01 00 52 00 00 00 00 00 00"),
                    0x09 => payload("09 01 01 01 01 01 09 68 00 00 00 00 00 00 00 00"),
                    0x05 => payload(&forward),
                    // F21, which macOS does not pass on.
                    0x0e => payload("0e 00 02 02 02 02 00 00 70 70 00 00 00 00 00 00"),
                    0x0f => return Err("no reply".into()),
                    // The others send what the model gives them.
                    button => {
                        let mut reply = vec![button, 0, 1, 1, 1, 1, button, button];
                        reply.resize(16, 0);
                        reply
                    }
                };
                ble::decode::button_records(2, &reply).ok_or_else(|| "unreadable".into())
            }
        };
        let forward = "05 01 01 01 01 01 05 05 00 00 00 00 00 00 00 00";
        let items = items(model, read(forward));
        let item = |input: &str| items.iter().find(|item| item.input == InputId::from(input)).unwrap().clone();
        let q = Signal::Key(neuron_core::Key::from_name("q").unwrap());
        assert_eq!((item("scroll_mode").signal, item("scroll_mode").shares), (Some(q), None));
        assert_eq!(item("back").signal, Some(Signal::Button(4)));
        assert_eq!((item("dpi_cycle").signal, item("dpi_cycle").shares), (None, Some("back".into())));
        assert_eq!((item("tilt_left").signal, item("tilt_left").shares), (None, None));
        assert_eq!(item("tilt_left").current, "scroll_left");
        assert_eq!(item("wheel_up").signal, Some(Signal::Wheel(neuron_core::Cardinal::Up)));
        assert_eq!(item("wheel_click").signal, Some(Signal::Button(3)), "Ctrl+↑ under Hypershift is no other's");
        assert_eq!((item("profile_button").signal, item("profile_button").current.as_str()), (None, "key:f21"));
        // Not read: the model's signal, which `sends` leaves out.
        assert_eq!((item("trigger").current.as_str(), item("trigger").action), ("unreadable", None));
        assert_eq!(items.len(), 13, "every button the model numbers");
        let status =
            OnboardStatus { slots: 5, profiles: vec![1, 2], active: 2, items: items.clone(), buttons: Vec::new() };
        assert!(!status.sends().contains_key(&InputId::from("trigger")));
        assert_eq!(model.as_set(&status.sends()).input_for(q), InputId::from("scroll_mode"));
        // "Faire voir" writes the model's signal, but never on the left click, nor a wheel notch.
        assert!(item("scroll_mode").revealable && item("back").revealable);
        assert!(!item("left_click").revealable && !item("wheel_up").revealable);
        // Forward sending Q under Hypershift: Neuron can no longer tell the scroll mode button by Q.
        let items = super::items(model, read("05 01 01 02 01 02 05 00 00 14 00 00 00 00 00 00"));
        let scroll = items.iter().find(|item| item.input == InputId::from("scroll_mode")).unwrap();
        assert_eq!((scroll.signal, scroll.shares.clone()), (None, Some("forward".into())));
    }
}
