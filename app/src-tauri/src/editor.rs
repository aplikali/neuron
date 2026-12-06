//! What the editor window reads and changes: the profiles, and the device models it draws inputs
//! from.

use neuron_core::{DeviceModel, Profile};
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::routing::Routing;

#[derive(Serialize)]
pub struct EditorState {
    /// Every readable profile, by name.
    profiles: Vec<ProfileEntry>,
    /// The built-in device models.
    models: Vec<ModelEntry>,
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
    let profiles = app.state::<Routing>().profiles();
    EditorState {
        profiles: profiles.into_iter().map(|(id, profile)| ProfileEntry { id, profile }).collect(),
        models: (neuron_devices::models::builtin().into_iter())
            .map(|(id, model)| ModelEntry { id: id.to_string(), model })
            .collect(),
    }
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
