mod hud;
mod routing;
mod script_host;

use std::process::Command;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use hud::Hud;
use neuron_io::{DeviceService, DeviceStatus};
use neuron_script::Scripts;
use routing::{Routing, Snapshot, Status};
use script_host::{ScriptErrors, ScriptHost};
use tauri::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, RunEvent, State, WindowEvent, Wry};

const TRAY: &str = "neuron";

/// Snapshot of every connected device (battery, DPI, firmware…). The device thread does the
/// work; we only wait for its answer off the async runtime.
#[tauri::command]
async fn devices(service: State<'_, DeviceService>) -> Result<Vec<DeviceStatus>, String> {
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || service.scan()).await.map_err(|e| e.to_string())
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
        Status::Paused => "En pause · touches d’origine".to_string(),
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
        Status::Paused => "Neuron · en pause".to_string(),
        _ => "Neuron · inactif".to_string(),
    };
    let _ = tray.set_tooltip(Some(tooltip));
}

fn on_menu_event(app: &AppHandle, event: MenuEvent) {
    let routing = app.state::<Routing>();
    match event.id.as_ref() {
        "open" => show_main_window(app),
        "quit" => {
            routing.stop();
            app.exit(0);
            return;
        }
        "pause" => {
            routing.toggle_pause();
            app.state::<Hud>().hide();
        }
        "reload" => {
            app.state::<ScriptErrors>().set(None);
            routing.reload();
            app.state::<Hud>().hide();
        }
        "folder" => {
            let _ = Command::new("open").arg(routing.config_dir()).spawn();
        }
        "access" => {
            let pane = "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
            let _ = Command::new("open").arg(pane).spawn();
        }
        id => {
            if let Some(profile) = id.strip_prefix("profile:") {
                routing.select(profile);
                app.state::<Hud>().hide();
            }
        }
    }
    refresh_tray(app);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .manage(DeviceService::start())
        .invoke_handler(tauri::generate_handler![devices])
        .setup(|app| {
            // Menu bar app: no Dock icon.
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let config_dir = app.path().app_config_dir()?;
            app.manage(Hud::new(app.handle().clone()));
            app.manage(ScriptErrors::default());
            let (posts, outbox) = mpsc::channel();
            let host = Arc::new(ScriptHost::new(app.handle().clone(), posts));
            let scripts = Arc::new(Scripts::start(config_dir.join("scripts"), host));
            let routing = Routing::new(config_dir, scripts);
            routing.start(true);
            app.manage(routing);

            // What scripts produce outside of a call (timers) is posted from here.
            let handle = app.handle().clone();
            thread::Builder::new().name("neuron-post".into()).spawn(move || {
                for outputs in outbox {
                    handle.state::<Routing>().post_outputs(outputs);
                }
            })?;

            let icon = app.default_window_icon().cloned().expect("bundle icon");
            TrayIconBuilder::with_id(TRAY)
                .icon(icon)
                .tooltip("Neuron")
                .menu(&tray_menu(app.handle(), &app.state::<Routing>().snapshot())?)
                .show_menu_on_left_click(true)
                .on_menu_event(on_menu_event)
                .build(app)?;
            refresh_tray(app.handle());

            // The permission is granted or taken away in System Settings while Neuron runs:
            // follow it.
            let handle = app.handle().clone();
            thread::Builder::new().name("neuron-access".into()).spawn(move || {
                loop {
                    thread::sleep(Duration::from_secs(2));
                    if handle.state::<Routing>().check_access() {
                        let main = handle.clone();
                        let _ = handle.run_on_main_thread(move || refresh_tray(&main));
                    }
                }
            })?;
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the window keeps Neuron running in the menu bar.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building Neuron");
    app.run(|app, event| {
        // Release every key Neuron holds down, whatever the way it quits.
        if let RunEvent::Exit = event
            && let Some(routing) = app.try_state::<Routing>()
        {
            routing.stop();
        }
    });
}
