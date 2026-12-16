//! The profiles of a Razer device, as the device page edits them: what each button (a keypad's
//! key) does on the normal layer and on the Hypershift one (the layer the device uses while its
//! Hypershift button is held). Read button by button, and written only when the user saves: the
//! buttons the user changed, after a backup of the profile, each read back to check. Over USB
//! (`Usb`) and over Bluetooth (`razer_ble::BluetoothMemory`) alike. Profiles are created and deleted
//! at the user's request too, over USB.

use hidapi::HidApi;
use neuron_devices::razer::mapping::{Action, ButtonRecord};
use neuron_devices::razer::report::{commands, decode};
use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::onboard::{
    Keymap, Record, ids, open, other_profile, read_dpi_stages, read_profiles, read_record_on, set_active, text,
    write_dpi_stages, write_record,
};
use crate::razer::RazerControl;
use crate::units;

/// One profile of the device, as the device page shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileButtons {
    pub profile: u8,
    /// Every button the device maps, in its order.
    pub buttons: Vec<ButtonActions>,
}

/// What a button does in a profile, on each layer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ButtonActions {
    /// The device's number for the button.
    pub button: u8,
    pub normal: Action,
    pub hypershift: Action,
}

/// A button the user changed on the device page: on which layer, the action read there, and the
/// action to write.
#[derive(Clone, Debug, Deserialize)]
pub struct ButtonChange {
    pub button: u8,
    pub hypershift: bool,
    pub was: Action,
    pub action: Action,
}

/// Where a device's profiles are read and written: its control reports over USB (`Usb`), or
/// Razer's vendor service over Bluetooth (`razer_ble::BluetoothMemory`).
pub(crate) trait ProfileMemory {
    /// The physical keymap protected by this edit. Mice have no selector.
    fn expected_keymap(&self) -> Option<u8> {
        None
    }
    /// The profiles the device holds, and the one it uses.
    fn profiles(&mut self) -> Result<(Vec<u8>, u8), String>;
    /// Each button's records in `profile`: the normal layer's, then the Hypershift layer's.
    fn records(&mut self, profile: u8) -> Result<Vec<(u8, [Record; 2])>, String>;
    /// Writes `record`, on the layer its mode byte names, and checks that the device keeps it.
    fn write(&mut self, record: &Record) -> Result<(), String>;
}

/// A Razer device's profiles over USB.
pub(crate) struct Usb {
    control: RazerControl,
    keymap: Keymap,
    expected: Option<u8>,
    buttons: Vec<u8>,
}

impl Usb {
    pub(crate) fn open(api: &HidApi, device: &str) -> Result<Usb, String> {
        let control = open(api, device)?;
        let (keymap, buttons) = buttons(&control, device)?;
        Ok(Usb { control, keymap, buttons, expected: None })
    }

    pub(crate) fn expect_keymap(&mut self, profile: u8, number: Option<u8>) -> Result<(), String> {
        let expected = edit_keymap(self.keymap, number)?;
        if let Some(n) = expected {
            crate::onboard::check_editing_keymap(&self.control, profile, n)?;
        }
        self.expected = expected;
        Ok(())
    }
}

fn edit_keymap(kind: Keymap, number: Option<u8>) -> Result<Option<u8>, String> {
    match (kind, number) {
        (Keymap::Buttons, None) | (Keymap::Keys, Some(1..=8)) => Ok(number),
        _ => Err(STALE.into()),
    }
}

impl ProfileMemory for Usb {
    fn expected_keymap(&self) -> Option<u8> {
        self.expected
    }

    fn profiles(&mut self) -> Result<(Vec<u8>, u8), String> {
        read_profiles(&self.control).map(|(_, profiles, active)| (profiles, active)).map_err(text)
    }

    fn records(&mut self, profile: u8) -> Result<Vec<(u8, [Record; 2])>, String> {
        let records = records(&self.control, self.keymap, profile, &self.buttons)?;
        if let Some(number) = self.expected {
            crate::onboard::check_editing_keymap(&self.control, profile, number)?;
        }
        Ok(records)
    }

    fn write(&mut self, record: &Record) -> Result<(), String> {
        write_record(&self.control, self.keymap, record, edit_keymap(self.keymap, self.expected)?)
    }
}

/// Whether `device` is a keypad whose profiles hold keys (`neuron_devices::razer::holds_keys`).
fn holds_keys(device: &str) -> Result<bool, String> {
    Ok(neuron_devices::razer::holds_keys(ids(device)?.1))
}

/// How the device holds its buttons, and the buttons it maps: those a mouse lists, or a keypad's
/// keys, which it does not list (`02/84` answers "unsupported") but its model does.
fn buttons(control: &RazerControl, device: &str) -> Result<(Keymap, Vec<u8>), String> {
    let (keymap, buttons) = if holds_keys(device)? {
        let models = neuron_devices::models::builtin();
        let model = models.iter().find(|(id, _)| id.0 == units::connection(device)).map(|(_, model)| model);
        (Keymap::Keys, model.map_or_else(Vec::new, |model| model.inputs.iter().filter_map(|i| i.button).collect()))
    } else {
        let reply = control.call(&commands::buttons(), 1).map_err(|e| format!("buttons: {e}"))?;
        (Keymap::Buttons, decode::buttons(&reply))
    };
    if buttons.is_empty() {
        return Err("the device lists no buttons".into());
    }
    Ok((keymap, buttons))
}

/// Checks that the device holds `profile`.
fn held(memory: &mut dyn ProfileMemory, profile: u8) -> Result<(), String> {
    if !memory.profiles()?.0.contains(&profile) {
        return Err(format!("the device holds no profile {profile}"));
    }
    Ok(())
}

/// Each button's records in `profile`: the normal layer's, then the Hypershift layer's. Every
/// button of one layer is read before the other layer's: a reply comes late at times, and the two
/// layers' replies about one button look the same, while two buttons' replies do not.
fn records(
    control: &RazerControl,
    keymap: Keymap,
    profile: u8,
    buttons: &[u8],
) -> Result<Vec<(u8, [Record; 2])>, String> {
    if buttons.len() < 2 {
        return Err("the device lists too few buttons to read both layers apart".into());
    }
    let layer = |hypershift| -> Result<Vec<Record>, String> {
        (buttons.iter())
            .map(|&button| {
                read_record_on(control, keymap, profile, button, hypershift)
                    .map_err(|e| format!("button {button:#04x}: {e}"))
            })
            .collect()
    };
    let (normal, shifted) = (layer(false)?, layer(true)?);
    Ok(buttons.iter().zip(normal.into_iter().zip(shifted)).map(|(&b, (n, h))| (b, [n, h])).collect())
}

/// The profile `profile` as the device page shows it, from each button's records.
pub(crate) fn status(profile: u8, records: &[(u8, [Record; 2])]) -> ProfileButtons {
    let action = |record: &Record| ButtonRecord::from_bytes(record).action;
    ProfileButtons {
        profile,
        buttons: (records.iter())
            .map(|(button, [normal, hypershift])| ButtonActions {
                button: *button,
                normal: action(normal),
                hypershift: action(hypershift),
            })
            .collect(),
    }
}

/// Reads `profile` of the device for the device page.
pub(crate) fn read(memory: &mut dyn ProfileMemory, profile: u8) -> Result<ProfileButtons, String> {
    held(memory, profile)?;
    Ok(status(profile, &memory.records(profile)?))
}

/// Writes the buttons the user changed in `profile`, the others as the device holds them, and
/// returns the profile as the device holds it then. The profile as it was goes to the
/// configuration folder's backups first. A button that changed on the device since the page read
/// it, in Synapse for instance, is not overwritten: nothing is written.
pub(crate) fn save(
    memory: &mut dyn ProfileMemory,
    device: &str,
    config: &Config,
    profile: u8,
    changes: &[ButtonChange],
) -> Result<ProfileButtons, String> {
    held(memory, profile)?;
    let before = memory.records(profile)?;
    let writes = writes(profile, &before, changes)?;
    if !writes.is_empty() {
        keep(config, device, profile, memory.expected_keymap(), &before)?;
        for record in &writes {
            memory.write(record)?;
        }
    }
    Ok(status(profile, &memory.records(profile)?))
}

fn backup_name(device: &str, profile: u8, keymap: Option<u8>) -> String {
    let mut name = format!("razer-{}-profile-{profile}", units::connection(device).replace(':', "-"));
    if let Some(n) = keymap {
        name.push_str(&format!("-keymap-{n}"));
    }
    name
}

/// Keeps `profile` of `device` as it holds it, `before`, in the configuration folder's backups.
pub(crate) fn keep(
    config: &Config,
    device: &str,
    profile: u8,
    keymap: Option<u8>,
    before: &[(u8, [Record; 2])],
) -> Result<(), String> {
    let name = backup_name(device, profile, keymap);
    config.save_backup(&name, &backup(device, before)).map(drop).map_err(|e| format!("backup: {e}"))
}

/// The mouse changed since the page read it: the user decides again on what it holds now.
const STALE: &str = "the device changed since the page read it";

/// Makes `input` of `device`, a button its model knows the device's number of (`InputDef::button`),
/// send the model's signal on the normal layer of `profile`, so that Neuron sees it:
/// a save of that one button, as the device page makes it, after a backup of the profile. The page
/// read `profile` in use and the button doing `seen` there: a device on another profile since,
/// before or during the backup, or a button that does something else, is not written to. Done
/// already, nothing is written.
pub(crate) fn reveal(
    memory: &mut dyn ProfileMemory,
    device: &str,
    config: &Config,
    input: &str,
    profile: u8,
    seen: &Action,
) -> Result<(), String> {
    let models = neuron_devices::models::builtin();
    let model = models.iter().find(|(id, _)| id.0 == units::connection(device)).map(|(_, model)| model);
    let def =
        model.and_then(|model| model.input(&input.into())).ok_or_else(|| format!("{device}: no input {input}"))?;
    let Some((button, action)) = crate::onboard::revealing(def) else {
        return Err(format!("{input}: Neuron does not set this input on the device here"));
    };
    let in_use = |memory: &mut dyn ProfileMemory| memory.profiles().map(|(_, active)| active == profile);
    if !in_use(memory)? {
        return Err(STALE.into());
    }
    let before = memory.records(profile)?;
    let Some((_, [normal, _])) = before.iter().find(|(b, _)| *b == button) else {
        return Err(format!("the device has no button {button:#04x}"));
    };
    let was = ButtonRecord::from_bytes(normal).action;
    if was == action.as_held() {
        return Ok(());
    }
    // The whole action: Ctrl+↑ and Ctrl+↓ are both described as a combination.
    if was != *seen {
        return Err(STALE.into());
    }
    let writes = writes(profile, &before, &[ButtonChange { button, hypershift: false, was, action }])?;
    keep(config, device, profile, memory.expected_keymap(), &before)?;
    if !in_use(memory)? {
        return Err(STALE.into());
    }
    for record in &writes {
        memory.write(record)?;
    }
    Ok(())
}

/// The records to write for `changes`, checked against the profile as the device holds it now.
fn writes(profile: u8, before: &[(u8, [Record; 2])], changes: &[ButtonChange]) -> Result<Vec<Record>, String> {
    let mut writes = Vec::new();
    for change in changes {
        change.action.check()?;
        let Some((_, layers)) = before.iter().find(|(button, _)| *button == change.button) else {
            return Err(format!("the device has no button {:#04x}", change.button));
        };
        let now = ButtonRecord::from_bytes(&layers[usize::from(change.hypershift)]).action;
        // Holding the new action already is a save tried again, the action as the device reads it
        // back: Shift picked with Control held reads as Control with Shift held.
        if now == change.action.as_held() {
            continue;
        }
        if now != change.was.as_held() {
            return Err(format!(
                "button {:#04x} changed on the device since it was read: cancel to read it again",
                change.button
            ));
        }
        writes
            .push(ButtonRecord::on_layer(profile, change.button, change.hypershift, change.action.clone()).to_bytes());
    }
    Ok(writes)
}

/// The profile's records as the device holds them, by button, a line per layer.
fn backup(device: &str, records: &[(u8, [Record; 2])]) -> String {
    let hex = |record: &Record| record.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ");
    let mut text = format!("# {device}: each button's record on the normal layer, then on the Hypershift one\n");
    for (button, [normal, hypershift]) in records {
        text.push_str(&format!(
            "{button:02x} normal     {}\n{button:02x} hypershift {}\n",
            hex(normal),
            hex(hypershift)
        ));
    }
    text
}

/// Creates a profile in the first empty slot of `device`, with the device's own settings and the
/// pointer speed in use, and returns its slot. The pointer speed is copied at best: the profile
/// exists once created, and another try would take another slot.
pub(crate) fn create(api: &HidApi, device: &str) -> Result<u8, String> {
    if holds_keys(device)? {
        return Err("Neuron does not create a keypad's profiles".into());
    }
    let control = open(api, device)?;
    let (slots, profiles, _) = read_profiles(&control).map_err(text)?;
    let slot =
        (1..=slots).find(|slot| !profiles.contains(slot)).ok_or("the device holds as many profiles as it can")?;
    // The pointer speed in use, so that switching to the new profile keeps it.
    let dpi = read_dpi_stages(&control, commands::LIVE)?;
    control.call(&commands::create_profile(slot), 1).map_err(|e| format!("profile {slot}: {e}"))?;
    if !read_profiles(&control).map_err(text)?.1.contains(&slot) {
        return Err(format!("the device did not create profile {slot}"));
    }
    if let Err(e) = write_dpi_stages(&control, slot, dpi) {
        eprintln!("[razer] {device}: profile {slot} keeps the device's own DPI stages: {e}");
    }
    Ok(slot)
}

/// Deletes the profile in `slot` of `device`, after a backup of its buttons in the configuration
/// folder, and after switching to another profile if the device uses it. The device keeps one
/// profile at least.
pub(crate) fn delete(api: &HidApi, device: &str, config: &Config, slot: u8) -> Result<(), String> {
    // A keypad keeps its profiles: a backup of its keys would leave out their points and the
    // records no key sends.
    if holds_keys(device)? {
        return Err("Neuron does not delete a keypad's profiles".into());
    }
    let control = open(api, device)?;
    let (_, profiles, active) = read_profiles(&control).map_err(text)?;
    if !profiles.contains(&slot) {
        return Ok(());
    }
    if profiles.len() < 2 {
        return Err("the device keeps one profile at least".into());
    }
    // Its buttons are listed only once the profile is known to be there: deleting it again is done.
    let (keymap, buttons) = buttons(&control, device)?;
    let before = records(&control, keymap, slot, &buttons)?;
    keep(config, device, slot, None, &before)?;
    if active == slot {
        let other = other_profile(&profiles, slot).ok_or("the device keeps one profile at least")?;
        set_active(&control, other)?;
    }
    control.call(&commands::delete_profile(slot), 1).map_err(|e| format!("profile {slot}: {e}"))?;
    if read_profiles(&control).map_err(text)?.1.contains(&slot) {
        return Err(format!("the device did not delete profile {slot}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use neuron_core::Key;

    #[test]
    fn usb_key_writes_require_a_known_keymap_and_mouse_writes_do_not() {
        for invalid in [None, Some(0), Some(9)] {
            assert!(edit_keymap(Keymap::Keys, invalid).is_err());
        }
        assert_eq!(edit_keymap(Keymap::Keys, Some(8)), Ok(Some(8)));
        assert!(edit_keymap(Keymap::Buttons, Some(1)).is_err());
        assert_eq!(edit_keymap(Keymap::Buttons, None), Ok(None));
    }

    #[test]
    fn keypad_backups_distinguish_keymaps_and_mouse_names_stay_unchanged() {
        assert_eq!(backup_name("1532:02eb", 1, Some(8)), "razer-1532-02eb-profile-1-keymap-8");
        assert_eq!(backup_name("1532:00ab", 3, None), "razer-1532-00ab-profile-3");
    }

    fn rec(s: &str) -> Record {
        let v: Vec<u8> = s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect();
        v.try_into().unwrap()
    }

    /// The Basilisk's profile 3 (Synapse): the DPI button mutes, and cycles stages under Hypershift.
    #[test]
    fn a_save_writes_only_the_buttons_the_user_changed() {
        let before = vec![(0x60, [rec("03 60 00 0a 02 00 e2 00 00 00"), rec("03 60 00 06 01 06 00 00 00 00")])];
        let mute = ButtonRecord::from_bytes(&before[0].1[0]).action;
        let f17 = Action::Key { modifiers: 0, key: Key::from_name("f17").unwrap() };
        let change = |hypershift, was: &Action, action: &Action| ButtonChange {
            button: 0x60,
            hypershift,
            was: was.clone(),
            action: action.clone(),
        };
        // F17 on the Hypershift layer: written there, mode 1.
        let cycle = Action::Dpi { step: 6 };
        let writes = writes(3, &before, &[change(true, &cycle, &f17)]).unwrap();
        assert_eq!(writes, [rec("03 60 01 02 02 00 6c 00 00 00")]);
        // A save tried again finds its action there already.
        assert!(writes_after(&before, true, &f17).is_empty());
        // Read as something else than what the device holds now: refused.
        assert!(super::writes(3, &before, &[change(false, &cycle, &f17)]).is_err());
        // A button the device does not have.
        assert!(super::writes(3, &before, &[ButtonChange { button: 0x99, ..change(false, &mute, &f17) }]).is_err());
    }

    fn writes_after(before: &[(u8, [Record; 2])], hypershift: bool, action: &Action) -> Vec<Record> {
        let mut after = before.to_vec();
        after[0].1[usize::from(hypershift)] = ButtonRecord::on_layer(3, 0x60, hypershift, action.clone()).to_bytes();
        let was = ButtonRecord::from_bytes(&before[0].1[usize::from(hypershift)]).action;
        writes(3, &after, &[ButtonChange { button: 0x60, hypershift, was, action: action.clone() }]).unwrap()
    }
}
