//! The menu bar popover: a borderless window under the menu bar icon, opened by a left click on
//! the icon and closed when it loses the focus. Its content is the `popover` view of the front end.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use tauri::utils::config::WindowEffectsConfig;
use tauri::window::{Effect, EffectState};
use tauri::{AppHandle, Manager, PhysicalPosition, Rect, Theme, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub const LABEL: &str = "popover";
/// Logical width; the front end sets the height to fit its content.
const WIDTH: f64 = 324.0;

/// When the popover last closed by losing the focus.
#[derive(Default)]
pub struct Popover {
    hidden_at: Mutex<Option<Instant>>,
}

pub fn create(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html".into()))
        .title("Neuron")
        .inner_size(WIDTH, 420.0)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(true)
        .theme(Some(Theme::Dark))
        .effects(WindowEffectsConfig {
            effects: vec![Effect::Popover],
            state: Some(EffectState::Active),
            radius: Some(12.0),
            ..WindowEffectsConfig::default()
        })
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        .skip_taskbar(true)
        .visible(false)
        .initialization_script("window.__NEURON_VIEW__ = 'popover';")
        .build()
}

/// Opens the popover under the menu bar icon at `icon`, or closes it.
pub fn toggle(app: &AppHandle, icon: Rect) {
    let Some(window) = app.get_webview_window(LABEL) else {
        return;
    };
    if window.is_visible().unwrap_or(false) {
        hide(app);
        return;
    }
    // A click on the icon while the popover is open first takes the focus away, which closes it:
    // that same click must not open it again.
    let hidden_at = *app.state::<Popover>().hidden_at.lock().unwrap_or_else(PoisonError::into_inner);
    if hidden_at.is_some_and(|at| at.elapsed() < Duration::from_millis(300)) {
        return;
    }
    let scale = window.scale_factor().unwrap_or(1.0);
    let position = icon.position.to_physical::<f64>(scale);
    let size = icon.size.to_physical::<f64>(scale);
    let width = WIDTH * scale;
    let mut x = position.x + size.width / 2.0 - width / 2.0;
    let y = position.y + size.height + 5.0 * scale;
    // Keep it on the screen of the icon.
    if let Ok(Some(monitor)) = window.monitor_from_point(position.x, position.y) {
        let left = f64::from(monitor.position().x) + 8.0 * scale;
        let right = f64::from(monitor.position().x) + f64::from(monitor.size().width) - width - 8.0 * scale;
        x = x.clamp(left, right.max(left));
    }
    let _ = window.set_position(PhysicalPosition::new(x, y));
    let _ = window.show();
    let _ = window.set_focus();
}

pub fn hide(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.hide();
    }
}

/// The popover lost the focus: it closes, like a menu.
pub fn focus_lost(app: &AppHandle) {
    *app.state::<Popover>().hidden_at.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
    hide(app);
}
