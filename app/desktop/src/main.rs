mod api_urls;
mod applications;
mod background;
mod basilisk;
mod bindings;
mod board;
mod brightness;
mod completion;
mod defy;
mod demo;
mod documents;
mod editor;
mod face;
mod hardware;
mod hud;
mod inspector;
mod keymaps;
mod keypad;
mod layers;
mod live;
mod login;
mod model;
mod mouse_comparison;
mod mouse_settings;
mod naga;
mod native;
mod native_drafts;
mod native_ui;
mod navigation;
mod polling;
mod preferences;
mod presets;
mod razer;
mod recovery;
mod scripts;
mod shortcuts;
mod standard_keyboard;
mod startup;
mod stick;
mod stick_monitor;
mod switching;
use navigation::{Library, Switcher};
mod ui;

use gpui_kit::{
    component::{
        Theme, ThemeMode,
        input::{Editor, EditorState, InputEvent, InputState},
    },
    prelude::*,
    *,
};
use model::{Device, Session};
use neuron_core::{Action as Binding, Key};
use std::{cell::Cell, rc::Rc, sync::Arc};
use ui::*;

const NAV: f32 = 214.;
const SIDE: f32 = 300.;
const BAR: f32 = 58.;
const INSET: f32 = 28.;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Configure,
    Test,
    Scripts,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ControlFocus {
    None,
    Physical,
    SharedViaSignal,
    Offboard(Key),
}

// Render the device bodies and their hit masks together, away from the UI thread.
// The device list, profiles and list view remain usable while this is in flight.
struct DeviceArt {
    mouse: Arc<RenderImage>,
    basilisk_side: basilisk::Side,
    naga: Arc<RenderImage>,
    sides: [naga::Side; 3],
    tartarus: keypad::Keypad,
    tartarus_v2: keypad::Keypad,
    stick: Arc<RenderImage>,
    roller: Arc<RenderImage>,
}

impl DeviceArt {
    fn new() -> Self {
        let renderer = SvgRenderer::new(Arc::new(()));
        Self {
            basilisk_side: basilisk::Side::new(&renderer),
            sides: [2, 6, 12].map(|n| naga::Side::new(n, &renderer)),
            naga: renderer.render_single_frame(include_bytes!("../assets/naga.svg"), 1.5).unwrap(),
            tartarus: keypad::Keypad::new(false, &renderer),
            tartarus_v2: keypad::Keypad::new(true, &renderer),
            stick: renderer.render_single_frame(include_bytes!("../assets/thumbstick.svg"), 1.).unwrap(),
            roller: renderer.render_single_frame(include_bytes!("../assets/roller.svg"), 1.).unwrap(),
            mouse: renderer.render_single_frame(include_bytes!("../assets/basilisk.svg"), 1.5).unwrap(),
        }
    }
}

struct Studio {
    menu: Option<async_channel::Sender<background::Event>>,
    startup: Option<startup::Startup>,
    modal: Option<editor::Op>,
    draft_name: Entity<InputState>,
    live: Option<live::Live>,
    session: Session,
    page: Page,
    theme: Palette,
    preferences: preferences::Preferences,
    hud: hud::Hud,
    list: bool,
    zoom: i32,
    hovered: Option<usize>,
    popup: Option<Point<Pixels>>,
    key_points: Option<inspector::points::Reading>,
    action_search: Entity<InputState>,
    action_cursor: Option<(SharedString, usize)>,
    before_test: bool,
    key_focus: ControlFocus,
    demo_active: usize,
    lighting: brightness::Designs,
    demo_copies: Vec<(neuron_io::PresetTarget, neuron_io::MouseSnapshot)>,
    art: Option<DeviceArt>,
    show_thumb: bool,
    grid: Arc<RenderImage>,
    logo: Arc<RenderImage>,
    filter: Entity<InputState>,
    switcher: Option<Switcher>,
    shortcuts: Option<shortcuts::Panel>,
    demo_shortcuts: neuron_core::Shortcuts,
    device_scroll: ScrollHandle,
    dialog_scroll: ScrollHandle,
    input_scroll: ScrollHandle,
    control_center: Rc<Cell<Option<Point<Pixels>>>>,
    defy: defy::Defy,
    focus: FocusHandle,
    search: Entity<InputState>,
    modules: scripts::Library,
    picker: Option<inspector::Picker>,
}

impl Studio {
    fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let draft_name = cx.new(|cx| InputState::new(w, cx).placeholder("Nom…"));
        cx.subscribe(&draft_name, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        let view = cx.weak_entity();
        w.on_window_should_close(cx, move |w, cx| {
            view.update(cx, |studio, cx| studio.close_window(w, cx)).unwrap_or(true)
        });
        let renderer = SvgRenderer::new(Arc::new(()));
        let action_search = cx.new(|cx| InputState::new(w, cx).placeholder("Rechercher une action…"));
        cx.subscribe(&action_search, |this, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.action_cursor = None;
                cx.notify();
            }
        })
        .detach();
        let search = cx.new(|cx| InputState::new(w, cx).placeholder("Rechercher…"));
        cx.subscribe(&search, |this, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                if let Some(p) = &mut this.picker {
                    p.reset_filter();
                }
                cx.notify();
            }
        })
        .detach();
        let filter = cx.new(|cx| InputState::new(w, cx).placeholder("Rechercher…"));
        cx.subscribe(&filter, |this, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                if let Some(p) = &mut this.switcher {
                    p.reset(&this.session, &this.filter.read(cx).value());
                }
                if let Some(editor::Op::ApiUrls(list)) = &mut this.modal {
                    list.reset();
                    this.dialog_scroll.scroll_to_item(0);
                }
                if let Some(editor::Op::Bindings(list)) = &mut this.modal {
                    list.cursor = 0;
                    this.dialog_scroll.scroll_to_item(0);
                }
                cx.notify();
            }
        })
        .detach();
        cx.observe_window_activation(w, |this, w, cx| {
            if !w.is_window_active() && this.popup.is_some() {
                this.close_inspector(w, cx);
            }
            if !w.is_window_active() && this.switcher.is_some() {
                this.close_library(w, cx);
            }
            if !w.is_window_active() && this.picker.is_some() {
                this.close_picker(w, cx);
            }
        })
        .detach();
        let art = cx.background_spawn(async { DeviceArt::new() });
        cx.spawn_in(w, async move |view, cx| {
            let art = art.await;
            let _ = view.update_in(cx, |studio, _w, cx| {
                studio.art = Some(art);
                cx.notify();
                #[cfg(feature = "snapshots")]
                snapshots::capture(_w, cx);
            });
        })
        .detach();
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
        let session = Session::new();
        let defy = defy::Defy::new(&model::keyboard(), cx);
        Self {
            menu: None,
            startup: None,
            modal: None,
            draft_name,
            live: None,
            session,
            page: Page::Configure,
            theme: DARK,
            preferences: Default::default(),
            hud: Default::default(),
            list: false,
            zoom: 100,
            hovered: None,
            popup: None,
            key_points: None,
            action_search,
            action_cursor: None,
            before_test: false,
            key_focus: ControlFocus::None,
            demo_active: 1,
            lighting: Default::default(),
            demo_copies: Vec::new(),
            logo: renderer.render_single_frame(include_bytes!("../assets/mark.svg"), 1.).unwrap(),
            filter,
            switcher: None,
            shortcuts: None,
            demo_shortcuts: shortcuts::examples(),
            device_scroll: ScrollHandle::new(),
            dialog_scroll: ScrollHandle::new(),
            input_scroll: ScrollHandle::new(),
            control_center: Rc::default(),
            art: None,
            show_thumb: false,
            defy,
            grid: renderer.render_single_frame(include_bytes!("../assets/grid.svg"), 0.6).unwrap(),
            focus,
            search,
            modules: Default::default(),
            picker: None,
        }
    }
    fn switch(&mut self, page: Page, w: &mut Window, cx: &mut Context<Self>) {
        self.hovered = None;
        self.popup = None;
        if page == Page::Test && self.page != Page::Test {
            self.before_test = self.session.native;
        }
        if self.page == Page::Test && page != Page::Test {
            self.session.native =
                self.before_test && !self.session.units.get(self.session.slot).is_some_and(|u| u.kind.neuron_only());
        }
        self.key_focus = ControlFocus::None;
        self.page = page;
        self.session.test_mode(page == Page::Test);
        self.picker = None;
        w.focus(&self.focus, cx);
        if page == Page::Scripts {
            self.load_modules(false, w, cx);
        }
    }
    fn change_layer(&mut self, l: usize) {
        self.session.layer = l;
        self.session.test_mode(self.page == Page::Test);
    }
    fn reset_device_view(&mut self) {
        self.key_focus = ControlFocus::None;
        self.show_thumb = false;
        self.input_scroll = ScrollHandle::new();
        self.zoom = 100;
        self.hovered = None;
    }
    fn undo(&mut self, redo: bool, cx: &mut Context<Self>) {
        self.popup = None;
        if self.page != Page::Configure {
            return;
        }
        if self.session.native {
            self.session.undo_native(redo);
            return;
        }
        let slot = self.session.slot;
        if let Some(live) = &mut self.live {
            live.docs.undo(&mut self.session, redo);
        } else {
            self.session.undo(redo);
        }
        if self.session.slot != slot {
            self.reset_device_view();
        } else {
            self.reconcile_list_focus();
        }
        self.device_scroll.scroll_to_item(self.session.slot);
        self.load_preview(cx);
    }
    fn key(&mut self, ev: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = &ev.keystroke;
        if matches!(self.startup, Some(startup::Startup::Recovery(_))) {
            self.recovery_key(ev, cx);
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        if self.startup.is_some() {
            if key.key == "enter" && !ev.is_held && !matches!(self.startup, Some(startup::Startup::Confirm(_))) {
                self.continue_startup(w, cx);
            }
            if key.modifiers.platform && matches!(key.key.as_str(), "q" | "w") {
                cx.quit();
            }
            return;
        }
        // A single Escape press should only dismiss the innermost shortcut dialog.
        if self.is_saving() || (self.shortcuts.is_some() && key.key == "escape" && ev.is_held) {
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        if !self.recording() && key.modifiers.platform && matches!(key.key.as_str(), "q" | "w") {
            if (key.key == "w" && self.close_window(w, cx)) || (key.key == "q" && self.allow_close(w, cx)) {
                cx.quit();
            }
        } else if let Some(field) = self.copy_name_field()
            && matches!(key.key.as_str(), "escape" | "enter")
        {
            if field.read(cx).is_composing() || key.modifiers != Modifiers::default() {
                return;
            }
            if !ev.is_held {
                self.copy_editor_key(key.key == "enter", w, cx);
            }
            w.prevent_default();
            cx.stop_propagation();
        } else if let Some(op) = &self.modal {
            if op.needs_name()
                && matches!(key.key.as_str(), "escape" | "enter")
                && (self.draft_name.read(cx).is_composing() || ev.is_held)
            {
                return;
            }
            if key.key == "escape" {
                if matches!(op, editor::Op::LightingPreview(..))
                    && let Some(field) = self.focused_model_name(w, cx)
                    && (field.read(cx).is_composing() || key.modifiers != Modifiers::default())
                {
                    return;
                }
                if matches!(op, editor::Op::LightingPreview(..)) && (ev.is_held || self.lighting.escape_library()) {
                    w.focus(&self.focus, cx);
                    cx.notify();
                } else {
                    self.close_op(w, cx);
                }
            } else if matches!(op, editor::Op::LightingPreview(..)) && key.key == "enter" {
                if ev.is_held || key.modifiers != Modifiers::default() || !self.confirm_model_name(w, cx) {
                    return;
                }
            } else if *op == editor::Op::TartarusKeymaps && key.modifiers.platform && key.key == "r" {
                if !ev.is_held {
                    self.refresh_keymaps(w, cx);
                }
            } else if matches!(op, editor::Op::ApiUrls(_))
                && key.modifiers == Modifiers::default()
                && matches!(key.key.as_str(), "up" | "down" | "enter")
            {
                self.api_key(&key.key, ev.is_held, cx);
            } else if matches!(op, editor::Op::Bindings(_)) && matches!(key.key.as_str(), "up" | "down" | "enter") {
                self.binding_key(&key.key, ev.is_held, w, cx);
            } else if matches!(op, editor::Op::Preferences { .. })
                && key.modifiers == Modifiers::default()
                && matches!(key.key.as_str(), "up" | "down" | "space" | "enter")
            {
                self.preference_key(&key.key, ev.is_held, w, cx);
            } else if key.key == "enter"
                && !ev.is_held
                && (op.needs_name()
                    || matches!(
                        op,
                        editor::Op::Automatic(_)
                            | editor::Op::Stick(_)
                            | editor::Op::Applications(_)
                            | editor::Op::RemoveBinding(_)
                            | editor::Op::Sensitivity(_)
                    ))
            {
                self.confirm_op(w, cx);
            } else if matches!(op, editor::Op::Applications(_)) && matches!(key.key.as_str(), "up" | "down" | "space") {
                self.application_key(&key.key, ev.is_held, cx);
            } else if matches!(op, editor::Op::Stick(_))
                && key.modifiers == Modifiers::default()
                && matches!(key.key.as_str(), "left" | "right" | "up" | "down")
            {
                self.stick_key(&key.key, cx);
            } else if matches!(op, editor::Op::Automatic(_))
                && matches!(key.key.as_str(), "left" | "right" | "up" | "down")
            {
                self.switching_key(&key.key, cx);
            } else {
                return;
            }
        } else if self.switcher.is_some() {
            if !matches!(key.key.as_str(), "escape" | "enter" | "down" | "up") {
                return;
            }
            self.navigate(&key.key, w, cx);
        } else if let Some(picker) = &self.picker {
            // Let the editor close its search panel before closing the draft.
            if picker.searching_script(cx) {
                return;
            }
            if key.key == "escape" {
                if !ev.is_held {
                    self.close_picker(w, cx);
                }
            } else if picker.recording {
                if !ev.is_held {
                    self.capture(key, w, cx);
                }
            } else if matches!(key.key.as_str(), "up" | "down") && picker.kind == inspector::Kind::Profile {
                self.move_profile_target(key.key == "down", cx);
            } else if matches!(key.key.as_str(), "up" | "down") && self.choosing_device() {
                self.move_device_target(key.key == "down", cx);
            } else if matches!(picker.kind, inspector::Kind::Text | inspector::Kind::Script) {
                if key.key != "enter" || !key.modifiers.platform || ev.is_held {
                    return;
                }
                self.apply(w, cx);
            } else if key.key == "enter" && !ev.is_held {
                if self.focus.is_focused(w) {
                    self.apply(w, cx);
                } else {
                    self.accept_first(w, cx);
                }
            } else {
                return;
            }
        } else if self.shortcuts.is_some() {
            if key.key == "escape" {
                self.back_shortcuts(w, cx);
            } else if key.modifiers.platform && key.key == "s" && !ev.is_held {
                if self.shortcut_edit().is_some_and(|e| e.step == shortcuts::Step::Edit) {
                    self.save_shortcut(w, cx);
                }
            } else {
                return;
            }
        } else if key.modifiers.platform && key.key == "," && self.popup.is_none() {
            self.open_preferences(w, cx);
        } else if self.popup.is_some() && key.key == "escape" {
            self.close_inspector(w, cx);
        } else if self.popup.is_some()
            && self.can_inspect()
            && matches!(key.key.as_str(), "up" | "down" | "left" | "right" | "enter")
        {
            match key.key.as_str() {
                "left" | "right" => return,
                "enter" => {} // Open on release so repeats stay out of the next field.
                _ => self.navigate_actions(&key.key, w, cx),
            }
        } else if self.page == Page::Scripts
            && key.modifiers.platform
            && matches!(key.key.as_str(), "n" | "s" | "enter" | "r")
        {
            if !ev.is_held {
                match key.key.as_str() {
                    "n" => self.open_op(editor::Op::AddModule, w, cx),
                    "s" => self.write_module(false, w, cx),
                    "r" => self.load_modules(false, w, cx),
                    _ => self.check_module(cx),
                }
            }
        } else if self.live.is_some() && key.modifiers.platform && key.key == "r" {
            if !ev.is_held {
                self.refresh(w, cx);
            }
        } else if self.live.is_none() && key.modifiers.platform && matches!(key.key.as_str(), "1" | "2" | "3") {
            self.switch(
                match key.key.as_str() {
                    "1" => Page::Configure,
                    "2" => Page::Test,
                    _ => Page::Scripts,
                },
                w,
                cx,
            );
        } else if self.page == Page::Scripts {
            if key.key != "enter" || key.modifiers != Modifiers::default() || !self.modules.call_focused(w, cx) {
                return;
            }
            if !ev.is_held {
                self.preview_module(cx);
            }
        } else if key.modifiers.platform && matches!(key.key.as_str(), "d" | "p" | "l") {
            self.open_library(
                match key.key.as_str() {
                    "d" => Library::Devices,
                    "p" if key.modifiers.shift => Library::NativeProfiles,
                    "p" => Library::Profiles,
                    "l" if key.modifiers.shift => self.inspected_key_layers().unwrap_or(Library::NativeLayers),
                    _ => Library::Layers,
                },
                w,
                cx,
            );
        } else if self.refreshing_via_position() {
            // The refreshed position might no longer send the previous signal.
            return;
        } else if self.via_mode() {
            match key.key.as_str() {
                "f" if key.modifiers.platform && self.can_find_via() => self.open_library(Library::ViaKeys, w, cx),
                "escape" => self.set_via_mode(false, w, cx),
                "left" | "right" | "up" | "down" => self.move_on_keyboard(&key.key),
                "enter" if !ev.is_held => {
                    if let Some(i) = self.session.via_preview().and_then(|p| p.selected) {
                        self.open_via_at(i, w, cx);
                    }
                }
                _ => return,
            }
        } else if key.modifiers.platform && key.key == "z" {
            if self.popup.is_some() {
                if self.action_search.focus_handle(cx).is_focused(w) && !self.action_search.read(cx).value().is_empty()
                {
                    return;
                }
                self.close_inspector(w, cx);
            }
            self.undo(key.modifiers.shift, cx);
        } else if self.page == Page::Configure && self.live.is_some() && key.modifiers.platform && key.key == "s" {
            if self.session.native {
                if self.session.can_save_native() {
                    self.review_native(w, cx);
                }
            } else {
                self.persist(false, cx);
            }
        } else if self.page == Page::Configure && self.live.is_some() && key.modifiers.platform && key.key == "n" {
            if self.session.native && self.session.can_create_slot() {
                self.open_op(editor::Op::CreateNative, w, cx);
            } else if !self.session.native {
                self.open_op(editor::Op::AddProfile, w, cx);
            }
        } else if key.key == "escape" && self.page == Page::Test {
            self.switch(Page::Configure, w, cx);
        } else if self.session.controls().is_empty() {
            return;
        } else if key.modifiers.platform
            && key.key == "f"
            && self.page == Page::Configure
            && (self.can_find_assignments() || self.session.unit().kind.standard_keyboard())
        {
            self.open_library(Library::Keys, w, cx);
        } else if (key.key == "enter" || key.modifiers.platform && key.key == "k")
            && self.page == Page::Configure
            && self.via_keys().is_some()
            && (!self.control_selected(self.session.selected) || self.keyboard_position_hidden(self.session.selected))
        {
            // An empty layer or an inherited position has no local signal to edit.
            return;
        } else if key.modifiers.platform && key.key == "k" && self.page == Page::Configure {
            self.open_keys(w, cx);
        } else if key.key == "escape" {
            self.switch(Page::Configure, w, cx);
        } else if self.page == Page::Test && !key.modifiers.platform && !ev.is_held {
            let position = if self.session.unit().kind.standard_keyboard() {
                inspector::keyboard_test_key(key)
            } else {
                Key::from_name(&key.key)
            };
            if let Some(key) = position
                && let Some(i) = (0..self.session.controls().len())
                    .find(|&i| self.session.signal(i) == Some(neuron_core::Signal::Key(key)))
            {
                self.pick_control(i, w, cx);
            }
        } else if self.page == Page::Configure && matches!(key.key.as_str(), "left" | "right" | "up" | "down") {
            if !self.list && self.session.unit().kind.standard_keyboard() {
                self.move_on_keyboard(&key.key);
            } else {
                self.step_control(matches!(key.key.as_str(), "left" | "up"));
            }
        } else if self.page == Page::Configure && key.key == "enter" {
            if let Some(key) = self.offboard_key() {
                self.open_inspector(Some(key), w, cx);
            } else {
                self.pick_control(self.session.selected, w, cx);
            }
            if let Some(center) = self.control_center.get() {
                self.popup = Some(center);
            }
        } else {
            return;
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    fn header(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let mut header = row()
            .h(px(BAR))
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(t.stroke))
            .bg(rgb(t.panel))
            .pr(px(16.))
            .child(
                row()
                    .w(px(NAV))
                    .flex_shrink_0()
                    .h_full()
                    .pl(px(83.))
                    .gap(px(6.))
                    .window_control_area(WindowControlArea::Drag)
                    .child(img(self.logo.clone()).size(px(24.)))
                    .child(bold("Neuron", 15., t.text)),
            );
        if self.startup.is_some() {
            return header;
        }
        if self.page == Page::Scripts {
            return header
                .child(bold("Scripts", 15., t.text))
                .child(gap().h_full().window_control_area(WindowControlArea::Drag))
                .child(
                    button("sliders-horizontal", "Retour", cx, |s, w, cx| s.switch(Page::Configure, w, cx))
                        .h(px(34.))
                        .px(px(13.))
                        .bg(rgb(t.raised))
                        .child(bold("Retour au studio", 13., t.text)),
                );
        }
        header =
            header.child(self.profile_selectors(cx)).child(gap().h_full().window_control_area(WindowControlArea::Drag));
        if self.page == Page::Configure {
            if self.live.is_some() {
                header = header.child(self.editor_bar(cx));
            } else {
                if self.demo_active != self.session.profile {
                    header = header.child(self.activation_button(cx));
                }
                for (id, name, redo) in [("undo-2", "Annuler", false), ("redo-2", "Rétablir", true)] {
                    if if self.session.native {
                        self.session.draft().is_some_and(|d| d.can_undo(redo))
                    } else {
                        self.session.can_undo(redo)
                    } {
                        header = header.child(tool(id, name, t, cx, move |s, _, cx| s.undo(redo, cx)));
                    }
                }
            }
        }
        if !self.session.profiles.is_empty() && !self.session.units.is_empty() {
            let testing = self.page == Page::Test;
            let name = if testing { "Fin du test" } else { "Tester" };
            header = header.child(
                button(if testing { "done" } else { "activity" }, name, cx, move |s, w, cx| {
                    s.switch(if testing { Page::Configure } else { Page::Test }, w, cx)
                })
                .ml(px(10.))
                .h(px(33.))
                .px(px(10.))
                .border_1()
                .border_color(rgb(t.stroke))
                .hover(move |d| d.bg(rgb(t.hover)))
                .child(icon(if testing { "x" } else { "play" }, 14., t.sub))
                .child(bold(name, 13., t.text)),
            );
        }
        header
    }
}

impl Render for Studio {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let mut root = col()
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(rgb(t.bg))
            .text_color(rgb(t.text))
            .text_size(px(13.))
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key))
            .capture_key_up(cx.listener(|s, ev: &KeyUpEvent, w, cx| {
                if ev.keystroke.key == "enter" && s.popup.is_some() && s.action_search.focus_handle(cx).is_focused(w) {
                    s.navigate_actions("enter", w, cx);
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .when(
                self.page == Page::Configure
                    && self.startup.is_none()
                    && self.modal.is_none()
                    && self.switcher.is_none()
                    && self.shortcuts.is_none()
                    && self.picker.is_none()
                    && self.popup.is_none()
                    && !self.is_saving()
                    && !self.refreshing_via_position()
                    && !self.session.controls().is_empty(),
                |root| {
                    root.key_context("DeviceBoard")
                        .on_action(cx.listener(|s, _: &NextControl, _, cx| {
                            s.step_control(false);
                            cx.notify();
                        }))
                        .on_action(cx.listener(|s, _: &PreviousControl, _, cx| {
                            s.step_control(true);
                            cx.notify();
                        }))
                },
            )
            .child(self.header(cx));
        if let Some(state) = &self.startup {
            return root.child(self.startup_panel(state, cx));
        }
        if self.page == Page::Scripts {
            root = root.child(self.scripts(cx));
        } else {
            root = root.child(row().flex_1().min_h_0().items_stretch().child(self.sidebar(cx)).when_else(
                self.session.units.is_empty(),
                |r| r.child(self.empty_inventory(cx)),
                |r| r.child(self.board(w, cx)),
            ));
        }
        if let Some(pos) = self.popup
            && self.session.controls().get(self.session.selected).is_some()
        {
            root = root.child(self.inspector(pos, w, cx));
        }
        if let Some(p) = &self.switcher {
            root = root.child(self.library_dialog(p, cx));
        }
        if let Some(panel) = &self.shortcuts {
            root = root.child(self.shortcuts_dialog(panel, cx));
        }
        if let Some(p) = &self.picker {
            root = root.child(self.dialog(p, cx));
        }
        if self.modal.is_some() || self.is_saving() {
            root = root.child(self.editor_dialog(cx));
        }
        root
    }
}

gpui_kit::actions!(neuron, [NextControl, PreviousControl]);

fn init(cx: &mut App) {
    gpui_kit::init(cx);
    cx.bind_keys([
        KeyBinding::new("tab", NextControl, Some("DeviceBoard")),
        KeyBinding::new("shift-tab", PreviousControl, Some("DeviceBoard")),
    ]);
}

fn main() {
    let app = application().with_assets(assets::AllAssets);
    app.on_reopen(|cx| background::show(cx));
    app.run(|cx| {
        init(cx);
        Theme::change(ThemeMode::Dark, None, cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let bounds = Bounds::centered(None, size(px(1260.), px(800.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(1060.), px(680.))),
            titlebar: Some(TitlebarOptions {
                title: Some("Neuron".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(18.), px(22.))),
            }),
            ..Default::default()
        };
        let collection = std::env::args_os().skip(1).any(|arg| arg == "--collection");
        let show_defy = std::env::args_os().skip(1).any(|arg| arg == "--defy");
        let show_demo = std::env::args_os().skip(1).any(|arg| arg == "--demo");
        let demo = collection
            || show_defy
            || show_demo
            || std::env::args_os().skip(1).any(|arg| arg == "--check-menu")
            || cfg!(feature = "snapshots") && std::env::var_os("NEURON_SNAPSHOTS").is_some();
        gpui_kit::open_window(options, cx, move |w, cx| {
            cx.new(|cx| {
                let mut studio = Studio::new(w, cx);
                #[cfg(feature = "snapshots")]
                if std::env::args_os().any(|a| a == "--check-menu") {
                    studio.check_menu(w, cx);
                    return studio;
                }
                if !demo {
                    studio.load_preferences(w, cx);
                    if recovery::requested() {
                        studio.open_recovery(cx);
                    } else {
                        studio.start_background(false, w, cx);
                    }
                }
                if collection {
                    studio.session.expand_demo();
                } else if show_demo {
                    studio.session.units.push(demo::tartarus());
                }
                if show_defy {
                    studio.session.select_slot(1);
                }
                studio
            })
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
#[cfg(feature = "snapshots")]
mod snapshots;

#[cfg(all(test, feature = "snapshots"))]
mod interactions;
