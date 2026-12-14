mod editor;
mod hud;
mod popover;
mod remote;
mod script_host;

use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use hud::Hud;
use neuron_devices::defy::KeymapKey;
use neuron_devices::razer::mapping::Action as RazerAction;
use neuron_io::config::{Config, OnStart, OnStop, Switching};
use neuron_io::units::gives_serial;
use neuron_io::{ButtonChange, KeyChange, KeymapStatus, ProfileButtons};
use neuron_io::{DeviceService, DeviceStatus};
use neuron_runtime::routing::{InputEvent, LayerInfo, Routing, Snapshot, Status};
use neuron_script::Scripts;
use popover::Popover;
use script_host::{ModuleErrors, ScriptErrors, ScriptHost};
use serde::Serialize;
use tauri::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WindowEvent, Wry};

const TRAY: &str = "neuron";

/// The devices go to the profiles in their memory the user picked for Neuron while routing runs, and
/// back when it stops (`config::Switching`): paused, or without the Accessibility permission, they
/// are as they are without Neuron.
#[derive(Default)]
struct PendingProfiles {
    /// Routing runs: what the devices should follow. Set on the main thread (`follow_routing`).
    wanted: AtomicBool,
    /// What the devices were last switched to. `None` once Neuron quits: nothing switches after
    /// quitting put the profiles back. The lock is held while switching.
    switched: Mutex<Option<Switched>>,
}

#[derive(Default)]
struct Switched {
    /// Whether routing ran at the last switch; `None` before the first one.
    on: Option<bool>,
    /// Counts the switches, so that a thread still waiting on a device stops after the next one.
    round: u64,
    /// The devices still to switch for the last switch, a start or a stop: a wireless mouse asleep
    /// is switched once it answers. A device the user acts on in the app is left to the user.
    waiting: BTreeMap<String, Pending>,
    /// What a start did to each device, until a stop undid it or the user acted on the device.
    started: BTreeMap<String, Started>,
}

/// A device still to switch: with its setting as it was at the switch, which a change applies to
/// from the next one, and for a start, the profile the device used before the first try.
#[derive(Clone, Copy)]
struct Pending {
    switching: Switching,
    from: Option<u8>,
}

/// What Neuron did to a device when routing started, or tried to: moved it from the profile `from`
/// to `to`.
#[derive(Clone, Copy)]
struct Started {
    to: u8,
    from: u8,
}

impl PendingProfiles {
    /// What waits for the device `from`, a connection, now waits for `to`, the unit on it, whose
    /// setting it took (`Routing::learn`): a stop puts that unit back, and the user acting on it
    /// leaves it to the user. Not what waits for `to` already.
    fn rename(&self, from: &str, to: &str) {
        if let Some(switched) = self.switched.lock().expect("pending profiles").as_mut() {
            if !switched.waiting.contains_key(to)
                && let Some(pending) = switched.waiting.remove(from)
            {
                switched.waiting.insert(to.to_string(), pending);
            }
            if !switched.started.contains_key(to)
                && let Some(started) = switched.started.remove(from)
            {
                switched.started.insert(to.to_string(), started);
            }
        }
    }

    /// The user acted on `device` in the app: Neuron leaves it to the user, with no switch waiting,
    /// and no profile from before a start to go back to at a stop, or at the start after a stop
    /// that did not reach it.
    fn forget(&self, device: &str) {
        if let Some(switched) = self.switched.lock().expect("pending profiles").as_mut() {
            switched.waiting.remove(device);
            switched.started.remove(device);
        }
    }
}

/// The devices to switch when routing starts, with their setting.
fn to_start(settings: &BTreeMap<String, Switching>, started: &BTreeMap<String, Started>) -> BTreeMap<String, Pending> {
    (settings.iter())
        .map(|(device, &switching)| {
            // A stop that never reached the device: the profile it used before is still the one.
            let from = started.get(device).map(|started| started.from);
            (device.clone(), Pending { switching, from })
        })
        .collect()
}

/// The devices to switch when routing stops, with their setting, and those a start moved. None
/// unless routing ran (`ran`): at launch while paused, the devices are as the user left them.
fn to_stop(
    settings: &BTreeMap<String, Switching>,
    started: &BTreeMap<String, Started>,
    ran: bool,
) -> BTreeMap<String, Pending> {
    if !ran {
        return BTreeMap::new();
    }
    let devices: BTreeSet<&String> = settings.keys().chain(started.keys()).collect();
    (devices.into_iter())
        .map(|device| {
            let switching = settings.get(device).copied().unwrap_or_default();
            (device.clone(), Pending { switching, from: None })
        })
        .collect()
}

/// Switches `device` when routing starts. The profile it used is read once, before the first try:
/// one that switched without confirming it is not taken for the profile to go back to.
fn start_device(service: &DeviceService, device: &str, pending: &mut Pending) -> Result<(), String> {
    let OnStart::Profile(to) = pending.switching.start else { return Ok(()) };
    if pending.from.is_none() {
        pending.from = Some(service.active_profile(device)?);
    }
    service.use_profile(device, to, None).map(drop)
}

/// Switches `device` when routing stops, after `started` when routing started.
fn stop_device(
    service: &DeviceService,
    device: &str,
    switching: Switching,
    started: Option<Started>,
) -> Result<(), String> {
    match (switching.stop, started) {
        (OnStop::Keep, _) => Ok(()),
        (OnStop::Profile(to), _) => service.use_profile(device, to, None).map(drop),
        (OnStop::Previous, Some(Started { to, from })) => service.use_profile(device, from, Some(to)).map(drop),
        (OnStop::Previous, None) => Ok(()),
    }
}

/// Switches the devices when routing starts or stops. Main thread only: called whenever routing
/// may have changed (`changed`).
fn follow_routing(app: &AppHandle) {
    let running = app.state::<Routing>().running();
    if app.state::<PendingProfiles>().wanted.swap(running, Ordering::SeqCst) != running {
        let handle = app.clone();
        let _ = thread::Builder::new().name("neuron-switching".into()).spawn(move || switch_devices(&handle));
    }
}

/// Brings the devices to what routing wants, then tries again every 30 seconds the ones that did
/// not answer, until they all did or the next switch.
fn switch_devices(app: &AppHandle) {
    let (pending, service, routing) =
        (app.state::<PendingProfiles>(), app.state::<DeviceService>(), app.state::<Routing>());
    let mut round = None;
    loop {
        {
            let mut switched = pending.switched.lock().expect("pending profiles");
            let Some(switched) = switched.as_mut() else { return };
            let wanted = pending.wanted.load(Ordering::SeqCst);
            if switched.on != Some(wanted) {
                let settings = routing.device_switching();
                switched.waiting = if wanted {
                    to_start(&settings, &switched.started)
                } else {
                    to_stop(&settings, &switched.started, switched.on == Some(true))
                };
                switched.on = Some(wanted);
                switched.round += 1;
            }
            if *round.get_or_insert(switched.round) != switched.round {
                return;
            }
            let mut done = Vec::new();
            for (device, pending) in switched.waiting.iter_mut() {
                if wanted {
                    let result = start_device(&service, device, pending);
                    // Tried, the switch may have reached the device without confirming it: a stop
                    // undoes it as one that did, which it does only while the device is on that
                    // profile.
                    if let (OnStart::Profile(to), Some(from)) = (pending.switching.start, pending.from) {
                        switched.started.insert(device.clone(), Started { to, from });
                    }
                    if result.is_ok() {
                        done.push(device.clone());
                    }
                } else {
                    let started = switched.started.get(device).copied();
                    if stop_device(&service, device, pending.switching, started).is_ok() {
                        switched.started.remove(device);
                        done.push(device.clone());
                    }
                }
            }
            if !done.is_empty() {
                switched.waiting.retain(|device, _| !done.contains(device));
                let _ = app.emit("devices-changed", ());
            }
            if switched.waiting.is_empty() {
                return;
            }
        }
        thread::sleep(Duration::from_secs(30));
    }
}

/// Switches the devices back when Neuron quits: as a stop after routing ran, else only those whose
/// stop has not reached them yet.
fn stop_devices_on_quit(app: &AppHandle) {
    let (service, routing) = (app.state::<DeviceService>(), app.state::<Routing>());
    // Waits for a switch in progress, which a few seconds at most cover (`run`).
    let switched = app.state::<PendingProfiles>().switched.lock().expect("pending profiles").take();
    let Switched { on, waiting, started, .. } = switched.unwrap_or_default();
    let stops = match on {
        Some(false) => waiting,
        _ => to_stop(&routing.device_switching(), &started, on == Some(true)),
    };
    // Routing stopping ended the commands inputs held (a mouse's DPI, a keyboard's layer): done
    // first.
    service.flush();
    for (device, pending) in stops {
        let _ = stop_device(&service, &device, pending.switching, started.get(&device).copied());
    }
}

/// Snapshot of every connected device (battery, DPI, firmware…), or only of the one `id` names, as
/// for a device asleep the app waits for. The device thread does the work; we only wait for its
/// answer off the async runtime.
#[tauri::command]
async fn devices(
    app: AppHandle,
    id: Option<String>,
    service: State<'_, DeviceService>,
) -> Result<Vec<DeviceStatus>, String> {
    let service = service.inner().clone();
    let read_from = Instant::now();
    tauri::async_runtime::spawn_blocking(move || {
        let statuses = service.scan(id.as_deref());
        learn(&app, &app.state::<Routing>(), &statuses, read_from);
        statuses
    })
    .await
    .map_err(|e| e.to_string())
}

/// What Neuron last read of each device, at once: the app shows it while `devices` reads them again.
#[tauri::command]
fn known_devices(service: State<'_, DeviceService>) -> Vec<DeviceStatus> {
    service.last_read()
}

/// Has routing learn what a scan that started at `read_from` found (`Routing::learn`). A unit met
/// somewhere new, or given what the configuration said of its connection, changes the devices as
/// the editor shows them: it reads them again. May wait for a switch of the devices' profiles in
/// progress: off the async runtime.
fn learn(app: &AppHandle, routing: &Routing, statuses: &[DeviceStatus], read_from: Instant) {
    let learned = routing.learn(statuses, read_from);
    let pending = app.state::<PendingProfiles>();
    for (connection, unit) in &learned.renamed {
        pending.rename(connection, unit);
    }
    if learned.shown {
        let _ = app.emit("devices-changed", ());
    }
}

/// Why Neuron reads a device's buttons again (`follow_buttons`).
enum Refresh {
    /// Neuron changed the profile the device uses, or its buttons.
    Changed(String),
    /// The device was used, and may use another profile, chosen on the device (`InputEvent::Used`).
    Used(String),
    /// An input service of the device at this address sent its first event to Neuron: it may be
    /// another unit than the one found there, plugged in since (`InputEvent::Appeared`).
    Appeared(String),
}

/// Keeps what routing knows of the devices' buttons in line with them (`Routing::learn`): every
/// device at start, then each one Neuron changes, and one in use whose profile in use changed on
/// the device, which a single request tells. What it reads goes to the window as well
/// (`device-read`).
fn follow_buttons(app: &AppHandle, refreshes: mpsc::Receiver<Refresh>) {
    let service = app.state::<DeviceService>().inner().clone();
    let routing = app.state::<Routing>();
    let read_from = Instant::now();
    learn(app, &routing, &service.scan(None), read_from);
    while let Ok(first) = refreshes.recv() {
        let (mut changed, mut used, mut appeared) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        for refresh in std::iter::once(first).chain(refreshes.try_iter()) {
            match refresh {
                Refresh::Changed(device) => changed.insert(device),
                Refresh::Used(device) => used.insert(device),
                Refresh::Appeared(address) => appeared.insert(address),
            };
        }
        // Every device's services are new to Neuron when it starts: one request tells whether it is
        // the unit found there, before reading everything again.
        for address in appeared.difference(&changed.clone()) {
            if service.is_new_unit(address) {
                changed.insert(address.clone());
            }
        }
        for device in used.difference(&changed.clone()) {
            // Named before Neuron read which unit it is, as during the first scan: its first event
            // asked already (`Appeared`), and a connection may have two devices to read.
            if !service.listed(device) {
                continue;
            }
            let known = routing.learned_profile(device);
            if known.is_none_or(|known| service.active_profile(device) != Ok(known)) {
                changed.insert(device.clone());
            }
        }
        for device in changed {
            let read_from = Instant::now();
            let statuses = service.scan(Some(&device));
            learn(app, &routing, &statuses, read_from);
            let _ = app.emit("device-read", &statuses);
        }
    }
}

/// Puts the device on its profile `profile` (a keyboard on its layer `profile`, alone), as the user
/// picked it in the device page. Nothing is written to the device's memory. A switch Neuron still
/// had to make on the device gives way to the user's pick.
#[tauri::command]
async fn set_device_profile(
    id: String,
    profile: u8,
    service: State<'_, DeviceService>,
    pending: State<'_, PendingProfiles>,
) -> Result<(), String> {
    pending.forget(&id);
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || service.use_profile(&id, profile, None).map(drop))
        .await
        .map_err(|e| e.to_string())?
}

/// The layers of a Dygma keyboard, for the keymap editor.
#[tauri::command]
async fn keymap(id: String, service: State<'_, DeviceService>) -> Result<KeymapStatus, String> {
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || service.keymap(&id)).await.map_err(|e| e.to_string())?
}

/// What each macro of a Dygma keyboard types, for the `macro` command's picker.
#[tauri::command]
async fn keyboard_macros(id: String, service: State<'_, DeviceService>) -> Result<Vec<Vec<KeymapKey>>, String> {
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || service.macros(&id)).await.map_err(|e| e.to_string())?
}

/// Writes the keys the user changed in the keymap editor to the keyboard's memory, after a backup
/// of its keymap: the app calls it only when the user saves. Returns the layers as written.
#[tauri::command]
async fn save_keymap(
    id: String,
    changes: Vec<KeyChange>,
    service: State<'_, DeviceService>,
    routing: State<'_, Routing>,
) -> Result<KeymapStatus, String> {
    let (service, config) = (service.inner().clone(), Config::new(routing.config_dir()));
    tauri::async_runtime::spawn_blocking(move || service.save_keymap(&id, config, changes))
        .await
        .map_err(|e| e.to_string())?
}

/// What each button of a Razer device does in one of its profiles, on both layers, for the device
/// page.
#[tauri::command]
async fn razer_buttons(id: String, profile: u8, service: State<'_, DeviceService>) -> Result<ProfileButtons, String> {
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || service.buttons(&id, profile)).await.map_err(|e| e.to_string())?
}

/// Writes the buttons the user changed in a profile of a Razer device to its memory, after a backup
/// of the profile: the app calls it only when the user saves. Returns the profile as written.
#[tauri::command]
async fn save_razer_buttons(
    id: String,
    profile: u8,
    changes: Vec<ButtonChange>,
    service: State<'_, DeviceService>,
    routing: State<'_, Routing>,
) -> Result<ProfileButtons, String> {
    let (service, config) = (service.inner().clone(), Config::new(routing.config_dir()));
    tauri::async_runtime::spawn_blocking(move || service.save_buttons(&id, profile, config, changes))
        .await
        .map_err(|e| e.to_string())?
}

/// Makes a button the Razer device handles itself send its key in the profile in use, so that
/// Neuron sees it, after a backup of that profile: only when the user asks, from the profile
/// editor, which passes the profile it showed in use and the button's action there, as read.
#[tauri::command]
async fn reveal_input(
    id: String,
    input: String,
    profile: u8,
    action: RazerAction,
    service: State<'_, DeviceService>,
    routing: State<'_, Routing>,
) -> Result<(), String> {
    let (service, config) = (service.inner().clone(), Config::new(routing.config_dir()));
    tauri::async_runtime::spawn_blocking(move || service.reveal(&id, config, &input, profile, action))
        .await
        .map_err(|e| e.to_string())?
}

/// Creates a profile on a Razer device, in its first empty slot, and returns the slot: only when
/// the user asks.
#[tauri::command]
async fn create_device_profile(id: String, service: State<'_, DeviceService>) -> Result<u8, String> {
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || service.edit_profiles(&id, None)).await.map_err(|e| e.to_string())?
}

/// Deletes a profile of a Razer device, after a backup, and the name Neuron kept for it: only when
/// the user asks.
#[tauri::command]
async fn delete_device_profile(
    id: String,
    slot: u8,
    service: State<'_, DeviceService>,
    routing: State<'_, Routing>,
    pending: State<'_, PendingProfiles>,
) -> Result<(), String> {
    pending.forget(&id);
    let (service, config) = (service.inner().clone(), Config::new(routing.config_dir()));
    let device = id.clone();
    tauri::async_runtime::spawn_blocking(move || service.edit_profiles(&device, Some((config, slot))))
        .await
        .map_err(|e| e.to_string())??;
    routing.set_layer_name(&id, slot, "")
}

/// Sets what Neuron does with the device's profiles when routing starts and stops.
#[tauri::command]
fn set_device_switching(id: String, switching: Switching, routing: State<'_, Routing>) -> Result<(), String> {
    routing.set_device_switching(&id, switching)
}

/// Names a layer (from 1) of a keyboard, or a profile of a mouse; an empty name removes the name.
#[tauri::command]
fn set_layer_name(id: String, layer: u8, name: String, routing: State<'_, Routing>) -> Result<(), String> {
    routing.set_layer_name(&id, layer, &name)
}

/// Names a device; an empty name gives it back its model's.
#[tauri::command]
fn set_device_name(app: AppHandle, id: String, name: String, routing: State<'_, Routing>) -> Result<(), String> {
    routing.set_device_name(&id, &name)?;
    let _ = app.emit("routing-changed", ());
    Ok(())
}

fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// The menu bar menu: routing status, profiles, pause, and the profiles folder while there is no
/// editor yet.
fn tray_menu(app: &AppHandle, snapshot: &Snapshot) -> tauri::Result<Menu<Wry>> {
    let menu = Menu::new(app)?;
    let status = match &snapshot.status {
        Status::Active => format!("Actif · {}", snapshot.active_name().unwrap_or("?")),
        Status::Paused | Status::Interrupted => "En pause · touches d’origine".to_string(),
        Status::NeedsAccess => "Accès Accessibilité manquant".to_string(),
        Status::Failed(error) => format!("Erreur : {error}"),
    };
    menu.append(&MenuItem::with_id(app, "status", status, false, None::<&str>)?)?;
    if snapshot.status == Status::NeedsAccess {
        menu.append(&MenuItem::with_id(app, "access", "Ouvrir Réglages Système…", true, None::<&str>)?)?;
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    for (id, name) in &snapshot.profiles {
        let active = snapshot.active.as_ref() == Some(id);
        menu.append(&CheckMenuItem::with_id(app, format!("profile:{id}"), name, true, active, None::<&str>)?)?;
    }
    for id in &snapshot.broken {
        let label = format!("⚠ {id}.json illisible");
        menu.append(&MenuItem::with_id(app, format!("broken:{id}"), label, false, None::<&str>)?)?;
    }
    if snapshot.shortcuts_broken {
        let label = "⚠ shortcuts.json illisible : aucun raccourci actif";
        menu.append(&MenuItem::with_id(app, "broken-shortcuts", label, false, None::<&str>)?)?;
    }
    if let Some(error) = app.state::<ScriptErrors>().last() {
        let mut label = format!("⚠ Script : {error}");
        if label.chars().count() > 90 {
            label = label.chars().take(89).chain(['…']).collect();
        }
        menu.append(&MenuItem::with_id(app, "script-error", label, false, None::<&str>)?)?;
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    let pause = if snapshot.paused { "Reprendre" } else { "Mettre en pause" };
    menu.append(&MenuItem::with_id(app, "pause", pause, true, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "reload", "Recharger la configuration", true, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "folder", "Ouvrir le dossier de configuration", true, None::<&str>)?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(app, "open", "Ouvrir Neuron", true, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "quit", "Quitter Neuron", true, Some("CmdOrCtrl+Q"))?)?;
    Ok(menu)
}

/// Rebuilds the menu bar menu. Main thread only, so that two refreshes never interleave.
pub(crate) fn refresh_tray(app: &AppHandle) {
    let Some(tray) = app.tray_by_id(TRAY) else {
        return;
    };
    let snapshot = app.state::<Routing>().snapshot();
    if let Ok(menu) = tray_menu(app, &snapshot) {
        let _ = tray.set_menu(Some(menu));
    }
    let tooltip = match snapshot.status {
        Status::Active => format!("Neuron · {}", snapshot.active_name().unwrap_or("?")),
        Status::Paused | Status::Interrupted => "Neuron · en pause".to_string(),
        _ => "Neuron · inactif".to_string(),
    };
    let _ = tray.set_tooltip(Some(tooltip));
}

/// Something the menu or the popover asks for.
enum Request {
    Select(String),
    PickLayer(String),
    TogglePause,
    Reload,
    OpenFolder,
    OpenAccess,
    OpenMain,
    Quit,
}

fn act(app: &AppHandle, command: Request) {
    let routing = app.state::<Routing>();
    match command {
        Request::Select(profile) => {
            if routing.select(&profile) {
                app.state::<Hud>().hide();
            }
        }
        Request::PickLayer(layer) => routing.pick_layer(&layer),
        Request::TogglePause => {
            routing.toggle_pause();
            app.state::<Hud>().hide();
        }
        Request::Reload => {
            app.state::<ScriptErrors>().set(None);
            routing.reload();
            app.state::<Hud>().hide();
            // The editor reads the files again.
            let _ = app.emit("profiles-reloaded", ());
        }
        Request::OpenFolder => {
            let _ = Command::new("open").arg(routing.config_dir()).spawn();
            popover::hide(app);
        }
        Request::OpenAccess => {
            let pane = "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
            let _ = Command::new("open").arg(pane).spawn();
            popover::hide(app);
        }
        Request::OpenMain => {
            popover::hide(app);
            show_main_window(app);
        }
        Request::Quit => {
            routing.stop();
            app.exit(0);
            return;
        }
    }
    changed(app);
}

/// Routing changed: the menu and the popover show it again. Main thread only.
pub(crate) fn changed(app: &AppHandle) {
    refresh_tray(app);
    follow_routing(app);
    let _ = app.emit("routing-changed", ());
}

fn on_menu_event(app: &AppHandle, event: MenuEvent) {
    let command = match event.id.as_ref() {
        "open" => Request::OpenMain,
        "quit" => Request::Quit,
        "pause" => Request::TogglePause,
        "reload" => Request::Reload,
        "folder" => Request::OpenFolder,
        "access" => Request::OpenAccess,
        id => match id.strip_prefix("profile:") {
            Some(profile) => Request::Select(profile.to_string()),
            None => return,
        },
    };
    act(app, command);
}

/// What the popover shows.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PanelState {
    /// `active`, `paused`, `needs_access` or `failed`.
    status: &'static str,
    error: Option<String>,
    paused: bool,
    active: Option<String>,
    profiles: Vec<ProfileItem>,
    broken: Vec<String>,
    shortcuts_broken: bool,
    script_error: Option<String>,
    /// Modules that failed at the last load, with why.
    module_errors: BTreeMap<String, String>,
    layers: Vec<LayerInfo>,
    current_layer: Option<String>,
    manual_layer: bool,
    /// The names the user gave devices, by device id.
    device_names: BTreeMap<String, String>,
}

#[derive(Serialize)]
struct ProfileItem {
    id: String,
    name: String,
}

#[tauri::command]
fn panel_state(app: AppHandle) -> PanelState {
    let snapshot = app.state::<Routing>().snapshot();
    let (status, error) = match snapshot.status {
        Status::Active => ("active", None),
        Status::Paused | Status::Interrupted => ("paused", None),
        Status::NeedsAccess => ("needs_access", None),
        Status::Failed(error) => ("failed", Some(error)),
    };
    PanelState {
        status,
        error,
        paused: snapshot.paused,
        active: snapshot.active,
        profiles: snapshot.profiles.into_iter().map(|(id, name)| ProfileItem { id, name }).collect(),
        broken: snapshot.broken,
        shortcuts_broken: snapshot.shortcuts_broken,
        script_error: app.state::<ScriptErrors>().last(),
        module_errors: app.state::<ModuleErrors>().get(),
        layers: snapshot.layers,
        current_layer: snapshot.current_layer.map(|layer| layer.to_string()),
        manual_layer: snapshot.manual_layer,
        device_names: app.state::<Routing>().device_names(),
    }
}

#[tauri::command]
fn select_profile(app: AppHandle, id: String) {
    act(&app, Request::Select(id));
}

#[tauri::command]
fn pick_layer(app: AppHandle, id: String) {
    act(&app, Request::PickLayer(id));
}

#[tauri::command]
fn toggle_pause(app: AppHandle) {
    act(&app, Request::TogglePause);
}

#[tauri::command]
fn reload_config(app: AppHandle) {
    act(&app, Request::Reload);
}

#[tauri::command]
fn open_config_folder(app: AppHandle) {
    act(&app, Request::OpenFolder);
}

#[tauri::command]
fn open_accessibility(app: AppHandle) {
    act(&app, Request::OpenAccess);
}

#[tauri::command]
fn open_main(app: AppHandle) {
    act(&app, Request::OpenMain);
}

#[tauri::command]
fn quit_neuron(app: AppHandle) {
    act(&app, Request::Quit);
}

#[tauri::command]
fn hide_popover(app: AppHandle) {
    popover::hide(&app);
}

/// The popover's content is `height` points high.
#[tauri::command]
fn fit_popover(app: AppHandle, height: f64) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || popover::fit(&handle, height));
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .manage(DeviceService::start())
        .manage(PendingProfiles::default())
        .invoke_handler(tauri::generate_handler![
            devices,
            known_devices,
            set_device_profile,
            razer_buttons,
            save_razer_buttons,
            create_device_profile,
            reveal_input,
            delete_device_profile,
            set_device_switching,
            set_layer_name,
            set_device_name,
            keymap,
            keyboard_macros,
            save_keymap,
            panel_state,
            select_profile,
            pick_layer,
            toggle_pause,
            reload_config,
            open_config_folder,
            open_accessibility,
            open_main,
            quit_neuron,
            hide_popover,
            fit_popover,
            editor::editor_state,
            editor::save_profile,
            editor::create_profile,
            editor::delete_profile,
            editor::save_shortcuts,
            editor::suspend_shortcuts,
            editor::save_script,
            editor::create_script,
            editor::delete_script
        ])
        .setup(|app| {
            // Menu bar app: no Dock icon.
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let config_dir = app.path().app_config_dir()?;
            app.manage(Hud::new(app.handle().clone()));
            app.manage(ScriptErrors::default());
            app.manage(ModuleErrors::default());
            app.manage(Popover::default());
            let (posts, outbox) = mpsc::channel();
            let host = Arc::new(ScriptHost::new(app.handle().clone(), posts));
            let scripts = Arc::new(Scripts::start(config_dir.join("scripts"), host));
            let (input_events, inputs) = mpsc::channel();
            let devices = app.state::<DeviceService>().inner().clone();
            let (refresh, refreshes) = mpsc::channel();
            let told = refresh.clone();
            devices.watch(move |device| {
                let _ = told.send(Refresh::Changed(device.to_string()));
            });
            let routing = Routing::new(config_dir, scripts, input_events, devices);
            routing.start(true);
            app.manage(routing);
            let handle = app.handle().clone();
            thread::Builder::new().name("neuron-buttons".into()).spawn(move || follow_buttons(&handle, refreshes))?;

            // An input changed the layer in effect, which the popover shows, or asked for another
            // profile.
            let handle = app.handle().clone();
            thread::Builder::new().name("neuron-inputs".into()).spawn(move || {
                for event in inputs {
                    match event {
                        InputEvent::Used(device) => {
                            let _ = refresh.send(Refresh::Used(device.0));
                            continue;
                        }
                        // It may be another unit than the one last met at its address.
                        InputEvent::Appeared(address) => {
                            if gives_serial(&address.0) {
                                let _ = refresh.send(Refresh::Appeared(address.0));
                            }
                            continue;
                        }
                        _ => {}
                    }
                    let main = handle.clone();
                    let _ = handle.run_on_main_thread(move || match event {
                        InputEvent::LayerChanged => changed(&main),
                        InputEvent::Profile(id) => act(&main, Request::Select(id)),
                        InputEvent::Used(_) | InputEvent::Appeared(_) => {}
                    });
                }
            })?;

            // What scripts produce outside of a call (timers) is posted from here.
            let handle = app.handle().clone();
            thread::Builder::new().name("neuron-post".into()).spawn(move || {
                for outputs in outbox {
                    handle.state::<Routing>().post_outputs(outputs);
                }
            })?;

            // Neuron's glyph, drawn by `tools/tray-icon.py`; macOS tints it like the system icons.
            let icon = tauri::image::Image::from_bytes(include_bytes!("../icons/tray.png"))?;
            TrayIconBuilder::with_id(TRAY)
                .icon_templated(icon)
                .tooltip("Neuron")
                .menu(&tray_menu(app.handle(), &app.state::<Routing>().snapshot())?)
                // A left click opens the popover; the menu stays on a right click.
                .show_menu_on_left_click(false)
                .on_menu_event(on_menu_event)
                .on_tray_icon_event(|tray, event| match event {
                    TrayIconEvent::Click {
                        button: MouseButton::Left, button_state: MouseButtonState::Down, ..
                    } => {
                        popover::press(tray.app_handle());
                    }
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        rect,
                        ..
                    } => popover::release(tray.app_handle(), rect),
                    _ => {}
                })
                .build(app)?;
            popover::create(app.handle())?;
            refresh_tray(app.handle());
            // Other programs, such as a Stream Deck, command the devices and Neuron.
            remote::start(app.handle().clone());

            // The permission is granted or taken away in System Settings while Neuron runs:
            // follow it.
            let handle = app.handle().clone();
            thread::Builder::new().name("neuron-access".into()).spawn(move || {
                loop {
                    thread::sleep(Duration::from_secs(2));
                    if handle.state::<Routing>().check_access() {
                        let main = handle.clone();
                        let _ = handle.run_on_main_thread(move || changed(&main));
                    }
                }
            })?;

            // The devices use the profiles the user picked while routing runs (`PendingProfiles`): a
            // first switch either way, then one at each change.
            let pending = app.state::<PendingProfiles>();
            *pending.switched.lock().expect("pending profiles") = Some(Switched::default());
            pending.wanted.store(app.state::<Routing>().running(), Ordering::SeqCst);
            let handle = app.handle().clone();
            thread::Builder::new().name("neuron-switching".into()).spawn(move || switch_devices(&handle))?;
            Ok(())
        })
        .on_window_event(|window, event| match event {
            // Closing the window keeps Neuron running in the menu bar.
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                let _ = window.hide();
            }
            WindowEvent::Focused(false) if window.label() == popover::LABEL => {
                popover::focus_lost(window.app_handle());
            }
            _ => {}
        })
        .build(tauri::generate_context!())
        .expect("error while building Neuron");
    app.run(|app, event| {
        // Release every key Neuron holds down, whatever the way it quits, and put back the profile
        // each device used before Neuron's.
        if let RunEvent::Exit = event
            && let Some(routing) = app.try_state::<Routing>()
        {
            routing.stop();
            // A device that does not answer must not hold Neuron up: a few seconds for them all.
            let (handle, (done, finished)) = (app.clone(), mpsc::channel());
            thread::spawn(move || {
                stop_devices_on_quit(&handle);
                let _ = done.send(());
            });
            let _ = finished.recv_timeout(Duration::from_secs(4));
        }
    });
}
