//! The menu and the editor live on GPUI's foreground executor. Device scans,
//! script callbacks and input events never wait for the UI.
use super::{
    Studio,
    hud::Hud,
    scripts::Console,
    startup::{self, Startup, Trial},
};
use async_channel::Sender;
use gpui_kit::{prelude::*, *};
use neuron_core::Output;
use neuron_runtime::{
    Change, Engine, remote,
    routing::{Snapshot, Status},
};
use neuron_script::Scripts;
use std::{
    path::PathBuf,
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};
use tray_icon::{
    Icon, TrayIconBuilder,
    menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu},
};

pub(super) enum Event {
    Changed(Change),
    TrialExpired,
    Inventory,
    Menu(String),
    ScriptOutput,
    Applications,
    Frontmost,
}
enum ScriptAction {
    Post(Vec<Output>),
    Select(String),
}
struct Host {
    actions: mpsc::Sender<ScriptAction>,
    events: Sender<Event>,
    hud: Hud,
    console: Console,
}

impl Host {
    fn wake_console(&self, needed: bool) {
        if needed {
            let _ = self.events.try_send(Event::ScriptOutput);
        }
    }
}

impl neuron_script::Host for Host {
    fn post(&self, outputs: Vec<Output>) {
        let _ = self.actions.send(ScriptAction::Post(outputs));
    }
    fn set_profile(&self, id: String) {
        let _ = self.actions.send(ScriptAction::Select(id));
    }
    fn hud_list(&self, items: Vec<String>, index: usize) {
        self.hud.list(items, index);
    }
    fn hud_text(&self, text: String) {
        self.hud.text(text);
    }
    fn hud_hide(&self) {
        self.hud.hide();
    }
    fn log(&self, line: String) {
        eprintln!("[script] {line}");
        self.wake_console(self.console.push(&line, false));
    }
    fn error(&self, message: String) {
        eprintln!("[script] {message}");
        self.wake_console(self.console.push(&message, true));
    }
    fn loaded(&self, failed: Vec<(String, String)>) {
        let error = failed.into_iter().next().map(|(name, message)| format!("{name}.js : {message}"));
        self.wake_console(self.console.loaded(error.as_deref()));
    }
}

pub(super) fn engine(dir: PathBuf, events: Sender<Event>, console: Console, hud: Hud) -> Arc<Engine> {
    let (actions, inbox) = mpsc::channel();
    let host = Host { actions, events: events.clone(), hud, console };
    let scripts = Arc::new(Scripts::start(dir.join("scripts"), Arc::new(host)));
    let app = Engine::new(dir, scripts, move |change| {
        let _ = events.try_send(Event::Changed(change));
    });
    // Selecting a profile can reload scripts. Never do it on the JS thread.
    let weak = Arc::downgrade(&app);
    thread::spawn(move || {
        for action in inbox {
            let Some(app) = weak.upgrade() else { break };
            match action {
                ScriptAction::Post(outputs) => app.routing.post_outputs(outputs),
                ScriptAction::Select(id) => {
                    if app.routing.select(&id) {
                        app.notify();
                    }
                }
            }
        }
    });
    app
}

fn menu(
    state: &Snapshot,
    error: Option<&str>,
    units: &[super::model::Unit],
    login: Option<(&'static str, bool)>,
    login_error: Option<&str>,
) -> Result<Menu, tray_icon::menu::Error> {
    let menu = Menu::new();
    let item = |id: &str, label: &str| menu.append(&MenuItem::with_id(id, label, true, None));
    let note = |text: &str| menu.append(&MenuItem::new(text, false, None));
    item("open", "Ouvrir Neuron")?;
    menu.append(&PredefinedMenuItem::separator())?;
    match &state.status {
        Status::NeedsAccess => item("access", "Autoriser Neuron dans Accessibilité…")?,
        Status::Failed(message) => note(message)?,
        Status::Interrupted => note("Pause de sécurité · vérifie tes accès avant de reprendre")?,
        Status::Paused => note("Routage en pause")?,
        Status::Active => {}
    }
    if let Some(message) = error {
        note(&format!("Script · {}", message.chars().take(80).collect::<String>()))?;
    }
    if !state.broken.is_empty() || state.shortcuts_broken || state.settings_broken {
        note("Configuration partiellement illisible")?;
    }
    let profiles = Submenu::new(format!("Profil · {}", state.active_name().unwrap_or("Aucun")), true);
    for (id, name) in &state.profiles {
        profiles.append(&CheckMenuItem::with_id(
            format!("profile/{id}"),
            name,
            true,
            Some(id) == state.active.as_ref(),
            None,
        ))?;
    }
    menu.append(&profiles)?;
    let current = state.current_layer.as_ref().map(|id| &id.0);
    let name = state.layers.iter().find(|l| Some(&l.id) == current).map(|l| l.name.as_str());
    let layers =
        Submenu::new(name.map_or_else(|| "Couche".into(), |n| format!("Couche · {n}")), state.status == Status::Active);
    for layer in &state.layers {
        layers.append(&CheckMenuItem::with_id(
            format!("layer/{}", layer.id),
            &layer.name,
            true,
            Some(&layer.id) == current,
            None,
        ))?;
    }
    menu.append(&layers)?;
    let devices = Submenu::new("Appareils", !units.is_empty());
    for unit in units {
        let Some(r) = &unit.reading else { continue };
        if r.status == super::live::State::Disconnected {
            continue;
        }
        let details = r.stats.join(" · ");
        devices.append(&MenuItem::with_id(
            format!("device/{}", unit.id.0),
            format!("{} · {details}", unit.name),
            true,
            None,
        ))?;
    }
    menu.append(&devices)?;
    item(
        "pause",
        match state.status {
            Status::Active => "Mettre en pause",
            Status::Failed(_) => "Relancer le routage",
            Status::NeedsAccess => "Vérifier les accès",
            Status::Paused => "Reprendre le routage",
            Status::Interrupted => "Retester pendant 15 s…",
        },
    )?;
    menu.append(&PredefinedMenuItem::separator())?;
    if let Some((label, enabled)) = login {
        menu.append(&CheckMenuItem::with_id("login", label, true, enabled, None))?;
        if let Some(error) = login_error {
            note(error)?;
        }
    }
    menu.append(&PredefinedMenuItem::separator())?;
    item("folder", "Dossier de configuration…")?;
    item("reload", "Recharger la configuration")?;
    menu.append(&PredefinedMenuItem::separator())?;
    item("quit", "Quitter Neuron")?;
    Ok(menu)
}

pub(super) fn config_dir() -> Result<PathBuf, String> {
    Ok(std::env::home_dir()
        .ok_or("Dossier utilisateur introuvable.")?
        .join("Library/Application Support/com.aplikali.neuron"))
}

impl Studio {
    pub(super) fn close_window(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.menu.is_some() {
            if matches!(self.modal, Some(super::editor::Op::StickMonitor(_))) {
                self.close_op(w, cx);
            }
            // Keep the window and its drafts alive, even during a save.
            cx.hide();
            false
        } else {
            self.allow_close(w, cx)
        }
    }

    pub(super) fn start_background(&mut self, requested: bool, w: &mut Window, cx: &mut Context<Self>) {
        if let Err(message) = self.connect(requested, w, cx) {
            self.startup = Some(Startup::Error(message));
        }
        cx.notify();
    }

    fn connect(&mut self, requested: bool, w: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let dir = config_dir()?;
        self.startup = startup::check(&dir, requested);
        if self.startup.is_some() {
            return Ok(());
        }
        let listener = remote::reserve().map_err(|e| {
            if e.kind() == std::io::ErrorKind::AddrInUse {
                format!("Quitte l’autre version de Neuron dans la barre des menus, puis réessaie. Le port local {} est déjà utilisé.",remote::PORT)
            } else {
                format!("Impossible de démarrer le service local. {e}")
            }
        })?;
        // Recovery can clear the confirmation between preflight and acquiring the port.
        if !requested && !startup::marker(&dir).is_file() {
            self.startup = Some(Startup::Ready);
            return Ok(());
        }
        let (tx, rx) = async_channel::unbounded();
        let app = engine(dir.clone(), tx.clone(), self.modules.console.clone(), self.hud.clone());
        let marker = startup::marker(&dir);
        self.install_menu(dir, app.clone(), tx, rx, w, cx)?;
        if requested {
            self.begin_trial(&app, marker);
        } else {
            app.start();
        }
        remote::start(app.clone(), listener, |job| dispatch2::DispatchQueue::main().exec_async(job));
        self.start_live(app.reader(), w, cx);
        let access = app.clone();
        cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                if access.routing.check_access() {
                    access.notify();
                }
            }
        })
        .detach();
        Ok(())
    }

    fn begin_trial(&mut self, app: &Arc<Engine>, marker: PathBuf) {
        let tx = self.menu.clone().expect("menu installed before trial");
        self.startup = Some(Startup::Confirm(Trial::begin(app.clone(), marker, move || {
            let _ = tx.try_send(Event::TrialExpired);
        })));
        app.routing.start_trial();
        app.notify();
    }

    fn toggle_routing(&mut self, app: &Arc<Engine>, w: &mut Window, cx: &mut Context<Self>) {
        let routing = &app.routing;
        if routing.running() {
            routing.toggle_pause();
        } else if !neuron_io::input::input_monitoring_granted() {
            cx.open_url("x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent");
            return;
        } else if !neuron_io::input::accessibility_granted(false) {
            cx.open_url("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility");
            return;
        } else if matches!(self.startup, Some(Startup::Confirm(_))) {
            return;
        } else {
            let marker = startup::marker(&routing.config_dir());
            if routing.snapshot().status == Status::Interrupted || !marker.is_file() {
                show(cx);
                w.activate_window();
                self.begin_trial(app, marker);
                cx.notify();
                return;
            }
            if routing.paused() {
                routing.toggle_pause();
            } else {
                routing.start(false);
            }
        }
        app.notify();
    }

    // Batch redraws and refresh the menu only when the error indicator changes.
    fn receive_console(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |view, cx| {
            cx.background_executor().timer(Duration::from_millis(100)).await;
            let _ = view.update(cx, |studio, cx| {
                let error = studio.modules.console.acknowledge();
                if studio.modules.runtime_error != error {
                    studio.modules.runtime_error = error;
                    if let Some(tx) = &studio.menu {
                        let _ = tx.try_send(Event::Inventory);
                    }
                }
                if studio.page == super::Page::Scripts {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn install_menu(
        &mut self,
        dir: PathBuf,
        app: Arc<Engine>,
        tx: Sender<Event>,
        rx: async_channel::Receiver<Event>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let pixels =
            ::image::load_from_memory(include_bytes!("../assets/tray.png")).map_err(|e| e.to_string())?.into_rgba8();
        let (width, height) = pixels.dimensions();
        let icon = Icon::from_rgba(pixels.into_raw(), width, height).map_err(|e| e.to_string())?;

        let mut login = super::login::option();
        let mut previous = app.routing.snapshot();
        let tray = TrayIconBuilder::new()
            .with_tooltip("Neuron")
            .with_icon_templated(icon)
            .with_menu(Box::new(menu(&previous, None, &[], login, None).map_err(|e| e.to_string())?))
            .build()
            .map_err(|e| e.to_string())?;
        self.menu = Some(tx.clone());
        let focus_events = tx.clone();
        let _ = tx.try_send(Event::Applications);
        MenuEvent::set_event_handler(Some(Arc::new(move |event| {
            let _ = tx.try_send(Event::Menu(event.id.0));
        })));

        cx.set_activation_policy(ActivationPolicy::Accessory);
        let on_quit = app.clone();
        App::on_app_quit(cx, move |_| {
            MenuEvent::set_event_handler(None);
            on_quit.stop();
            async {}
        })
        .detach();
        cx.spawn_in(w, async move |view, cx| {
            let mut login_error = None;
            let mut interrupted = false;
            let mut observer = None;
            while let Ok(event) = rx.recv().await {
                let result = view.update_in(cx, |studio, w, cx| {
                    let routing = &app.routing;
                    match event {
                        Event::Applications => {
                            observer = (!routing.applications().is_empty())
                                .then(|| super::applications::Observer::new(focus_events.clone()));
                            if let Some(observer) = &observer {
                                observer.update(routing);
                            } else {
                                routing.set_frontmost(None);
                            }
                        }
                        Event::Frontmost => {
                            let Some(observer) = &observer else { return };
                            if !observer.update(routing) {
                                return;
                            }
                        }
                        Event::TrialExpired => {
                            if matches!(studio.startup, Some(Startup::Confirm(_))) {
                                studio.startup = Some(Startup::Paused);
                                cx.notify();
                            }
                        }
                        Event::Inventory | Event::Changed(Change::Routing) => {}
                        Event::Changed(Change::Wheel) => {
                            studio.session.sync_wheels(|id, address| app.cached_wheel(id, address));
                            cx.notify();
                            return;
                        }
                        Event::Changed(Change::Devices) => {
                            studio.inventory_changed(cx);
                            return;
                        }
                        Event::ScriptOutput => {
                            studio.receive_console(cx);
                            return;
                        }
                        Event::Menu(id) => match id.as_str() {
                            "open" => {
                                show(cx);
                                w.activate_window();
                            }
                            "quit" => {
                                if studio.allow_close(w, cx) {
                                    cx.quit();
                                } else {
                                    show(cx);
                                    w.activate_window();
                                }
                                return;
                            }
                            "folder" => cx.open_with_system(&dir),
                            "access" => cx.open_url(
                                "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
                            ),
                            "login" => {
                                login_error = super::login::toggle().err();
                                login = super::login::option();
                            }
                            "pause" => {
                                studio.toggle_routing(&app, w, cx);
                                return;
                            }
                            "reload" => {
                                routing.reload();
                                app.notify();
                                studio.refresh(w, cx);
                            }
                            _ => {
                                if let Some(id) = id.strip_prefix("device/") {
                                    show(cx);
                                    w.activate_window();
                                    if studio.popup.is_none()
                                        && studio.modal.is_none()
                                        && studio.picker.is_none()
                                        && studio.shortcuts.is_none()
                                        && !studio.is_saving()
                                        && studio.page == super::Page::Configure
                                        && let Some(i) = studio.session.units.iter().position(|u| u.id.0 == id)
                                    {
                                        studio.choose(super::Library::Devices, i, w, cx);
                                    }
                                } else if let Some(id) = id.strip_prefix("profile/") {
                                    routing.select(id);
                                    app.notify();
                                } else if let Some(id) = id.strip_prefix("layer/") {
                                    routing.pick_layer(id);
                                }
                            }
                        },
                    }
                    let state = routing.snapshot();
                    if !interrupted && state.status == Status::Interrupted {
                        let _ = std::fs::remove_file(startup::marker(&dir));
                        if !matches!(studio.startup, Some(Startup::Confirm(_))) {
                            studio.hud.safety_pause();
                        }
                    }
                    if let Some(message) = studio.preferences.notice(&previous, &state) {
                        studio.hud.notice(message);
                    }
                    interrupted = state.status == Status::Interrupted;
                    if let Ok(next) = menu(
                        &state,
                        studio.modules.runtime_error.as_deref(),
                        &studio.session.units,
                        login,
                        login_error.as_deref(),
                    ) {
                        tray.set_menu(Some(Box::new(next)));
                    }
                    if let Some(live) = &mut studio.live {
                        live.docs.active = state.active.clone();
                        live.host = (&state.status).into();
                        cx.notify();
                    }
                    previous = state;
                });
                if result.is_err() {
                    break;
                }
            }
        })
        .detach();
        Ok(())
    }
}

pub(super) fn show(cx: &App) {
    let mtm = objc2::MainThreadMarker::new().expect("GPUI main thread");
    objc2_app_kit::NSApplication::sharedApplication(mtm).unhide(None);
    cx.activate(true);
}

// Native smoke test. Never start the input service, bind a port or scan devices.
#[cfg(feature = "snapshots")]
impl Studio {
    pub(super) fn check_menu(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        use objc2_app_kit::NSApplication;
        let dir = std::env::temp_dir().join(format!("neuron-menu-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let (tx, rx) = async_channel::unbounded();
        let app = engine(dir.clone(), tx.clone(), self.modules.console.clone(), self.hud.clone());
        let profile = app.routing.create_profile("Test").unwrap();
        self.install_menu(dir.clone(), app.clone(), tx.clone(), rx, w, cx).unwrap();
        tx.try_send(Event::Inventory).unwrap();
        cx.spawn(async move |view, cx| {
            let native = NSApplication::sharedApplication(objc2::MainThreadMarker::new().unwrap());
            let delay = Duration::from_millis(650);
            cx.background_executor().timer(delay).await;
            let window = native
                .windows()
                .iter()
                .find(|w| w.isVisible() && w.title().to_string() == "Neuron")
                .expect("visible editor");
            window.performClose(None);
            cx.background_executor().timer(delay).await;
            assert!(native.isHidden());
            if std::env::args_os().any(|a| a == "--diagnostics") {
                eprintln!("Hidden editor, isolated engine, no hardware or tap. Sampling for 15 s.");
                cx.background_executor().timer(Duration::from_secs(15)).await;
            }
            assert!(app.routing.has_profile("default"));
            tx.try_send(Event::Menu(format!("profile/{profile}"))).unwrap();
            cx.background_executor().timer(delay).await;
            assert_eq!(app.routing.snapshot().active.as_deref(), Some(profile.as_str()));
            assert!(native.isHidden());
            tx.try_send(Event::Menu(format!("device/{}", super::model::KEYBOARD))).unwrap();
            cx.background_executor().timer(delay).await;
            assert!(!native.isHidden() && window.isVisible());
            assert!(view.update(cx, |studio, _| studio.session.unit().kind == super::Device::Keyboard).unwrap());
            eprintln!("Verified native close, background profile switching, menu reopen on device");
            std::fs::remove_dir_all(dir).unwrap();
            tx.try_send(Event::Menu("quit".into())).unwrap();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{Console, Event, Host, Hud, mpsc};
    use neuron_script::Host as _;

    #[test]
    fn script_console_delivers_one_notification_per_batch() {
        let (actions, _) = mpsc::channel();
        let (events, rx) = async_channel::unbounded();
        let host = Host { actions, events, hud: Hud::default(), console: Console::default() };
        host.log("message".into());
        host.error("a.js : failed".into());
        host.loaded(vec![("a".into(), "failed".into())]);
        assert!(matches!(rx.try_recv(), Ok(Event::ScriptOutput)));
        assert!(rx.is_empty());
        assert_eq!(host.console.acknowledge().as_deref(), Some("a.js : failed"));
        host.loaded(vec![]);
        assert!(matches!(rx.try_recv(), Ok(Event::ScriptOutput)));
        assert_eq!(host.console.acknowledge(), None);
    }

    #[cfg(feature = "snapshots")]
    #[gpui_kit::test]
    fn script_console_refreshes_after_a_batch_without_a_live_session(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::{AppContext, test::TestWindowExt};
        use std::time::Duration;

        let (window, view) = crate::interactions::mount(cx, 1060., 680.);
        let (events, rx) = async_channel::unbounded();
        let console = cx
            .update_window(window, |_, w, cx| {
                w.render_frame(cx);
                w.click("scripts", cx);
                view.update(cx, |studio, _| {
                    studio.menu = Some(events.clone());
                    studio.modules.console.clone()
                })
            })
            .unwrap();
        let (actions, _) = mpsc::channel();
        let host = Host { actions, events, hud: Hud::default(), console };
        let dispatch = |cx: &mut gpui_kit::TestAppContext| {
            assert!(matches!(rx.try_recv(), Ok(Event::ScriptOutput)));
            view.update(cx, |studio, cx| studio.receive_console(cx));
            cx.run_until_parked();
            assert!(rx.is_empty());
            cx.executor().advance_clock(Duration::from_millis(100));
            cx.run_until_parked();
        };
        host.log("first".into());
        host.error("F14 failed".into());
        dispatch(cx);
        assert!(matches!(rx.try_recv(), Ok(Event::Inventory)));
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.find("console-error").visible());
            w.click("script-console", cx);
            w.click("eraser", cx);
            assert!(w.find("console-error").visible());
        })
        .unwrap();
        host.log("second".into());
        dispatch(cx);
        assert!(rx.is_empty());
        host.loaded(vec![]);
        dispatch(cx);
        assert!(matches!(rx.try_recv(), Ok(Event::Inventory)));
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("console-error").is_none());
        })
        .unwrap();
    }
}
