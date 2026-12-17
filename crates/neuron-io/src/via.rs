//! Explicit, on-demand access on the device thread. Never open a keyboard or mouse collection.
use hidapi::{BusType, HidApi, HidDevice};
use neuron_devices::via::{self, Report};

fn exchange(device: &HidDevice, report: Report) -> Result<Report, String> {
    // hidapi requires the unnumbered report's zero ID on output only.
    let mut out = [0; 33];
    out[1..].copy_from_slice(&report);
    if device.write(&out).map_err(|e| e.to_string())? != out.len() {
        return Err("Requête VIA incomplète.".into());
    }
    let mut reply = [0; 32];
    if device.read_timeout(&mut reply, 350).map_err(|e| e.to_string())? != reply.len() {
        return Err("Le clavier ne répond pas à VIA. Vérifie le câble et ferme VIA.".into());
    }
    Ok(reply)
}

/// The path is the macOS HID registry entry for this connection, not a model ID.
/// Disconnecting or swapping keyboards invalidates an open editor.
#[derive(Clone, PartialEq, Eq)]
pub struct ViaSnapshot {
    pub map: via::Keymap,
    path: Option<std::ffi::CString>,
}

impl ViaSnapshot {
    fn still_connected(&self, path: &std::ffi::CStr) -> bool {
        self.path.as_deref() == Some(path) && path.to_bytes().starts_with(b"DevSrvsID:")
    }

    pub fn connection(&self) -> Option<u64> {
        registry_id(self.path.as_deref()?)
    }

    pub fn preview(map: via::Keymap) -> Self {
        Self { map, path: None }
    }
}

pub(crate) struct Save {
    pub before: ViaSnapshot,
    pub edit: via::Change,
    pub config: crate::config::Config,
}

fn registry_id(path: &std::ffi::CStr) -> Option<u64> {
    path.to_str().ok()?.strip_prefix("DevSrvsID:")?.parse().ok()
}

pub(crate) fn connection(api: &HidApi) -> Option<u64> {
    registry_id(target(api).ok()?.path())
}

fn target(api: &HidApi) -> Result<&hidapi::DeviceInfo, String> {
    let mut matches = api.device_list().filter(|d| {
        matches!(d.bus_type(), BusType::Usb)
            && (d.vendor_id(), d.product_id()) == (0x19f5, 0x3246)
            && (d.usage_page(), d.usage()) == (0xff60, 0x61)
            && d.product_string() == Some("NuPhy Air75 V2")
    });
    let target = matches.next().ok_or("Branche le NuPhy Air75 V2 en USB et sélectionne le mode filaire.")?;
    if matches.next().is_some() {
        return Err("Branche un seul Air75 V2 en USB.".into());
    }
    Ok(target)
}

pub(crate) fn keymap(api: &HidApi, save: Option<Save>) -> Result<ViaSnapshot, String> {
    let path = target(api)?.path();
    if let Some(save) = &save
        && !save.before.still_connected(path)
    {
        return Err("Connexion USB modifiée. Relis le clavier.".into());
    }
    let device = api.open_path(path).map_err(|e| e.to_string())?;
    let call = |report| exchange(&device, report);
    let map = match save {
        None => via::read(call)?,
        Some(save) => via::save(&save.before.map, save.edit, call, |map| backup(&save.config, map))?,
    };
    Ok(ViaSnapshot { map, path: Some(path.to_owned()) })
}

fn backup(config: &crate::config::Config, map: &via::Keymap) -> Result<(), String> {
    let contents = serde_json::json!({
        "device": via::AIR75, "protocol": map.version, "rows": via::ROWS,
        "columns": via::COLS, "layers": map.layers.iter().map(|l|l.as_slice()).collect::<Vec<_>>(),
    });
    config
        .save_backup("nuphy-air75-v2-via", &contents.to_string())
        .map(drop)
        .map_err(|_| "Sauvegarde impossible. Aucune touche modifiée.".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn via_rejects_preview_replacement_and_non_registry_paths() {
        let mut snapshot = ViaSnapshot::preview(via::Keymap { version: 12, layers: vec![] });
        let path = c"DevSrvsID:321";
        assert!(!snapshot.still_connected(path));
        snapshot.path = Some(path.to_owned());
        assert!(snapshot.still_connected(path));
        assert!(!snapshot.still_connected(c"DevSrvsID:123"));
        snapshot.path = Some(c"model".to_owned());
        assert!(!snapshot.still_connected(c"model"));
    }

    #[test]
    fn via_backup_includes_unused_matrix_cells_and_all_layers() {
        let tmp = tempfile::tempdir().unwrap();
        let config = crate::config::Config::new(tmp.path());
        let mut map = via::Keymap { version: 12, layers: vec![[1; via::CELLS]; 8] };
        map.layers[7][101] = 0x7e02;
        backup(&config, &map).unwrap();
        let file = std::fs::read_dir(tmp.path().join("backups")).unwrap().next().unwrap().unwrap().path();
        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        assert_eq!(json["device"], via::AIR75);
        assert_eq!(json["layers"][7][101], 0x7e02);
        assert_eq!(json["layers"][0][0], 1);
    }
}
