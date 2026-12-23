//! Neuron's configuration folder: one JSON file per profile in `profiles/`, `shortcuts.json`,
//! `settings.json`, the script modules in `scripts/`, and in `backups/` what a device's memory held
//! before Neuron wrote to it. While routing remaps Caps Lock, `caps-lock.json` holds what to put back.
//!
//! A profile's id is its file name without `.json`: `profiles/desk.json` is the profile `desk`.
//! The app shows the profile's `name`, so renaming a profile keeps its id, and copying a file is
//! enough to make a new profile.

mod backup;
pub use backup::restore::{FileChange, INPUT_CONFIRMATION, RestorePlan};

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub use neuron_core::ProfileId;
use neuron_core::{Profile, Shortcuts};
use neuron_devices::razer::tartarus::StickMode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::units::Units;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Manual profile. When unset or gone, the first profile by name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_profile: Option<ProfileId>,
    /// Temporary profile choices keyed by application bundle identifier.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub applications: BTreeMap<String, AppProfile>,
    /// Routing paused: every device behaves according to its neutral configuration.
    pub paused: bool,
    /// What Neuron does with each device's profiles when routing starts and stops, by device id
    /// (`razer:PM2414H26300793`, or `1532:00e8` for a device with no serial number Neuron reads). A
    /// device left out gets the default.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub devices: BTreeMap<String, Switching>,
    /// The names given to a keyboard's own layers or a mouse's own profiles, by device id and number
    /// from 1: the keyboard keeps none, and Bazecor keeps its own on its computer; profiles Neuron
    /// creates on a Razer mouse have no name area.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub layer_names: BTreeMap<String, BTreeMap<u8, String>>,
    /// Local direction mapping by keypad and onboard profile number.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub stick_tuning: BTreeMap<String, BTreeMap<u8, StickTuning>>,
    /// The names the user gave devices, by device id: two identical mice, for one.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub device_names: BTreeMap<String, String>,
    /// Where Neuron has met each physical unit (`units`).
    #[serde(skip_serializing_if = "Units::is_empty")]
    pub units: Units,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppProfile {
    pub name: String,
    pub profile: ProfileId,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StickTurn {
    #[default]
    None,
    Left,
    Right,
    Half,
}

/// Who owns the Tartarus XInput interface. Only the combined mode reads
/// OpenJoystickDriver's already published controller.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StickRoute {
    #[default]
    Neuron,
    Gamepad,
    Both,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StickTuning {
    pub route: StickRoute,
    // Both digital modes use the same D-pad. An existing analog gamepad
    // preference must not silently disable local directions on upgrade.
    pub dpad_route: StickRoute,
    pub dpad_turn: StickTurn,
    pub cardinal_only: bool,
    pub turn: StickTurn,
    pub deadzone: u8,
}

impl Default for StickTuning {
    fn default() -> Self {
        Self {
            route: StickRoute::Neuron,
            dpad_route: StickRoute::Neuron,
            dpad_turn: StickTurn::None,
            cardinal_only: false,
            turn: StickTurn::None,
            deadzone: 30,
        }
    }
}

impl StickTuning {
    pub const MIN: u8 = 10;
    pub const MAX: u8 = 60;

    pub fn route_for(self, mode: Option<StickMode>) -> StickRoute {
        match mode {
            Some(StickMode::FourWay | StickMode::EightWay) => self.dpad_route,
            _ => self.route,
        }
    }

    pub fn mapper(self) -> neuron_core::StickMapperConfig {
        // User-selected turn relative to the directions the controller reports.
        let rotation = match self.turn {
            StickTurn::None => 0.,
            StickTurn::Left => 90.,
            StickTurn::Right => 270.,
            StickTurn::Half => 180.,
        };
        neuron_core::StickMapperConfig {
            rotation,
            deadzone: f64::from(self.deadzone.clamp(Self::MIN, Self::MAX)) / 100.,
            diagonal_width: if self.cardinal_only { 0. } else { 45. },
            ..Default::default()
        }
    }
}

impl Settings {
    // Keep an invalid local override from discarding unrelated settings. The
    // recovery screen still uses strict deserialization of the original file.
    fn load(text: &str) -> Result<Self, String> {
        let mut data: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let tuning = data.as_object_mut().ok_or("expected a JSON object")?.remove("stick_tuning");
        let mut settings: Self = serde_json::from_value(data).map_err(|e| e.to_string())?;
        if let Some(Value::Object(devices)) = tuning {
            for (device, slots) in devices {
                let Value::Object(slots) = slots else { continue };
                for (number, value) in slots {
                    if let Ok(slot @ 1..=4) = number.parse::<u8>()
                        && let Ok(tuning) = serde_json::from_value::<StickTuning>(value)
                        && (StickTuning::MIN..=StickTuning::MAX).contains(&tuning.deadzone)
                    {
                        settings.stick_tuning.entry(device.clone()).or_default().insert(slot, tuning);
                    }
                }
            }
        }
        Ok(settings)
    }

    /// Gives what the settings say of the device `from` to `to`, another name of the same device,
    /// where they say nothing of `to` yet: what they say of `to` already stays, and what `from` had
    /// in its place stays `from`'s. Returns whether anything changed.
    pub fn rename_device(&mut self, from: &str, to: &str) -> bool {
        let mut changed = false;
        if !self.devices.contains_key(to)
            && let Some(switching) = self.devices.remove(from)
        {
            self.devices.insert(to.to_string(), switching);
            changed = true;
        }
        if !self.device_names.contains_key(to)
            && let Some(name) = self.device_names.remove(from)
        {
            self.device_names.insert(to.to_string(), name);
            changed = true;
        }
        changed |= move_slots(&mut self.layer_names, from, to);
        changed |= move_slots(&mut self.stick_tuning, from, to);
        changed
    }
}

fn move_slots<T: Default>(map: &mut BTreeMap<String, BTreeMap<u8, T>>, from: &str, to: &str) -> bool {
    let mut changed = false;
    if let Some(mut names) = map.remove(from) {
        let kept = map.entry(to.to_string()).or_default();
        names.retain(|layer, name| {
            let moves = !kept.contains_key(layer);
            if moves {
                kept.insert(*layer, std::mem::take(name));
                changed = true;
            }
            !moves
        });
        if kept.is_empty() {
            map.remove(to);
        }
        if !names.is_empty() {
            map.insert(from.to_string(), names);
        }
    }
    changed
}

/// The profile Neuron puts a device on (a layer, on a keyboard) when routing starts, at launch or
/// when a pause ends, and when it stops, at a pause or when Neuron quits. Numbered from 1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Switching {
    pub start: OnStart,
    pub stop: OnStop,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnStart {
    /// The profile in this slot.
    Profile(u8),
    /// Nothing changes. Also what earlier versions' `neuron`, Neuron's own profile, reads as once
    /// `adopt_neuron_profiles` found none.
    #[default]
    #[serde(alias = "neuron")]
    Keep,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnStop {
    /// Back to the profile the device used before Neuron switched it when routing started, unless
    /// it is no longer on the profile Neuron put it on.
    #[default]
    Previous,
    /// The profile in this slot.
    Profile(u8),
    /// Nothing changes.
    Keep,
}

/// A `settings.json` Neuron could not read at launch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnreadableSettings {
    /// The name the file has now, in the configuration folder.
    pub kept: String,
    pub message: String,
}

/// A profile file that could not be read, so it is left out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileError {
    pub id: ProfileId,
    pub message: String,
}

#[derive(Clone, Debug, Default)]
pub struct Profiles {
    pub valid: BTreeMap<ProfileId, Profile>,
    pub errors: Vec<ProfileError>,
}

impl Profiles {
    /// Whether a profile file, readable or not, has the id `id`.
    pub fn contains(&self, id: &str) -> bool {
        self.valid.contains_key(id) || self.errors.iter().any(|error| error.id == id)
    }

    /// An unused id for a new profile named `name`: the name in lowercase ASCII letters and digits
    /// separated by dashes (`"Élden Ring"` gives `elden-ring`), numbered when taken here or in
    /// `skip`.
    pub fn new_id(&self, name: &str, skip: &[ProfileId]) -> ProfileId {
        let mut slug = String::new();
        for c in name.chars().flat_map(char::to_lowercase) {
            let folded = match c {
                'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => "a",
                'ç' => "c",
                'è' | 'é' | 'ê' | 'ë' => "e",
                'ì' | 'í' | 'î' | 'ï' => "i",
                'ñ' => "n",
                'ò' | 'ó' | 'ô' | 'õ' | 'ö' => "o",
                'ù' | 'ú' | 'û' | 'ü' => "u",
                'ý' | 'ÿ' => "y",
                'æ' => "ae",
                'œ' => "oe",
                c if c.is_ascii_alphanumeric() => {
                    slug.push(c);
                    continue;
                }
                _ => "-",
            };
            slug.push_str(folded);
        }
        let slug: Vec<&str> = slug.split('-').filter(|part| !part.is_empty()).collect();
        let base = if slug.is_empty() { "profile".to_string() } else { slug.join("-") };
        (1..)
            .map(|n| if n == 1 { base.clone() } else { format!("{base}-{n}") })
            .find(|id| !self.contains(id) && !skip.contains(id))
            .expect("some number is free")
    }

    /// Ids sorted by profile name, as the app lists them.
    pub fn ids_by_name(&self) -> Vec<&ProfileId> {
        let mut ids: Vec<&ProfileId> = self.valid.keys().collect();
        ids.sort_by_cached_key(|id| (self.valid[*id].name.to_lowercase(), (*id).clone()));
        ids
    }
}

#[derive(Clone)]
pub struct Config {
    dir: PathBuf,
}

impl Config {
    pub fn new(dir: impl Into<PathBuf>) -> Config {
        Config { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn profiles_dir(&self) -> PathBuf {
        self.dir.join("profiles")
    }

    /// The keyboard mappings routing has to put back (`input::restore_caps_lock`), there only while
    /// it changes some.
    pub fn caps_lock_file(&self) -> PathBuf {
        self.dir.join("caps-lock.json")
    }

    /// Reads every `*.json` file of the profiles folder. A file that cannot be read or parsed is
    /// reported and left out; the others still load.
    pub fn load_profiles(&self) -> io::Result<Profiles> {
        let mut profiles = Profiles::default();
        let entries = match fs::read_dir(self.profiles_dir()) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(profiles),
            Err(e) => return Err(e),
        };
        for entry in entries {
            let path = entry?.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Some(id) = path.file_stem().and_then(|s| s.to_str()).map(str::to_string) else {
                continue;
            };
            let parsed = fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|text| parse_profile(&text));
            match parsed {
                Ok(profile) => {
                    profiles.valid.insert(id, profile);
                }
                Err(message) => profiles.errors.push(ProfileError { id, message }),
            }
        }
        profiles.errors.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(profiles)
    }

    /// Reads the profile `id` from its file, as it is now.
    pub fn load_profile(&self, id: &str) -> Result<Profile, String> {
        let path = self.profiles_dir().join(format!("{id}.json"));
        fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|text| parse_profile(&text))
    }

    pub fn save_profile(&self, id: &str, profile: &Profile) -> io::Result<()> {
        write_json(&self.profiles_dir().join(format!("{id}.json")), profile)
    }

    /// Writes a new profile, failing with `AlreadyExists` rather than replacing a file of that
    /// name, which may have appeared since the folder was read or differ only by case.
    pub fn create_profile(&self, id: &str, profile: &Profile) -> io::Result<()> {
        let text = serde_json::to_string_pretty(profile).map_err(io::Error::other)?;
        fs::create_dir_all(self.profiles_dir())?;
        let mut file =
            fs::OpenOptions::new().write(true).create_new(true).open(self.profiles_dir().join(format!("{id}.json")))?;
        file.write_all(format!("{text}\n").as_bytes())
    }

    pub fn delete_profile(&self, id: &str) -> io::Result<()> {
        fs::remove_file(self.profiles_dir().join(format!("{id}.json")))
    }

    /// The shortcut list; empty when the file is missing. A file that cannot be read gives an
    /// error, and no shortcut.
    pub fn load_shortcuts(&self) -> Result<Shortcuts, String> {
        match fs::read_to_string(self.dir.join("shortcuts.json")) {
            Ok(text) => serde_json::from_str(&text).map_err(|e| e.to_string()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Shortcuts::default()),
            Err(e) => Err(e.to_string()),
        }
    }

    pub fn save_shortcuts(&self, shortcuts: &Shortcuts) -> io::Result<()> {
        write_json(&self.dir.join("shortcuts.json"), shortcuts)
    }

    /// The script modules, by name: each `*.js` file of `scripts/` and its code. None without the
    /// folder. A file that cannot be read as text is left out, as the script engine does.
    pub fn load_scripts(&self) -> io::Result<Vec<(String, String)>> {
        let entries = match fs::read_dir(self.dir.join("scripts")) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let mut scripts = Vec::new();
        for entry in entries {
            let path = entry?.path();
            if path.extension().and_then(|e| e.to_str()) != Some("js") || !path.is_file() {
                continue;
            }
            if let (Some(name), Ok(code)) = (path.file_stem().and_then(|s| s.to_str()), fs::read_to_string(&path)) {
                scripts.push((name.to_string(), code));
            }
        }
        scripts.sort();
        Ok(scripts)
    }

    pub fn read_script(&self, name: &str) -> io::Result<String> {
        fs::read_to_string(self.script_path(name)?)
    }

    /// Replaces a module's code. A module gone from the folder stays gone: only `create_script`
    /// makes one.
    pub fn save_script(&self, name: &str, code: &str) -> io::Result<()> {
        let path = self.script_path(name)?;
        if !path.is_file() {
            return Err(io::Error::new(io::ErrorKind::NotFound, format!("{name}.js n’existe plus")));
        }
        write_atomically(&path, code)
    }

    /// Writes a new module, failing with `AlreadyExists` rather than replacing a file of that name.
    pub fn create_script(&self, name: &str, code: &str) -> io::Result<()> {
        let path = self.script_path(name)?;
        fs::create_dir_all(self.dir.join("scripts"))?;
        fs::OpenOptions::new().write(true).create_new(true).open(path)?.write_all(code.as_bytes())
    }

    pub fn delete_script(&self, name: &str) -> io::Result<()> {
        fs::remove_file(self.script_path(name)?)
    }

    /// A module's file. Its name is what snippets call it by, so it follows the script engine's
    /// rule: a letter or `_`, then letters, digits or `_`.
    fn script_path(&self, name: &str) -> io::Result<PathBuf> {
        let valid = name.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !valid {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("invalid module name: {name}")));
        }
        Ok(self.dir.join("scripts").join(format!("{name}.js")))
    }

    /// The saved settings; defaults when the file is missing or unreadable.
    pub fn load_settings(&self) -> Settings {
        fs::read_to_string(self.dir.join("settings.json"))
            .ok()
            .and_then(|text| Settings::load(&text).ok())
            .unwrap_or_default()
    }

    /// The settings to launch with; defaults when the file is missing. A file Neuron cannot read is
    /// renamed first, as the next save would replace it, and Neuron starts paused: the file may have
    /// said so.
    pub fn open_settings(&self) -> (Settings, Option<UnreadableSettings>) {
        const FILE: &str = "settings.json";
        let path = self.dir.join(FILE);
        let message = match fs::read_to_string(&path) {
            Ok(text) => match Settings::load(&text) {
                Ok(settings) => return (settings, None),
                Err(message) => message,
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => return (Settings::default(), None),
            Err(e) => e.to_string(),
        };
        // A rename in the same folder keeps the file whatever is wrong with it. Where it fails, saving,
        // which also ends with one, fails too.
        let renamed = backup_stem("settings-unreadable").and_then(|stem| {
            let kept = free_path(&self.dir, &stem, "json");
            fs::rename(&path, &kept)?;
            Ok(kept)
        });
        let kept = match renamed {
            Ok(kept) => kept.file_name().expect("a file name").to_string_lossy().into_owned(),
            Err(e) => {
                eprintln!("[config] {FILE} cannot be renamed: {e}");
                FILE.into()
            }
        };
        (Settings { paused: true, ..Settings::default() }, Some(UnreadableSettings { kept, message }))
    }

    pub fn save_settings(&self, settings: &Settings) -> io::Result<()> {
        write_json(&self.dir.join("settings.json"), settings)
    }
}

impl Config {
    /// Earlier versions kept a profile of their own on a Razer mouse, in its last slot, with a record
    /// in `devices/`, and put the mouse on it when routing started. That profile is now one of the
    /// user's: the mouse still goes to it where it did, by its slot, and it keeps the name "Neuron"
    /// unless the user gave it another. A Dygma keyboard's record, from when Neuron kept a layer of
    /// its own there, only goes: that layer already is one of the user's. Settings Neuron cannot
    /// read stay as they are, with the records.
    pub fn adopt_neuron_profiles(&self) -> io::Result<()> {
        let folder = self.dir.join("devices");
        let entries = match fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        };
        // The files Neuron wrote, `<vendor>-<product>.json`, with the slot to adopt.
        let mut records = Vec::new();
        for entry in entries {
            let path = entry?.path();
            let name = path.file_name().and_then(|name| name.to_str()).and_then(|name| name.strip_suffix(".json"));
            let Some(device) = name.map(|name| name.replacen('-', ":", 1)).filter(|device| is_device_id(device)) else {
                continue;
            };
            if !path.is_file() {
                continue;
            }
            if crate::is_dygma(&device) {
                records.push((path, device, None));
                continue;
            }
            let record: Option<Value> =
                fs::read_to_string(&path).ok().and_then(|text| serde_json::from_str(&text).ok());
            if let Some(slot) =
                record.and_then(|record| record["slot"].as_u64()).and_then(|slot| u8::try_from(slot).ok())
            {
                records.push((path, device, Some(slot)));
            }
        }
        let path = self.dir.join("settings.json");
        let mut settings = None;
        if records.iter().any(|(.., slot)| slot.is_some()) {
            let mut value = match fs::read_to_string(&path) {
                Ok(text) => serde_json::from_str(&text).map_err(io::Error::other)?,
                Err(e) if e.kind() == io::ErrorKind::NotFound => json!({}),
                Err(e) => return Err(e),
            };
            if !value.is_object() || serde_json::from_value::<Settings>(value.clone()).is_err() {
                return Err(io::Error::other("settings.json cannot be read"));
            }
            for (_, device, slot) in &records {
                let Some(slot) = slot else { continue };
                let start = &mut value["devices"][device.as_str()]["start"];
                if start.is_null() || start == "neuron" {
                    *start = json!({ "profile": slot });
                }
                let name = &mut value["layer_names"][device.as_str()][slot.to_string()];
                if name.is_null() {
                    *name = json!("Neuron");
                }
            }
            settings = Some(value);
        }
        // The records go first: one left after the settings changed would adopt its profile again at
        // the next launch, over what the user picked since.
        for (record, ..) in &records {
            fs::remove_file(record)?;
        }
        // Gone once empty; anything else in it stays.
        let _ = fs::remove_dir(&folder);
        match settings {
            Some(settings) => write_json(&path, &settings),
            None => Ok(()),
        }
    }
}

/// Whether `device` is a device id, `vendor:product` in hex.
fn is_device_id(device: &str) -> bool {
    device.split_once(':').is_some_and(|(vendor, product)| {
        [vendor, product].iter().all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_hexdigit()))
    })
}

/// Reads a profile file, written by this version or an earlier one. The file follows on the next save.
pub fn parse_profile(text: &str) -> Result<Profile, String> {
    let mut profile: Profile = serde_json::from_str(text).or_else(|error| {
        let mut value: Value = serde_json::from_str(text).map_err(|_| error.to_string())?;
        if !upgrade(&mut value) {
            return Err(error.to_string());
        }
        serde_json::from_value(value).map_err(|e| e.to_string())
    })?;
    profile.name_legacy_keys();
    Ok(profile)
}

/// Turns the `dpi` and `dpi_hold` actions of earlier versions, which acted on the mouse the input
/// belongs to, into `device` actions that name it. Returns whether anything changed.
fn upgrade(profile: &mut Value) -> bool {
    let mut changed = false;
    let layers = profile.get_mut("layers").and_then(Value::as_array_mut).into_iter().flatten();
    for devices in layers.filter_map(|layer| layer.get_mut("devices")?.as_object_mut()) {
        for (device, inputs) in
            devices.iter_mut().filter_map(|(device, inputs)| Some((device, inputs.as_object_mut()?)))
        {
            for action in inputs.values_mut() {
                if matches!(action.get("type").and_then(Value::as_str), Some("dpi" | "dpi_hold")) {
                    *action = json!({ "type": "device", "device": device, "command": action.take() });
                    changed = true;
                }
            }
        }
    }
    changed
}

pub(crate) fn write_json(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let text = serde_json::to_string_pretty(value).map_err(io::Error::other)?;
    write_atomically(path, &format!("{text}\n"))
}

impl Config {
    /// Keeps `text`, what a device held before Neuron changed it, in `backups/` of the
    /// configuration folder, as `<name>-<UTC date and time>.txt`, never over an earlier backup
    /// (`-2`, `-3`… within the same second). Returns the file.
    pub fn save_backup(&self, name: &str, text: &str) -> io::Result<PathBuf> {
        let path = free_path(&self.dir.join("backups"), &backup_stem(name)?, "txt");
        write_atomically(&path, text)?;
        Ok(path)
    }
}

/// `<stem>.<extension>` in `folder`, or `<stem>-2.<extension>`, `-3`… where that is taken.
fn free_path(folder: &Path, stem: &str, extension: &str) -> PathBuf {
    (1..)
        .map(|n| match n {
            1 => folder.join(format!("{stem}.{extension}")),
            n => folder.join(format!("{stem}-{n}.{extension}")),
        })
        .find(|path| !path.exists())
        .expect("a free name")
}

pub(crate) fn backup_stem(name: &str) -> io::Result<String> {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(io::Error::other)?;
    Ok(format!("{name}-{}", utc(since.as_secs())))
}

/// `2026-12-08-183005` for a time in seconds since 1970, in UTC (days to a civil date after Howard
/// Hinnant's `civil_from_days`).
fn utc(seconds: u64) -> String {
    let (days, time) = ((seconds / 86_400) as i64, seconds % 86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let (hour, minute, second) = (time / 3_600, time % 3_600 / 60, time % 60);
    format!("{year:04}-{month:02}-{day:02}-{hour:02}{minute:02}{second:02}")
}

/// Writes next to the target, then renames, so a crash never leaves half a file.
fn write_atomically(path: &Path, text: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    fs::write(&tmp, text)?;
    fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use neuron_core::{DeviceId, Layer};

    /// A fresh folder under the system temp dir, removed when dropped.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> TempDir {
            let dir = std::env::temp_dir().join(format!("neuron-config-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn profile(name: &str) -> Profile {
        Profile { name: name.into(), layers: vec![Layer::new("base", "Base")] }
    }

    #[test]
    fn a_missing_folder_has_no_profiles_and_default_settings() {
        let dir = TempDir::new("missing");
        let config = Config::new(&dir.0);
        assert!(config.load_profiles().unwrap().valid.is_empty());
        assert_eq!(config.load_settings(), Settings::default());
    }

    #[test]
    fn stick_diagonals_round_trip_independently_of_their_axes() {
        use neuron_core::{Action, Key};
        let dir = TempDir::new("diagonals");
        let config = Config::new(&dir.0);
        let mut p = profile("Game");
        p.layers[0] = Layer::new("base", "Base")
            .bind("pad", "stick:up", Action::keys(&[Key::W]))
            .bind("pad", "stick:right", Action::keys(&[Key::D]))
            .bind("pad", "stick:up_right", Action::keys(&[Key::E]));
        p.layers.push(Layer::new("other", "Other").bind("pad", "stick:up_right", Action::Disabled));
        config.save_profile("game", &p).unwrap();
        assert_eq!(config.load_profiles().unwrap().valid["game"], p);
    }

    #[test]
    fn profiles_are_named_after_their_file_and_listed_by_name() {
        let dir = TempDir::new("profiles");
        let config = Config::new(&dir.0);
        config.save_profile("desk", &profile("Bureau")).unwrap();
        config.save_profile("elden", &profile("Elden Ring")).unwrap();
        config.save_profile("apex", &profile("Zeta")).unwrap();
        fs::write(config.profiles_dir().join("notes.txt"), "not a profile").unwrap();
        let profiles = config.load_profiles().unwrap();
        assert_eq!(profiles.valid["desk"].name, "Bureau");
        assert_eq!(profiles.ids_by_name(), ["desk", "elden", "apex"]);
        assert!(profiles.errors.is_empty());
    }

    #[test]
    fn new_profiles_get_an_unused_id_from_their_name() {
        let dir = TempDir::new("new-id");
        let config = Config::new(&dir.0);
        config.save_profile("elden-ring", &profile("Elden Ring")).unwrap();
        fs::write(config.profiles_dir().join("broken.json"), "{").unwrap();
        let profiles = config.load_profiles().unwrap();
        assert_eq!(profiles.new_id("Élden Ring", &[]), "elden-ring-2");
        assert_eq!(profiles.new_id("Élden Ring", &["elden-ring-2".into()]), "elden-ring-3");
        assert_eq!(profiles.new_id("  Path of Exile 2 !", &[]), "path-of-exile-2");
        assert_eq!(profiles.new_id("Broken", &[]), "broken-2");
        assert_eq!(profiles.new_id("Bœuf & Ça", &[]), "boeuf-ca");
        assert_eq!(profiles.new_id("⌘", &[]), "profile");
        // A file that appeared since the folder was read is never replaced.
        let created = profile("Nouveau");
        assert_eq!(
            config.create_profile("elden-ring", &created).map_err(|e| e.kind()),
            Err(io::ErrorKind::AlreadyExists)
        );
        assert_eq!(config.load_profiles().unwrap().valid["elden-ring"].name, "Elden Ring");
        config.create_profile("nouveau", &created).unwrap();
        config.delete_profile("elden-ring").unwrap();
        assert_eq!(config.load_profiles().unwrap().valid.keys().collect::<Vec<_>>(), ["nouveau"]);
    }

    #[test]
    fn a_broken_file_is_reported_and_the_others_still_load() {
        let dir = TempDir::new("broken");
        let config = Config::new(&dir.0);
        config.save_profile("desk", &profile("Bureau")).unwrap();
        fs::write(config.profiles_dir().join("broken.json"), "{ \"name\": ").unwrap();
        let profiles = config.load_profiles().unwrap();
        assert_eq!(profiles.valid.keys().collect::<Vec<_>>(), ["desk"]);
        assert_eq!(profiles.errors.len(), 1);
        assert_eq!(profiles.errors[0].id, "broken");
    }

    #[test]
    fn dpi_actions_of_earlier_versions_become_commands_of_their_mouse() {
        let dir = TempDir::new("upgrade");
        let config = Config::new(&dir.0);
        fs::create_dir_all(config.profiles_dir()).unwrap();
        let old = r#"{ "name": "Old", "layers": [ { "id": "base", "name": "Base", "devices": {
            "1532:00e8": { "forward": { "type": "dpi_hold", "dpi": 400 }, "back": { "type": "keys", "keys": ["a"] } },
            "1532:00ab": { "dpi": { "type": "dpi", "step": "down" } }
        } } ] }"#;
        fs::write(config.profiles_dir().join("old.json"), old).unwrap();
        let profiles = config.load_profiles().unwrap();
        let bindings = &profiles.valid["old"].layers[0].devices;
        let device = |device: &str, command| neuron_core::Action::Device { device: device.into(), command };
        let naga = &bindings[&DeviceId::from("1532:00e8")];
        assert_eq!(naga[&"forward".into()], device("1532:00e8", neuron_core::DeviceCommand::DpiHold { dpi: 400 }));
        assert_eq!(naga[&"back".into()], neuron_core::Action::keys(&[neuron_core::Key::A]));
        let step = neuron_core::DeviceCommand::Dpi { step: neuron_core::DpiStep::Down };
        assert_eq!(bindings[&DeviceId::from("1532:00ab")][&"dpi".into()], device("1532:00ab", step));
        // A broken file still says where it breaks.
        fs::write(config.profiles_dir().join("old.json"), "{ \"name\": \"Old\", \"layers\": [ 1 ] }").unwrap();
        assert!(config.load_profiles().unwrap().errors[0].message.contains("line 1"));
    }

    #[test]
    fn script_modules_are_files_named_as_snippets_call_them() {
        let dir = TempDir::new("scripts");
        let config = Config::new(dir.0.clone());
        assert_eq!(config.load_scripts().unwrap(), vec![]);
        config.create_script("chars", "export function next() {}\n").unwrap();
        assert_eq!(config.create_script("chars", "").unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        config.save_script("chars", "export function commit() {}\n").unwrap();
        fs::write(dir.0.join("scripts/notes.txt"), "not a module").unwrap();
        assert_eq!(config.load_scripts().unwrap(), vec![("chars".into(), "export function commit() {}\n".into())]);
        // A name snippets could not call, or one that leaves the folder, is refused.
        for name in ["../chars", "2d", "my-module", ""] {
            assert_eq!(config.save_script(name, "").unwrap_err().kind(), io::ErrorKind::InvalidInput, "{name}");
        }
        config.delete_script("chars").unwrap();
        assert_eq!(config.load_scripts().unwrap(), vec![]);
        // Saving never brings a deleted module back.
        assert_eq!(config.save_script("chars", "").unwrap_err().kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn saved_shortcuts_read_back() {
        let dir = TempDir::new("shortcuts-save");
        let config = Config::new(dir.0.clone());
        let shortcuts: Shortcuts = serde_json::from_str(include_str!("../examples/shortcuts.json")).unwrap();
        config.save_shortcuts(&shortcuts).unwrap();
        assert_eq!(config.load_shortcuts(), Ok(shortcuts));
    }

    #[test]
    fn neuron_s_old_profiles_become_the_user_s() {
        let dir = TempDir::new("adopt");
        let config = Config::new(&dir.0);
        // Nothing to adopt.
        config.adopt_neuron_profiles().unwrap();
        assert!(!dir.0.join("settings.json").exists());
        fs::create_dir_all(dir.0.join("devices")).unwrap();
        // Settings Neuron cannot read: nothing changes.
        fs::write(dir.0.join("devices/1532-00e8.json"), r#"{ "slot": 5, "previous": 1 }"#).unwrap();
        fs::write(dir.0.join("settings.json"), r#"{ "paused": "true" }"#).unwrap();
        assert!(config.adopt_neuron_profiles().is_err());
        assert!(dir.0.join("devices/1532-00e8.json").exists());
        assert_eq!(fs::read_to_string(dir.0.join("settings.json")).unwrap(), r#"{ "paused": "true" }"#);
        fs::write(dir.0.join("devices/1532-00ab.json"), r#"{ "slot": 5 }"#).unwrap();
        // The Defy's layer 10, from when Neuron kept one there, is already the user's.
        fs::write(dir.0.join("devices/35ef-0010.json"), r#"{ "slot": 10 }"#).unwrap();
        // Not Neuron's: stays.
        fs::write(dir.0.join("devices/1532-0099.bak"), r#"{ "slot": 5 }"#).unwrap();
        let settings = r#"{
            "active_profile": "desk",
            "devices": {
                "1532:00ab": { "start": "keep", "stop": "keep" },
                "1532:0099": { "start": "neuron" }
            },
            "layer_names": { "1532:00ab": { "5": "Mine" } }
        }"#;
        fs::write(dir.0.join("settings.json"), settings).unwrap();
        config.adopt_neuron_profiles().unwrap();
        let settings = config.load_settings();
        assert_eq!(settings.active_profile.as_deref(), Some("desk"));
        // The Naga went to Neuron's profile when routing started: it still does.
        let naga = Switching { start: OnStart::Profile(5), stop: OnStop::Previous };
        let kept = Switching { start: OnStart::Keep, stop: OnStop::Keep };
        let none = Switching { start: OnStart::Keep, stop: OnStop::Previous };
        assert_eq!(
            settings.devices,
            [("1532:0099".to_string(), none), ("1532:00ab".to_string(), kept), ("1532:00e8".to_string(), naga)].into()
        );
        let names = |names: &[(u8, &str)]| names.iter().map(|&(n, name)| (n, name.to_string())).collect();
        assert_eq!(
            settings.layer_names,
            [("1532:00ab".to_string(), names(&[(5, "Mine")])), ("1532:00e8".to_string(), names(&[(5, "Neuron")]))]
                .into()
        );
        assert!(!dir.0.join("devices/1532-00e8.json").exists() && !dir.0.join("devices/35ef-0010.json").exists());
        assert!(dir.0.join("devices/1532-0099.bak").exists());
        // Once adopted, a choice the user makes stays.
        config.save_settings(&Settings::default()).unwrap();
        config.adopt_neuron_profiles().unwrap();
        assert_eq!(config.load_settings(), Settings::default());
    }

    #[test]
    fn shortcuts_are_optional_and_a_broken_file_is_an_error() {
        let dir = TempDir::new("shortcuts");
        let config = Config::new(&dir.0);
        assert_eq!(config.load_shortcuts(), Ok(Shortcuts::default()));
        fs::create_dir_all(&dir.0).unwrap();
        let json = r#"{ "shortcuts": [ { "key": "f17", "action": { "type": "text", "text": "(" } } ] }"#;
        fs::write(dir.0.join("shortcuts.json"), json).unwrap();
        assert_eq!(config.load_shortcuts().unwrap().shortcuts.len(), 1);
        fs::write(dir.0.join("shortcuts.json"), "{ \"shortcuts\": [ { \"key\": \"nope\" } ] }").unwrap();
        assert!(config.load_shortcuts().is_err());
    }

    #[test]
    fn the_example_shortcuts_load_without_conflicts() {
        let shortcuts: Shortcuts = serde_json::from_str(include_str!("../examples/shortcuts.json")).unwrap();
        assert!(shortcuts.shortcuts.len() > 20);
        assert_eq!(shortcuts.problems(), vec![]);
    }

    #[test]
    fn backups_are_named_after_their_utc_time() {
        assert_eq!(utc(0), "1970-01-01-000000");
        assert_eq!(utc(1_765_218_605), "2025-12-08-183005");
        assert_eq!(utc(951_782_400), "2000-02-29-000000");
        let dir = TempDir::new("backup");
        let path = Config::new(&dir.0).save_backup("defy-keymap", "1 2 3").unwrap();
        assert!(path.starts_with(dir.0.join("backups")), "{path:?}");
        assert_eq!(fs::read_to_string(&path).unwrap(), "1 2 3");
        // A second one within the same second keeps the first.
        let second = Config::new(&dir.0).save_backup("defy-keymap", "4 5 6").unwrap();
        assert_ne!(second, path);
        assert_eq!(fs::read_to_string(&path).unwrap(), "1 2 3");
    }

    /// A mouse named by its connection before Neuron read its serial number keeps its settings
    /// under its unit, where the unit has none yet.
    #[test]
    fn a_device_renamed_keeps_its_settings() {
        let keep = Switching { start: OnStart::Keep, stop: OnStop::Keep };
        let second = Switching { start: OnStart::Profile(2), stop: OnStop::Previous };
        let mut settings = Settings {
            devices: [("068e:00ac".to_string(), second)].into(),
            layer_names: [
                ("068e:00ac".to_string(), [(2, "Test".to_string()), (3, "Jeux".to_string())].into()),
                ("razer:PM2414H26300793".to_string(), [(2, "Bureau".to_string())].into()),
            ]
            .into(),
            device_names: [("068e:00ac".to_string(), "Souris du salon".to_string())].into(),
            ..Settings::default()
        };
        settings.devices.insert("razer:PM2524H29500804".into(), keep);
        assert!(settings.rename_device("068e:00ac", "razer:PM2414H26300793"));
        assert_eq!(settings.devices["razer:PM2414H26300793"], second);
        let names = &settings.layer_names["razer:PM2414H26300793"];
        assert_eq!((names[&2].as_str(), names[&3].as_str()), ("Bureau", "Jeux"));
        assert!(!settings.devices.contains_key("068e:00ac"));
        assert_eq!(
            settings.device_names,
            [("razer:PM2414H26300793".to_string(), "Souris du salon".to_string())].into()
        );
        // The name the unit had already stays, and the one in its place stays the connection's.
        assert_eq!(settings.layer_names["068e:00ac"], [(2, "Test".to_string())].into());
        assert!(!settings.rename_device("068e:00ac", "razer:PM2414H26300793"));
    }

    #[test]
    fn invalid_stick_overrides_leave_other_slots_and_pause_intact() {
        let text = r#"{"paused":true,"stick_tuning":{"pad":{
            "1":{"turn":"left"},"2":{"turn":"x"},"3":{"deadzone":275},"4":{"deadzone":5}
        }}}"#;
        let settings = Settings::load(text).unwrap();
        assert!(settings.paused);
        let valid = StickTuning { turn: StickTurn::Left, ..Default::default() };
        assert_eq!(settings.stick_tuning["pad"], [(1, valid)].into());
        assert!(serde_json::from_str::<Settings>(text).is_err());
    }

    #[test]
    fn stick_tuning_moves_only_unclaimed_slots_to_the_unit() {
        let mut settings = Settings::default();
        let old = StickTuning { turn: StickTurn::Left, ..Default::default() };
        let new = StickTuning { cardinal_only: true, ..Default::default() };
        settings.stick_tuning.insert("1532:02eb".into(), [(1, old), (4, old)].into());
        settings.stick_tuning.insert("razer:TEST".into(), [(1, new)].into());
        assert!(settings.rename_device("1532:02eb", "razer:TEST"));
        assert_eq!(settings.stick_tuning["razer:TEST"], [(1, new), (4, old)].into());
        assert_eq!(settings.stick_tuning["1532:02eb"], [(1, old)].into());
    }

    #[test]
    fn settings_round_trip_and_survive_a_broken_file() {
        let dir = TempDir::new("settings");
        let config = Config::new(&dir.0);
        let switching = Switching { start: OnStart::Profile(2), stop: OnStop::Keep };
        let devices = [("1532:00e8".to_string(), switching)].into();
        let layer_names = [("35ef:0012".to_string(), [(3, "Games".to_string())].into())].into();
        let mut units = Units::default();
        units.met("razer:PM2414H26300793", "068e:00ac", None);
        units.met("razer:PM2524H29500804", "1532:00ab", Some(0x0214_4140));
        let device_names = [("razer:PM2524H29500804".to_string(), "Gauche".to_string())].into();
        let applications =
            [("org.example.mail".into(), AppProfile { name: "Mail".into(), profile: "desk".into() })].into();
        let settings = Settings {
            active_profile: Some("desk".into()),
            stick_tuning: [(
                "1532:02eb".into(),
                [(
                    4,
                    StickTuning {
                        cardinal_only: true,
                        turn: StickTurn::Left,
                        deadzone: 20,
                        route: StickRoute::Both,
                        dpad_route: StickRoute::Gamepad,
                        dpad_turn: StickTurn::Right,
                    },
                )]
                .into(),
            )]
            .into(),
            applications,
            paused: true,
            devices,
            layer_names,
            device_names,
            units,
        };
        config.save_settings(&settings).unwrap();
        assert_eq!(config.load_settings(), settings);
        let file = fs::read_to_string(dir.0.join("settings.json")).unwrap();
        assert!(file.contains(r#""unit": "razer:PM2414H26300793""#), "{file}");
        // Where a unit was plugged in, only for one told apart by it.
        assert_eq!(file.matches(r#""location": 34881856"#).count(), 1, "{file}");
        assert_eq!(file.matches(r#""location""#).count(), 1, "{file}");
        assert!(file.contains(r#""start": {"#) && file.contains(r#""profile": 2"#), "{file}");
        assert!(file.contains(r#""3": "Games""#), "{file}");
        assert!(file.contains(r#""razer:PM2524H29500804": "Gauche""#), "{file}");
        assert!(file.contains(r#""stop": "keep""#), "{file}");
        // Written before devices had settings.
        fs::write(dir.0.join("settings.json"), r#"{ "paused": false }"#).unwrap();
        assert_eq!(config.load_settings().devices, BTreeMap::new());
        assert!(config.load_settings().applications.is_empty());
        assert!(config.load_settings().stick_tuning.is_empty());
        fs::write(dir.0.join("settings.json"), "nope").unwrap();
        assert_eq!(config.load_settings(), Settings::default());
    }

    #[test]
    fn unreadable_settings_are_kept_and_neuron_starts_paused() {
        let dir = TempDir::new("unreadable-settings");
        let config = Config::new(&dir.0);
        let path = dir.0.join("settings.json");
        assert_eq!(config.open_settings(), (Settings::default(), None));
        let saved = Settings { active_profile: Some("desk".into()), ..Default::default() };
        config.save_settings(&saved).unwrap();
        assert_eq!(config.open_settings(), (saved, None));

        let paused = Settings { paused: true, ..Default::default() };
        let mut names = std::collections::BTreeSet::new();
        for broken in [&b"{ \"paused\": false, }"[..], b"{ \"paused\": \"no\" }", b"[]", b"", b"\xff\xfe"] {
            fs::write(&path, broken).unwrap();
            let (settings, unreadable) = config.open_settings();
            let unreadable = unreadable.unwrap();
            assert_eq!(settings, paused);
            assert!(!unreadable.message.is_empty());
            assert!(!path.exists());
            // The bytes stay as they were, and saving leaves them alone.
            config.save_settings(&settings).unwrap();
            assert_eq!(fs::read(dir.0.join(&unreadable.kept)).unwrap(), broken);
            assert_eq!(config.open_settings(), (paused.clone(), None));
            assert!(names.insert(unreadable.kept), "a file set aside earlier was replaced");
        }
    }
}
