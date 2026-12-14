//! What the editor window reads and changes: the profiles, and the device models it draws inputs
//! from.

use std::collections::BTreeMap;

use neuron_core::{DeviceModel, Profile, Shortcuts};
use neuron_io::config::Switching;
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::script_host::ScriptErrors;
use neuron_runtime::routing::Routing;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorState {
    /// Every readable profile, by name.
    profiles: Vec<ProfileEntry>,
    /// The built-in device models, by connection and by each unit Neuron has met.
    models: Vec<ModelEntry>,
    /// The connection each unit Neuron has met was last seen on, which its drawing goes by.
    units: BTreeMap<String, String>,
    /// The shortcut list; `None` when `shortcuts.json` could not be read, as `shortcuts_error` says.
    shortcuts: Option<Shortcuts>,
    shortcuts_error: Option<String>,
    /// The script modules, by name.
    scripts: Vec<ScriptEntry>,
    /// What Neuron does with each device's profiles when routing starts and stops, by device id.
    switching: BTreeMap<String, Switching>,
    /// The names given to each keyboard's own layers, by device id and layer number from 1.
    layer_names: BTreeMap<String, BTreeMap<u8, String>>,
    /// The names the user gave devices, by device id.
    device_names: BTreeMap<String, String>,
}

#[derive(Serialize)]
struct ScriptEntry {
    name: String,
    code: String,
}

#[derive(Serialize)]
struct ProfileEntry {
    id: String,
    profile: Profile,
}

#[derive(Serialize)]
struct ModelEntry {
    id: String,
    model: DeviceModel,
}

#[tauri::command]
pub fn editor_state(app: AppHandle) -> EditorState {
    let routing = app.state::<Routing>();
    let profiles = routing.profiles();
    let shortcuts = routing.shortcuts();
    EditorState {
        profiles: profiles.into_iter().map(|(id, profile)| ProfileEntry { id, profile }).collect(),
        models: (routing.models().into_iter()).map(|(id, model)| ModelEntry { id: id.to_string(), model }).collect(),
        units: routing.unit_connections(),
        shortcuts: shortcuts.as_ref().ok().cloned(),
        shortcuts_error: shortcuts.err(),
        scripts: routing.scripts().into_iter().map(|(name, code)| ScriptEntry { name, code }).collect(),
        switching: routing.device_switching(),
        layer_names: routing.layer_names(),
        device_names: routing.device_names(),
    }
}

#[tauri::command]
pub fn save_shortcuts(app: AppHandle, shortcuts: Shortcuts) -> Result<(), String> {
    app.state::<Routing>().save_shortcuts(shortcuts)
}

#[tauri::command]
pub fn suspend_shortcuts(app: AppHandle, suspended: bool) {
    app.state::<Routing>().suspend_shortcuts(suspended);
}

/// A change to the modules loads them all again: the last error, from the old code, is cleared
/// once the change is made.
fn modules_changed(app: &AppHandle, result: Result<(), String>) -> Result<(), String> {
    if result.is_ok() {
        app.state::<ScriptErrors>().set(None);
        crate::changed(app);
    }
    result
}

#[tauri::command]
pub fn save_script(app: AppHandle, name: String, code: String) -> Result<(), String> {
    let saved = app.state::<Routing>().save_script(&name, &code);
    modules_changed(&app, saved)
}

#[tauri::command]
pub fn create_script(app: AppHandle, name: String, code: String) -> Result<(), String> {
    let created = app.state::<Routing>().create_script(&name, &code);
    modules_changed(&app, created)
}

#[tauri::command]
pub fn delete_script(app: AppHandle, name: String) -> Result<(), String> {
    let deleted = app.state::<Routing>().delete_script(&name);
    modules_changed(&app, deleted)
}

#[tauri::command]
pub fn save_profile(app: AppHandle, id: String, profile: Profile) -> Result<(), String> {
    app.state::<Routing>().save_profile(&id, profile)?;
    crate::changed(&app);
    Ok(())
}

/// Returns the new profile's id.
#[tauri::command]
pub fn create_profile(app: AppHandle, name: String) -> Result<String, String> {
    let id = app.state::<Routing>().create_profile(&name)?;
    crate::changed(&app);
    Ok(id)
}

#[tauri::command]
pub fn delete_profile(app: AppHandle, id: String) -> Result<(), String> {
    app.state::<Routing>().delete_profile(&id)?;
    crate::changed(&app);
    Ok(())
}
