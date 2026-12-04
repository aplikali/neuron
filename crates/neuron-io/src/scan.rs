use std::collections::BTreeMap;

use hidapi::HidApi;
use neuron_devices::razer::{self, report::commands, report::decode};
use serde::Serialize;

use crate::defy::{FocusPort, find_port};
use crate::razer::{Error, RazerControl};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceKind {
    Mouse,
    Keypad,
    Keyboard,
    Other,
}

/// One snapshot of a connected device, as shown in the app.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceStatus {
    pub id: String,
    pub name: String,
    pub kind: Option<DeviceKind>,
    pub vendor_id: u16,
    pub product_id: u16,
    pub firmware: Option<String>,
    pub battery: Option<u8>,
    pub battery_left: Option<u8>,
    pub battery_right: Option<u8>,
    pub charging: Option<bool>,
    pub dpi: Option<u16>,
    pub dpi_stage: Option<u8>,
    pub dpi_stages: Vec<u16>,
    pub polling_hz: Option<u16>,
    pub active_layer: Option<usize>,
    pub asleep: bool,
    pub error: Option<String>,
}

/// Queries every connected Razer and Dygma device. Only call it from the device thread
/// (`DeviceService`): see the note there about hidapi and run loops.
pub(crate) fn scan_with(api: &HidApi) -> Vec<DeviceStatus> {
    // One entry per physical device (hidapi lists one per HID interface).
    let mut products: BTreeMap<(u16, u16), String> = BTreeMap::new();
    for d in api.device_list() {
        if d.vendor_id() == razer::VENDOR_ID || d.vendor_id() == neuron_devices::defy::VENDOR_ID {
            products
                .entry((d.vendor_id(), d.product_id()))
                .or_insert_with(|| d.product_string().unwrap_or("?").to_string());
        }
    }
    products
        .into_iter()
        .map(
            |((vid, pid), name)| {
                if vid == razer::VENDOR_ID { razer_status(api, pid, name) } else { defy_status(pid, name) }
            },
        )
        .collect()
}

fn razer_status(api: &HidApi, pid: u16, name: String) -> DeviceStatus {
    let mut s = DeviceStatus {
        id: format!("{:04x}:{pid:04x}", razer::VENDOR_ID),
        name,
        vendor_id: razer::VENDOR_ID,
        product_id: pid,
        ..Default::default()
    };
    let control = match RazerControl::open(api, razer::VENDOR_ID, pid) {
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
        s.error = Some(Error::Asleep.to_string());
        return s;
    }
    let ok = |cmd| control.call(&cmd, 1).ok();
    if let Some(r) = ok(commands::battery()) {
        s.battery = Some(decode::battery(&r));
        s.charging = ok(commands::charging()).map(|r| decode::charging(&r));
    }
    if let Some(r) = ok(commands::dpi()) {
        s.dpi = Some(decode::dpi(&r).0);
        s.kind = Some(DeviceKind::Mouse);
        if let Some(r) = ok(commands::dpi_stages()) {
            let (active, stages) = decode::dpi_stages(&r);
            s.dpi_stage = Some(active);
            s.dpi_stages = stages;
        }
    }
    s.polling_hz = ok(commands::polling_rate()).and_then(|r| decode::polling_rate_hz(&r));
    if s.kind.is_none() {
        s.kind = Some(if s.name.contains("Tartarus") { DeviceKind::Keypad } else { DeviceKind::Other });
    }
    s
}

fn defy_status(pid: u16, name: String) -> DeviceStatus {
    let mut s = DeviceStatus {
        id: format!("{:04x}:{pid:04x}", neuron_devices::defy::VENDOR_ID),
        name,
        kind: Some(DeviceKind::Keyboard),
        vendor_id: neuron_devices::defy::VENDOR_ID,
        product_id: pid,
        ..Default::default()
    };
    let Some(path) = find_port() else {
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
    s.battery_left = ask("wireless.battery.left.level").and_then(|v| v.trim().parse().ok());
    s.battery_right = ask("wireless.battery.right.level").and_then(|v| v.trim().parse().ok());
    // layer.state lists 1/0 per layer; the highest active layer is the one in effect.
    s.active_layer =
        ask("layer.state").and_then(|v| neuron_devices::defy::numbers(&v).iter().rposition(|&active| active == 1));
    s
}
