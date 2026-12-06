//! The menu bar popover: a borderless window under the menu bar icon, opened by a left click on
//! the icon and closed when it loses the focus. Its content is the `popover` view of the front end,
//! which tells its height. The window is placed with AppKit, in points: the icon's screen may have
//! another scale than the one the window was last on.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use objc2::MainThreadMarker;
use objc2_app_kit::{NSEvent, NSScreen, NSWindow};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use tauri::utils::config::WindowEffectsConfig;
use tauri::window::{Effect, EffectState};
use tauri::{AppHandle, Manager, Rect, Theme, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub const LABEL: &str = "popover";
const WIDTH: f64 = 324.0;
/// Between the menu bar and the popover.
const GAP: f64 = 5.0;
/// Between the popover and the edges of the screen.
const MARGIN: f64 = 8.0;

#[derive(Default)]
pub struct Popover {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// When the popover last closed by losing the focus.
    hidden_at: Option<Instant>,
    /// The press on the icon closed the popover: its release must not open it again.
    closing: bool,
    /// The height of the content, as the front end last measured it.
    height: Option<f64>,
}

fn state(app: &AppHandle) -> MutexGuard<'_, State> {
    app.state::<Popover>().inner().state.lock().unwrap_or_else(PoisonError::into_inner)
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

/// The menu bar icon is pressed. When the popover is open, that press takes the focus away from it,
/// which closes it, possibly before this runs: the release must then leave it closed.
pub fn press(app: &AppHandle) {
    let visible = app.get_webview_window(LABEL).is_some_and(|window| window.is_visible().unwrap_or(false));
    let mut state = state(app);
    state.closing = visible || state.hidden_at.is_some_and(|at| at.elapsed() < Duration::from_millis(300));
}

/// The menu bar icon at `icon` is released: opens the popover under it, unless the press closed it.
/// Main thread only.
pub fn release(app: &AppHandle, icon: Rect) {
    if std::mem::take(&mut state(app).closing) {
        hide(app);
        return;
    }
    let (Some(mtm), Some(window)) = (MainThreadMarker::new(), app.get_webview_window(LABEL)) else {
        return;
    };
    let Some(ns_window) = ns_window(&window) else {
        return;
    };
    // The icon's screen is the one clicked. tray-icon gives the icon's top left from the top of
    // the main screen, in pixels of the icon's screen.
    let mouse = NSEvent::mouseLocation();
    let screens = NSScreen::screens(mtm);
    let screen = screens.iter().find(|screen| contains(screen.frame(), mouse)).or_else(|| NSScreen::mainScreen(mtm));
    let (Some(screen), Some(main)) = (screen, screens.firstObject()) else {
        return;
    };
    let scale = screen.backingScaleFactor();
    let position = icon.position.to_logical::<f64>(scale);
    let size = icon.size.to_logical::<f64>(scale);
    let area = screen.visibleFrame();
    let left = area.origin.x + MARGIN;
    let right = (area.origin.x + area.size.width - WIDTH - MARGIN).max(left);
    let x = (position.x + size.width / 2.0 - WIDTH / 2.0).clamp(left, right);
    let top = main.frame().size.height - position.y - size.height - GAP;
    let height = state(app).height.unwrap_or(ns_window.frame().size.height);
    set_frame(ns_window, x, top, height, area);
    let _ = window.show();
    let _ = window.set_focus();
}

/// The content is `height` points high: the window follows, keeping its top edge where it is.
/// Main thread only.
pub fn fit(app: &AppHandle, height: f64) {
    state(app).height = Some(height);
    let Some(window) = app.get_webview_window(LABEL) else {
        return;
    };
    let Some(ns_window) = ns_window(&window) else {
        return;
    };
    let frame = ns_window.frame();
    if let Some(screen) = ns_window.screen() {
        set_frame(ns_window, frame.origin.x, frame.origin.y + frame.size.height, height, screen.visibleFrame());
    }
}

/// Places the window from its left edge and its top, at most as high as `area` leaves room for;
/// the page scrolls past that.
fn set_frame(window: &NSWindow, x: f64, top: f64, height: f64, area: NSRect) {
    let height = height.min(top - area.origin.y - MARGIN).max(1.0);
    window.setFrame_display(NSRect::new(NSPoint::new(x, top - height), NSSize::new(WIDTH, height)), true);
}

fn contains(rect: NSRect, point: NSPoint) -> bool {
    (rect.origin.x..=rect.origin.x + rect.size.width).contains(&point.x)
        && (rect.origin.y..=rect.origin.y + rect.size.height).contains(&point.y)
}

/// The AppKit window behind `window`. Main thread only.
fn ns_window(window: &WebviewWindow) -> Option<&NSWindow> {
    let ns_window = window.ns_window().ok()?.cast::<NSWindow>();
    // SAFETY: Tauri gives the NSWindow of `window`, which lives as long as it does.
    unsafe { ns_window.as_ref() }
}

pub fn hide(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.hide();
    }
}

/// The popover lost the focus: it closes, like a menu.
pub fn focus_lost(app: &AppHandle) {
    state(app).hidden_at = Some(Instant::now());
    hide(app);
}
