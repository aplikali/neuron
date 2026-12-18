use std::collections::BTreeMap;

use hidapi::HidApi;
use neuron_core::{DeviceModel, Signal};
use neuron_devices::defy::{self, Keymap};
use neuron_devices::razer::{self, report::commands, report::decode};
use serde::Serialize;

use crate::defy::{FocusPort, find_port};
use crate::defy_layer::Layers;

use crate::onboard::{self, OnboardStatus};
use crate::razer::{Error, RazerControl};
use crate::razer_ble::razer_bluetooth;
use crate::units;

#[cfg(target_os = "macos")]
mod keyboards;

/// Descriptive only. The Bluetooth flag on DeviceStatus selects a Razer protocol.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyboardTransport {
    Usb,
    Bluetooth,
    Both,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceKind {
    Mouse,
    Keypad,
    Keyboard,
    /// Standard keyboard input. Some models also support a separate VIA interface.
    StandardKeyboard,
    Other,
}

/// One snapshot of a connected device, as shown in the app.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceStatus {
    /// The physical unit (`razer:PM2414H26300793`), which profiles and settings name, else the
    /// connection (`units`).
    pub id: String,
    /// The connection, usually `vendor:product` in hex (`1532:00aa`), or `units::BUILT_IN_KEYBOARD`.
    pub connection: String,
    /// Where the device is plugged in, for a device told apart by it (`units::address`).
    pub location: Option<u32>,
    /// The serial number the device gave, when Neuron read one.
    pub serial: Option<String>,
    pub name: String,
    pub kind: Option<DeviceKind>,
    #[serde(skip)]
    pub keyboard_transport: Option<KeyboardTransport>,
    /// Registry entry of the single wired Air75 Raw HID interface, for local previews only.
    #[serde(skip)]
    pub via_connection: Option<u64>,
    #[serde(skip)]
    pub french_keyboard: bool,
    pub vendor_id: u16,
    pub product_id: u16,
    pub firmware: Option<String>,
    pub battery: Option<u8>,
    pub battery_left: Option<u8>,
    pub battery_right: Option<u8>,
    pub charging: Option<bool>,
    pub dpi: Option<u16>,
    /// Second axis for direct sensitivity edits, only with a readable live stage table.
    #[serde(skip)]
    pub live_dpi_y: Option<u16>,
    pub dpi_stage: Option<u8>,
    pub dpi_stages: Vec<u16>,
    /// Y values paired with dpi_stages only when the live USB table is complete.
    #[serde(skip)]
    pub live_stage_y: Vec<u16>,
    pub polling_hz: Option<u16>,
    #[serde(skip)]
    pub mouse_settings: razer::mouse::Settings,
    /// Naga V3 Pro only. Zero means detached and None means unknown.
    #[serde(skip)]
    pub naga_plate_buttons: Option<u8>,
    pub active_layer: Option<usize>,
    /// For a keyboard whose keys are configured on the device (the Defy): what each key position
    /// sends on the keyboard's default layer, by position, `None` where the keyboard handles the
    /// key itself. Empty when unknown.
    pub keys: Vec<Option<Signal>>,
    /// The same for each of the keyboard's layers, in order, as the keyboard plays it on top of the
    /// layers on now (`Layers::played`). Empty when unknown, and with the keyboard's built-in layers
    /// on (`keymap.onlyCustom`).
    pub layer_keys: Vec<Vec<Option<Signal>>>,
    /// Exact firmware assignments before transparent keys and special actions are resolved.
    /// The native editor needs these codes for optimistic concurrency checks.
    #[serde(skip)]
    pub layer_codes: Vec<Vec<u16>>,
    /// The device's profiles, for a device whose model knows its buttons.
    pub onboard: Option<OnboardStatus>,
    /// Only the active Tartarus V2 Pro profile. Keep custom keymap names out of scan logs.
    #[serde(skip)]
    pub keymaps: Option<razer::tartarus::Keymaps>,
    pub asleep: bool,
    /// Connected over Bluetooth, where a Razer device takes its vendor service's requests
    /// (`razer_ble`) instead of control reports: its buttons are not read.
    pub bluetooth: bool,
    pub error: Option<String>,
}

impl DeviceStatus {
    /// Where the device is reached (`units::address`).
    pub fn address(&self) -> String {
        units::address(&self.connection, self.location)
    }
}

#[cfg(target_os = "macos")]
fn built_in_keyboard(api: &HidApi, only: Option<&str>) -> Option<DeviceStatus> {
    let id = units::BUILT_IN_KEYBOARD;
    if only.is_some_and(|target| !units::names(target, id)) {
        return None;
    }
    let keyboard = api
        .device_list()
        .filter(|d| d.usage_page() == 1 && d.usage() == 6)
        .filter_map(|d| crate::registry::at_path(d.path()))
        .find(|e| e.built_in_keyboard)?;
    Some(DeviceStatus {
        french_keyboard: keyboard.french_keyboard,
        id: id.into(),
        connection: id.into(),
        name: "Clavier intégré".into(),
        kind: Some(DeviceKind::StandardKeyboard),
        ..Default::default()
    })
}

/// Queries every connected Razer and Dygma device, or only those `only` names, an address
/// (`1532:00ab@02144140`) or a connection (`1532:00e8`), but the Razer ones over Bluetooth, which
/// `DeviceService::scan` asks on the Bluetooth thread. Each is named by its connection:
/// `DeviceService::scan` names the units. Only call it from the device thread (`DeviceService`): see
/// the note there about hidapi and run loops. Also lists standard keyboards from passive HID
/// descriptors without sending them commands.
pub(crate) fn scan_with(api: &HidApi, only: Option<&str>) -> Vec<DeviceStatus> {
    let models = neuron_devices::models::builtin();
    // One entry per physical device (hidapi lists one per HID interface), two identical ones told
    // apart by where they are plugged in.
    let mut products: BTreeMap<(u16, u16, Option<u32>), String> = BTreeMap::new();
    for d in api.device_list() {
        if d.vendor_id() == razer::VENDOR_ID || d.vendor_id() == defy::VENDOR_ID || razer_bluetooth(d) {
            let location = units::located(d.vendor_id()).then(|| crate::razer::location(d.path())).flatten();
            products
                .entry((d.vendor_id(), d.product_id(), location))
                .or_insert_with(|| d.product_string().unwrap_or("?").to_string());
        }
    }
    let devices = products
        .into_iter()
        .filter(|((vid, pid, location), _)| {
            only.is_none_or(|only| units::names(only, &units::address_of(*vid, *pid, *location)))
        })
        .map(|((vid, pid, location), name)| {
            let connection = format!("{vid:04x}:{pid:04x}");
            let model = models.iter().find(|(model, _)| model.0 == connection).map(|(_, model)| model);
            match vid {
                razer::VENDOR_ID => razer_status(api, pid, location, name, model),
                razer::BLUETOOTH_VENDOR_ID => bluetooth_status(api, pid, name, model),
                _ => defy_status(pid, name),
            }
        });
    #[cfg(target_os = "macos")]
    let devices = devices.chain(built_in_keyboard(api, only)).chain(keyboards::external(api, only));
    devices.collect()
}

/// A Razer device over Bluetooth, named as on its cable, its Bluetooth name `name` being short
/// (`BSK V3 PRO`). What it tells of itself comes from `razer_ble::read_status`.
fn bluetooth_status(api: &HidApi, pid: u16, name: String, model: Option<&DeviceModel>) -> DeviceStatus {
    let pointer = (api.device_list())
        .any(|d| razer_bluetooth(d) && d.product_id() == pid && (d.usage_page(), d.usage()) == (1, 2));
    let id = format!("{:04x}:{pid:04x}", razer::BLUETOOTH_VENDOR_ID);
    DeviceStatus {
        connection: id.clone(),
        id,
        name: model.map_or(name, |model| model.name.clone()),
        kind: Some(if pointer { DeviceKind::Mouse } else { DeviceKind::Other }),
        vendor_id: razer::BLUETOOTH_VENDOR_ID,
        product_id: pid,
        bluetooth: true,
        ..Default::default()
    }
}

fn razer_status(
    api: &HidApi,
    pid: u16,
    location: Option<u32>,
    name: String,
    model: Option<&DeviceModel>,
) -> DeviceStatus {
    let id = format!("{:04x}:{pid:04x}", razer::VENDOR_ID);
    let mut s = DeviceStatus {
        connection: id.clone(),
        id,
        location,
        name,
        vendor_id: razer::VENDOR_ID,
        product_id: pid,
        ..Default::default()
    };
    let control = match RazerControl::open(api, razer::VENDOR_ID, pid, location) {
        Ok((control, firmware)) => {
            s.firmware = firmware.map(|(major, minor)| format!("{major}.{minor:02}"));
            s.asleep = firmware.is_none();
            control
        }
        Err(e) => {
            s.error = Some(e.to_string());
            return s;
        }
    };
    if s.asleep {
        // Only wireless devices sleep, and the wireless Razer devices Neuron knows are mice.
        s.kind = Some(DeviceKind::Mouse);
        s.error = Some(Error::Asleep.to_string());
        return s;
    }
    let ok = |cmd| control.call(&cmd, 1).ok();
    s.serial = ok(commands::serial()).map(|r| decode::serial(&r)).filter(|serial| !serial.is_empty());
    if let Some(r) = ok(commands::battery()) {
        s.battery = Some(decode::battery(&r));
        s.charging = ok(commands::charging()).map(|r| decode::charging(&r));
    }
    if let Some(r) = ok(commands::dpi()) {
        let (x, y) = decode::dpi(&r);
        s.dpi = Some(x);
        s.kind = Some(DeviceKind::Mouse);
        // The stages in use, from the volatile copy of the profile in use, whose stage `dpi`
        // actions may have moved; else from the profile in use, the first one when the device
        // does not say.
        let live = ok(commands::dpi_stages(commands::LIVE)).filter(|r| r.args[0] == commands::LIVE && r.args[2] > 0);
        if live.as_ref().is_some_and(|r| r.args[2] <= 5 && (1..=r.args[2]).contains(&r.args[1])) {
            s.live_dpi_y = Some(y);
        }
        s.live_stage_y = live.as_ref().and_then(decode::live_stage_y).unwrap_or_default();
        let stages = live.or_else(|| {
            let profile = ok(commands::active_profile()).map_or(commands::VARSTORE, |r| decode::active_profile(&r));
            ok(commands::dpi_stages(profile))
        });
        if let Some(r) = stages {
            let (active, stages) = decode::dpi_stages(&r);
            s.dpi_stage = Some(active);
            s.dpi_stages = stages;
        }
    }
    if pid == razer::pid::NAGA_V3_PRO {
        s.naga_plate_buttons = ok(commands::naga_plate()).as_ref().and_then(decode::naga_plate_buttons);
    }
    for setting in razer::mouse::Setting::ALL {
        if let Some(reply) = setting.get(pid).and_then(ok)
            && let Some(value) = setting.decode(pid, &reply)
        {
            s.mouse_settings.insert(setting, value);
        }
    }
    s.polling_hz = ok(commands::polling_rate()).and_then(|r| decode::polling_rate_hz(&r));
    if let Some(model) = model {
        let keypad = razer::holds_keys(pid);
        let start = keypad.then(|| onboard::live_keymap(&control)).flatten();
        s.onboard = onboard::status(&control, model, onboard::Keymap::of(pid));
        if let (Some(keymap), Some(o)) = (start, &s.onboard) {
            s.keymaps = razer::tartarus::read(o.active, |c| Some(ok(c)?.payload()?.to_vec()))
                .filter(|m| m.active == keymap && onboard::check_keymap(&control, o.active, keymap).is_ok());
        }
    }
    if s.kind.is_none() {
        s.kind = Some(if s.name.contains("Tartarus") { DeviceKind::Keypad } else { DeviceKind::Other });
    }
    s
}

/// The serial number the Razer device at the address `device` (`1532:00ab@02144140`) gives, which
/// tells the unit there: one request, where `razer_status` makes dozens.
pub(crate) fn razer_serial(api: &HidApi, device: &str) -> Result<String, String> {
    let control = crate::dpi::open(api, device)?;
    // A mouse the user is about to write to may have just woken up: one more try, as for the
    // writes that follow.
    let reply = control.call(&commands::serial(), 1).map_err(|e| e.to_string())?;
    Ok(decode::serial(&reply))
}

fn defy_status(pid: u16, name: String) -> DeviceStatus {
    let id = format!("{:04x}:{pid:04x}", defy::VENDOR_ID);
    let mut s = DeviceStatus {
        connection: id.clone(),
        id,
        name,
        kind: Some(DeviceKind::Keyboard),
        vendor_id: defy::VENDOR_ID,
        product_id: pid,
        ..Default::default()
    };
    let Some(path) = find_port(pid) else {
        s.error = Some("serial port not found".into());
        return s;
    };
    let mut port = match FocusPort::open(&path) {
        Ok(port) => port,
        Err(e) => {
            s.error = Some(e.to_string());
            return s;
        }
    };
    let mut ask = |cmd: &str| port.request(cmd, &[]).ok();
    s.firmware = ask("version");
    // A keyboard that does not answer would make every request below wait for its timeout.
    if s.firmware.is_none() {
        s.error = Some("the keyboard does not answer".into());
        return s;
    }
    s.battery_left = ask("wireless.battery.left.level").and_then(|v| v.trim().parse().ok());
    s.battery_right = ask("wireless.battery.right.level").and_then(|v| v.trim().parse().ok());
    // With the keyboard's own layers only, those the device page edits and switches.
    if let Ok(layers) = Layers::read(&mut port) {
        s.active_layer = Some(layers.in_effect());
        let signals = |codes: Vec<u16>| codes.iter().map(|&code| defy::signal(code).filter(onboard::seen)).collect();
        s.keys = signals(layers.base());
        s.layer_keys = (0..layers.keymap.len()).map(|n| signals(layers.played(n))).collect();
        s.onboard = Some(layers.status());
        s.layer_codes = layers.keymap;
        return s;
    }
    let mut ask = |cmd: &str| port.request(cmd, &[]).ok();
    // layer.state lists 1/0 per layer; the highest active layer is the one in effect.
    s.active_layer = ask("layer.state").and_then(|v| defy::numbers(&v).iter().rposition(|&active| active == 1));
    // The keys as the keyboard sends them with no layer key held: its default layer, or layer 0
    // when none is set (128 and above). With `keymap.onlyCustom` off, the firmware's own layers
    // come before the custom ones (Kaleidoscope's EEPROM-Keymap). Keys macOS has no key code for
    // (F21 to F24…) never reach Neuron, so they count as handled by the keyboard.
    let default_layer = ask("settings.defaultLayer").and_then(|v| v.trim().parse::<usize>().ok());
    let only_custom = ask("keymap.onlyCustom").map(|v| v.trim() == "1");
    if let (Some(layer), Some(only_custom)) = (default_layer, only_custom) {
        let layer = if layer >= 128 { 0 } else { layer };
        let keymaps: &[&str] = if only_custom { &["keymap.custom"] } else { &["keymap.default", "keymap.custom"] };
        let layers: Option<Vec<Vec<Vec<u16>>>> =
            keymaps.iter().map(|cmd| ask(cmd).as_deref().and_then(Keymap::parse).map(|k| k.layers)).collect();
        if let Some(codes) = layers.and_then(|layers| layers.into_iter().flatten().nth(layer)) {
            s.keys = codes.iter().map(|&code| defy::signal(code).filter(onboard::seen)).collect();
        }
    }
    s
}
