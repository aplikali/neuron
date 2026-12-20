//! Portable lighting design. No profile, serial number or local preference keys.
use super::{Light, Model, Motion, check_name, parse_hex};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::Path;

const MAX_BYTES: u64 = 8192;
const INVALID: &str = "Fichier de modèle invalide ou version non prise en charge.";
const READ: &str = "Impossible de lire ce fichier JSON.";
const WRITE: &str = "Impossible d’exporter ce modèle.";
const EXTENSION: &str = "Choisis un fichier avec l’extension .json.";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    version: u8,
    name: String,
    mouse: String,
    zones: Vec<Zone>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Zone {
    zone: String,
    effect: String,
    color: String,
    brightness: u8,
    enabled: bool,
}

fn names(naga: bool) -> [&'static str; 3] {
    ["wheel", "logo", if naga { "plate12" } else { "base" }]
}

fn encode(model: &Model) -> Result<Vec<u8>, &'static str> {
    let zones = model
        .zones
        .iter()
        .zip(names(model.naga))
        .map(|(light, name)| Zone {
            zone: name.into(),
            effect: match light.motion {
                Motion::Fixed => "fixed",
                Motion::Breathing => "breathing",
                Motion::Spectrum => "spectrum",
            }
            .into(),
            color: format!("#{:06X}", light.color),
            brightness: light.level,
            enabled: light.enabled,
        })
        .collect();
    let data = Document {
        version: 1,
        name: model.name.clone(),
        mouse: if model.naga { "naga" } else { "basilisk" }.into(),
        zones,
    };
    serde_json::to_vec_pretty(&data).map_err(|_| WRITE)
}

fn decode(bytes: &[u8]) -> Option<Model> {
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let doc: Document = serde_json::from_slice(bytes).ok()?;
    // Derived struct deserializers also accept positional arrays. Require named objects.
    if doc.version != 1
        || serde_json::to_value(&doc).ok()? != serde_json::from_slice::<serde_json::Value>(bytes).ok()?
    {
        return None;
    }
    check_name(&[], &doc.name).ok()?;
    let naga = match doc.mouse.as_str() {
        "naga" => true,
        "basilisk" => false,
        _ => return None,
    };
    if doc.zones.len() != 3 && !(naga && doc.zones.len() == 2) {
        return None;
    }
    let mut zones = Vec::new();
    for (zone, expected) in doc.zones.into_iter().zip(names(naga)) {
        if zone.zone != expected || zone.brightness > 100 || zone.color.len() != 7 || !zone.color.starts_with('#') {
            return None;
        }
        let motion = match zone.effect.as_str() {
            "fixed" => Motion::Fixed,
            "breathing" => Motion::Breathing,
            "spectrum" => Motion::Spectrum,
            _ => return None,
        };
        zones.push(Light { motion, color: parse_hex(&zone.color)?, level: zone.brightness, enabled: zone.enabled });
    }
    Some(Model { name: doc.name, naga, zones })
}

fn check_path(path: &Path) -> Result<(), &'static str> {
    if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("json")) { Ok(()) } else { Err(EXTENSION) }
}

pub(super) fn read(path: &Path) -> Result<Model, &'static str> {
    check_path(path)?;
    if !path.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() <= MAX_BYTES) {
        return Err("Choisis un fichier JSON ordinaire de 8 Kio maximum.");
    }
    let mut options = std::fs::File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use rustix::fs::OFlags;
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32);
    }
    let file = options.open(path).map_err(|_| READ)?;
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return Err(READ);
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).map_err(|_| READ)?;
    decode(&bytes).ok_or(INVALID)
}

pub(super) fn export(path: &Path, model: &Model) -> Result<(), &'static str> {
    check_path(path)?;
    let bytes = encode(model)?;
    // Exclusive creation also works on volumes without hard links. Never unlink
    // by name on failure, since another file may have taken its place.
    let mut file = std::fs::File::create_new(path).map_err(|error| match error.kind() {
        std::io::ErrorKind::AlreadyExists => "Neuron ne remplace jamais un fichier existant. Choisis un autre nom.",
        _ => WRITE,
    })?;
    file.write_all(&bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| "Export interrompu. Le fichier créé peut être incomplet.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lighting_library_file_is_portable_and_does_not_replace_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("model.JSON");
        let mut model = super::super::tests::sample();
        export(&path, &model).unwrap();
        assert_eq!(read(&path), Ok(model.clone()));
        let with_bom = [b"\xEF\xBB\xBF".as_slice(), &std::fs::read(&path).unwrap()].concat();
        assert_eq!(decode(&with_bom), Some(model.clone()));
        model.name = "Autre".to_owned();
        assert!(export(&path, &model).is_err());
        assert_ne!(read(&path).unwrap().name, model.name);
        let invalid = dir.path().join("other.txt");
        assert_eq!(export(&invalid, &model), Err(EXTENSION));
        assert!(!invalid.exists());
        model.naga = false;
        assert_eq!(decode(&encode(&model).unwrap()), Some(model.clone()));
        model.naga = true;
        model.zones.pop();
        assert_eq!(decode(&encode(&model).unwrap()), Some(model));
    }

    #[test]
    fn lighting_library_file_rejects_noncanonical_shapes_and_unsafe_inputs() {
        let model = super::super::tests::sample();
        let data = String::from_utf8(encode(&model).unwrap()).unwrap();
        for (old, new) in [
            (r#""version": 1"#, r#""version": 2"#),
            (r#""version": 1"#, r#""version": 1, "version": 1"#),
            (r#""name":"#, r#""serial":"secret","name":"#),
            ("Crépuscule ✨", " "),
            ("naga", "basilisk"),
            ("plate12", "base"),
            ("wheel", "logo"),
            ("spectrum", "flash"),
            ("#123456", "#FF"),
            (r#""brightness": 23"#, r#""brightness": 101"#),
        ] {
            let bad = data.replace(old, new);
            assert_ne!(bad, data);
            assert_eq!(decode(bad.as_bytes()), None);
        }
        let mut value = serde_json::from_str::<serde_json::Value>(&data).unwrap();
        value["zones"][0] = serde_json::json!(["wheel", "fixed", "#FFFFFF", 1, true]);
        assert!(decode(&serde_json::to_vec(&value).unwrap()).is_none());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("invalid.json");
        std::fs::write(&path, format!("{data}{}", " ".repeat(MAX_BYTES as usize))).unwrap();
        assert!(read(&path).is_err());
        #[cfg(unix)]
        {
            let link = dir.path().join("link.json");
            std::fs::write(&path, &data).unwrap();
            std::os::unix::fs::symlink(&path, &link).unwrap();
            assert!(read(&link).is_err());
            assert!(export(&link, &model).is_err());
            let fifo = dir.path().join("pipe.json");
            assert!(std::process::Command::new("mkfifo").arg(&fifo).status().unwrap().success());
            assert!(read(&fifo).is_err());
        }
    }
}
