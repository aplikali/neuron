mod device;
mod menu;
pub(super) mod points;
mod script;
mod tartarus;
use super::*;
use gpui_kit::component::input::{Input, Textarea, TextareaState};
use neuron_core::{LayerMode, MediaKey, Signal};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Keys,
    Mouse,
    Media,
    Layer,
    Profile,
    Device,
    Text,
    Script,
    Off,
    Inherit,
    Combine,
    Other,
}

const MODS: [Key; 4] = [Key(0xe0), Key(0xe1), Key(0xe2), Key(0xe3)];

// GPUI translates the key to the active layout and can fold Shift into a symbol.
// Use only the key-down already being dispatched to this window during capture or simulation.
fn current_mac_key() -> Option<(u16, bool)> {
    #[cfg(target_os = "macos")]
    if !cfg!(test) {
        use objc2_app_kit::{NSApplication, NSEventModifierFlags, NSEventType};
        let event = NSApplication::sharedApplication(objc2::MainThreadMarker::new()?).currentEvent()?;
        if event.r#type() == NSEventType::KeyDown {
            return Some((event.keyCode(), event.modifierFlags().contains(NSEventModifierFlags::Shift)));
        }
    }
    None
}

fn captured_key(k: &Keystroke, mac_key: Option<(u16, bool)>) -> Option<(Key, [bool; 4])> {
    let m = k.modifiers;
    if let Some((code, shift)) = mac_key {
        let key = neuron_io::input::keycode::key_for_code(code)?;
        return Some((key, [m.control, shift, m.alt, m.platform]));
    }
    let name = match k.key.as_str() {
        "[" => "left_bracket",
        "]" => "right_bracket",
        "-" => "minus",
        "=" => "equal",
        "/" => "slash",
        "," => "comma",
        "." => "period",
        ";" => "semicolon",
        "'" => "quote",
        "\\" => "backslash",
        "`" => "grave",
        key => key,
    };
    Some((Key::from_name(name)?, [m.control, m.shift, m.alt, m.platform]))
}

// The printed AZERTY letter and the current input source can differ.
// Match the same physical position as a click on the keyboard diagram.
pub(super) fn keyboard_test_key(k: &Keystroke) -> Option<Key> {
    captured_key(k, current_mac_key()).map(|(key, _)| key)
}

// End suspension on capture, cancellation, focus loss or replacement of the picker.
struct ShortcutSuspension(Arc<neuron_runtime::Engine>);
impl Drop for ShortcutSuspension {
    fn drop(&mut self) {
        self.0.routing.suspend_shortcuts(false);
    }
}

pub struct Picker {
    pub(super) kind: Kind,
    offboard: Option<Key>,
    pub(super) native: Option<native::Value>,
    pub(super) stored: Option<Result<neuron_runtime::StoredActions, String>>,
    loading: Option<Task<()>>,
    modifiers: [bool; 4],
    key: Option<Key>,
    pub(super) recording: bool,
    trigger: bool,
    suspension: Option<ShortcutSuspension>,
    unsupported: bool,
    choice: Option<Binding>,
    target: Option<neuron_core::DeviceId>,
    pad_page: tartarus::Page,
    cursor: Option<usize>,
    pub(super) dpi: Option<Entity<InputState>>,
    pub(super) clutch: Option<hardware::DpiAxes>,
    scroll: ScrollHandle,
    text: Option<Entity<TextareaState>>,
    script: Option<script::Snippet>,
    pub(super) layer_mode: LayerMode,
}

fn keycap(label: String, t: Palette) -> Div {
    bold(label, 13., t.text)
        .flex_shrink_0()
        .px(px(8.))
        .py(px(3.))
        .rounded(px(5.))
        .bg(rgb(t.raised))
        .border_1()
        .border_color(rgb(t.stroke))
}

impl Picker {
    pub(super) fn superkey_preview(&self, number: u8, s: &Session, t: Palette) -> Option<Div> {
        let stored = self.stored.as_ref()?.as_ref().ok()?;
        let actions = stored.superkeys.get(usize::from(number.checked_sub(1)?))?;
        let gestures = ["Appui", "Maintien", "Appui puis maintien", "Double appui", "Double appui puis maintien"];
        let mut preview = col().gap(px(5.)).child(section("Gestes", t));
        if actions.iter().all(Option::is_none) {
            let message = "Aucun geste configuré";
            return Some(
                preview.child(text(message, 13., t.sub).id("superkey-empty").test_support().aria_label(message)),
            );
        }
        for (i, (gesture, action)) in gestures.into_iter().zip(actions).enumerate() {
            let Some(action) = action else { continue };
            let mut label = native::Value::Key(action.clone()).label();
            if let neuron_devices::defy::KeymapKey::Layer { layer, .. } = action
                && let Some((name, _)) = layer.checked_sub(1).and_then(|i| s.native_layers().get(usize::from(i)))
                && name != &format!("Couche {layer}")
            {
                label.push_str(&format!(" · {name}"));
            }
            preview = preview.child(
                row()
                    .id(("superkey-gesture", i))
                    .test_support()
                    .aria_label(format!("{gesture} · {label}"))
                    .child(text(gesture, 13., t.sub))
                    .child(gap())
                    .child(keycap(label, t).max_w(px(246.)).truncate()),
            );
        }
        Some(preview)
    }

    pub(super) fn macro_preview(&self, number: u8, t: Palette) -> Option<Div> {
        let stored = self.stored.as_ref()?.as_ref().ok()?;
        let steps = stored.macros.get(usize::from(number.checked_sub(1)?))?;
        let preview = row().gap(px(12.)).child(section("Touches", t));
        let caps = row().id(("macro-preview", usize::from(number))).test_support().flex_1();
        if steps.is_empty() {
            let message = "Aucune touche à afficher";
            return Some(preview.child(caps.aria_label(message).child(text(message, 13., t.sub))));
        }
        let labels: Vec<_> = steps.iter().map(|step| native::Value::Key(step.clone()).label()).collect();
        let caps = caps
            .aria_label(labels.join(", "))
            .flex_wrap()
            .gap(px(5.))
            .max_h(px(59.))
            .overflow_y_scroll()
            .children(labels.into_iter().map(|label| keycap(label, t)));
        Some(preview.child(caps))
    }

    fn new(kind: Kind) -> Self {
        Self {
            kind,
            offboard: None,
            native: None,
            stored: None,
            loading: None,
            modifiers: [false; 4],
            key: None,
            recording: false,
            trigger: false,
            suspension: None,
            unsupported: false,
            choice: None,
            target: None,
            pad_page: tartarus::Page::default(),
            cursor: None,
            dpi: None,
            clutch: None,
            scroll: ScrollHandle::new(),
            text: None,
            script: None,
            layer_mode: LayerMode::MoveTo,
        }
    }
    pub(super) fn searching_script(&self, cx: &App) -> bool {
        self.script.as_ref().is_some_and(|s| s.field.read(cx).search_session().open)
    }
    pub(super) fn reset_filter(&mut self) {
        if self.kind == Kind::Profile || (self.kind == Kind::Device && self.target.is_none()) {
            self.cursor = None;
            self.choice = None;
            self.scroll.scroll_to_item(0);
        }
    }
    pub(super) fn binding(&self) -> Option<Binding> {
        if self.kind == Kind::Keys {
            let key = self.key?;
            let mut keys: Vec<_> =
                MODS.iter().zip(self.modifiers).filter_map(|(&k, on)| (on && k != key).then_some(k)).collect();
            keys.push(key);
            Some(Binding::Keys { keys })
        } else {
            self.choice.clone()
        }
    }
}
pub(super) fn kind(a: Option<&Binding>) -> Kind {
    match a {
        Some(Binding::Keys { .. }) => Kind::Keys,
        Some(Binding::Button { .. } | Binding::Scroll { .. }) => Kind::Mouse,
        Some(Binding::Media { .. }) => Kind::Media,
        Some(Binding::Layer { .. }) => Kind::Layer,
        Some(Binding::Text { .. }) => Kind::Text,
        Some(Binding::Profile { .. }) => Kind::Profile,
        Some(Binding::Device { .. }) => Kind::Device,
        Some(Binding::Disabled) => Kind::Off,
        Some(Binding::CombineDirections) => Kind::Combine,
        None => Kind::Inherit,
        Some(Binding::Script { .. }) => Kind::Script,
    }
}
fn matching_keys(query: &str) -> Vec<Key> {
    let query = query.trim().to_lowercase();
    (4..=0xe7)
        .map(Key)
        .filter(|k| {
            let Some(name) = k.name() else { return false };
            let alias = match name {
                "enter" => "entrée retour",
                "space" => "espace",
                "escape" => "échap echap",
                "left" => "gauche",
                "right" => "droite",
                "up" => "haut",
                "down" => "bas",
                "backspace" => "effacer",
                "delete" => "supprimer",
                "left_shift" | "right_shift" => "maj",
                "left_gui" | "right_gui" => "cmd commande",
                "left_alt" | "right_alt" => "option",
                _ => "",
            };
            name.contains(&query) || model::key_label(*k).to_lowercase().contains(&query) || alias.contains(&query)
        })
        .collect()
}

impl Studio {
    pub(super) fn open_trigger(&mut self, capture: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.shortcut_edit() else { return };
        let mut picker = Picker::new(Kind::Keys);
        picker.trigger = true;
        if let Some((key, mods)) = edit.combo {
            picker.key = Some(key);
            picker.modifiers = MODS.map(|m| mods.contains(neuron_core::Modifiers::of_key(m)));
        }
        self.picker = Some(picker);
        self.search.update(cx, |field, cx| {
            field.set_value("", w, cx);
            field.focus(w, cx);
        });
        if capture {
            self.start_recording(w, cx);
        }
    }

    fn start_recording(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = self.picker.as_mut() {
            if let Some(reader) = self.live.as_ref().and_then(|l| l.reader.as_ref()) {
                reader.engine.routing.suspend_shortcuts(true);
                p.suspension = Some(ShortcutSuspension(reader.engine.clone()));
            }
            p.recording = true;
            w.focus(&self.focus, cx);
        }
    }

    pub(super) fn editor_field(initial: impl ToString, w: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        let field = cx.new(|cx| InputState::new(w, cx).default_value(initial.to_string()));
        cx.subscribe(&field, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        field
    }

    pub(super) fn read_dpi(field: &Entity<InputState>, cx: &App) -> Option<u16> {
        field.read(cx).value().trim().replace([' ', '\u{a0}', '\u{202f}'], "").parse().ok()
    }

    pub(super) fn open_picker(&mut self, kind: Kind, w: &mut Window, cx: &mut Context<Self>) {
        let s = &self.session;
        let mut picker = Picker::new(kind);
        let current = if let Some(edit) = self.shortcut_edit() {
            edit.action.as_ref()
        } else {
            if !self.can_inspect() {
                return;
            }
            picker.offboard = self.offboard_key();
            if s.native { None } else { self.inspected_binding(s.layer).map(|(_, a)| a) }
        };
        if let Some(a) = current
            && self::kind(Some(a)) == kind
        {
            if let Binding::Layer { mode: LayerMode::Hold, .. } = a
                && self.shortcut_edit().is_some_and(|e| !e.hold())
            {
                picker.layer_mode = LayerMode::Toggle;
            } else {
                if let Binding::Layer { mode, .. } = a {
                    picker.layer_mode = *mode;
                }
                picker.choice = Some(a.clone());
            }
        }
        if kind == Kind::Script {
            self.open_snippet(&mut picker, w, cx);
        } else if kind == Kind::Text {
            let initial = match &picker.choice {
                Some(Binding::Text { text }) => text.clone(),
                _ => String::new(),
            };
            let field =
                cx.new(|cx| TextareaState::new(w, cx).rows(4).placeholder("Texte à saisir…").default_value(initial));
            cx.subscribe(&field, |_, _, _: &InputEvent, cx| cx.notify()).detach();
            field.update(cx, |field, cx| field.focus(w, cx));
            picker.text = Some(field);
        } else if matches!(kind, Kind::Keys | Kind::Profile) {
            if kind == Kind::Keys
                && let Some(Binding::Keys { keys }) = &picker.choice
            {
                picker.key = keys.last().copied();
                picker.modifiers = MODS.map(|m| keys.contains(&m));
            }
            self.search.update(cx, |field, cx| {
                field.set_value("", w, cx);
                field.focus(w, cx);
            });
        } else {
            w.focus(&self.focus, cx);
        }
        if self.shortcuts.is_none() && s.native && kind == Kind::Other && s.unit().kind == Device::Keyboard {
            self.load_stored(&mut picker, s.unit(), cx);
        } else if kind == Kind::Device {
            if let Some(Binding::Device { device, .. }) = &picker.choice {
                let id = device.clone();
                self.set_target(&mut picker, id, w, cx);
            } else {
                self.search.update(cx, |field, cx| {
                    field.set_value("", w, cx);
                    field.focus(w, cx);
                });
            }
        }
        self.popup = None;
        self.picker = Some(picker);
    }
    fn load_stored(&self, picker: &mut Picker, unit: &model::Unit, cx: &mut Context<Self>) {
        if let Some(reader) = self.live.as_ref().and_then(|l| l.reader.clone()) {
            let id = unit.id.clone();
            let address = unit.reading.as_ref().unwrap().address.clone();
            let task = cx.background_spawn(async move { reader.stored_actions(&id.0, &address) });
            // Dropping this picker cancels the waiter, so a late reply cannot reach another unit.
            picker.loading = Some(cx.spawn(async move |view, cx| {
                let result = task.await;
                let _ = view.update(cx, |studio, cx| {
                    if let Some(p) = studio.picker.as_mut() {
                        p.stored = Some(result);
                        cx.notify();
                    }
                });
            }));
        } else if self.live.is_none() {
            picker.stored = Some(Ok(demo::stored_actions()));
        } else {
            picker.stored = Some(Err("Clavier indisponible.".into()));
        }
    }
    pub fn open_keys(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.open_picker(Kind::Keys, w, cx);
    }
    pub fn close_picker(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.picker = None;
        w.focus(&self.focus, cx);
        cx.notify();
    }
    pub fn recording(&self) -> bool {
        self.picker.as_ref().is_some_and(|p| p.recording)
    }
    pub fn capture(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Context<Self>) {
        let Some((key, modifiers)) = captured_key(k, current_mac_key()) else {
            if let Some(p) = &mut self.picker {
                p.unsupported = true;
            }
            return;
        };
        let bare = self.shortcut_edit().is_some_and(|e| !e.hold());
        if let Some(p) = &mut self.picker {
            p.modifiers = if p.trigger && bare { [false; 4] } else { modifiers };
            p.key = Some(key);
            p.recording = false;
            p.suspension = None;
            w.focus(&self.focus, cx);
        }
    }
    fn profile_targets(&self, query: &str) -> Vec<Binding> {
        let s = &self.session;
        let current = self
            .shortcuts
            .is_none()
            .then(|| self.live.as_ref().map_or_else(|| s.profile().name.as_str(), |live| live.docs.id(s.profile)));
        use navigation::searchable;
        let query = searchable(query.trim());
        let mut targets: Vec<_> = s
            .saved_profiles
            .iter()
            .filter(|(id, name)| {
                Some(id.as_str()) != current && (searchable(name).contains(&query) || searchable(id).contains(&query))
            })
            .collect();
        targets.sort_by_cached_key(|(_, name)| searchable(name));
        targets.into_iter().map(|(id, _)| Binding::Profile { profile: id.clone() }).collect()
    }
    fn assignment(&self, p: &Picker, cx: &App) -> Option<Binding> {
        match p.kind {
            Kind::Script => {
                let code = p.script.as_ref()?.field.read(cx).value().to_string();
                (!code.trim().is_empty()).then_some(Binding::Script { code })
            }
            Kind::Text => {
                let text = p.text.as_ref()?.read(cx).value().to_string();
                (!text.is_empty()).then_some(Binding::Text { text })
            }
            Kind::Profile => {
                p.choice.clone().filter(|a| self.profile_targets(&self.search.read(cx).value()).contains(a))
            }
            Kind::Device => self.device_assignment(p, cx),
            _ => p.binding(),
        }
    }
    pub(super) fn move_profile_target(&mut self, down: bool, cx: &App) {
        let options = self.profile_targets(&self.search.read(cx).value());
        let n = options.len();
        if n == 0 {
            return;
        }
        let p = self.picker.as_mut().unwrap();
        let next = match options.iter().position(|a| Some(a) == p.choice.as_ref()) {
            Some(i) if down => (i + 1) % n,
            Some(i) => (i + n - 1) % n,
            None if down => 0,
            None => n - 1,
        };
        p.choice = Some(options[next].clone());
        p.scroll.scroll_to_item(next);
    }
    pub fn accept_first(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.picker.as_ref().is_some_and(|p| p.kind == Kind::Other && p.clutch.is_some()) {
            self.apply(w, cx);
            return;
        }
        if self.picker.as_ref().is_some_and(|p| p.kind == Kind::Device) {
            self.accept_device(w, cx);
            return;
        }
        let query = self.search.read(cx).value();
        if self.picker.as_ref().is_some_and(|p| p.kind == Kind::Profile) {
            let targets = self.profile_targets(&query);
            let p = self.picker.as_mut().unwrap();
            let index = targets.iter().position(|a| Some(a) == p.choice.as_ref()).unwrap_or(0);
            if let Some(target) = targets.get(index) {
                p.choice = Some(target.clone());
                p.scroll.scroll_to_item(index);
                w.focus(&self.focus, cx);
                cx.notify();
            }
            return;
        }
        if let Some(p) = &mut self.picker
            && p.kind == Kind::Keys
            && !query.trim().is_empty()
            && let Some(key) = matching_keys(&query).first()
        {
            p.key = Some(*key);
            w.focus(&self.focus, cx);
            cx.notify();
        }
    }
    pub fn apply(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &self.picker else { return };
        if p.recording {
            return;
        }
        if p.trigger {
            let Some(key) = p.key else { return };
            let mut mods = neuron_core::Modifiers::NONE;
            for (m, on) in MODS.into_iter().zip(p.modifiers) {
                if on {
                    mods = mods | neuron_core::Modifiers::of_key(m);
                }
            }
            self.change_shortcut(|e| {
                let mods = if e.hold() {
                    mods.without(neuron_core::Modifiers::of_key(key))
                } else {
                    neuron_core::Modifiers::NONE
                };
                e.combo = Some((key, mods));
            });
            self.close_picker(w, cx);
            return;
        }
        if self.shortcuts.is_none() && self.session.native {
            if let Ok(Some(value)) = self.native_value(p, cx) {
                self.session.stage(value);
                self.close_picker(w, cx);
            }
            return;
        }
        let binding = match p.kind {
            Kind::Off => Some(Binding::Disabled),
            Kind::Inherit => None,
            Kind::Combine if self.can_combine() => Some(Binding::CombineDirections),
            Kind::Combine => return,
            _ => {
                let Some(b) = self.assignment(p, cx) else { return };
                Some(b)
            }
        };
        if self.shortcuts.is_none() && !self.can_inspect() {
            return;
        }
        if let Some(Binding::Script { code }) = &binding
            && let Err(error) = neuron_script::check_snippet(code)
        {
            if let Some(script) = self.picker.as_mut().and_then(|p| p.script.as_mut()) {
                script.error = Some(error);
                script.field.update(cx, |field, cx| field.focus(w, cx));
                cx.notify();
            }
            return;
        }
        if self.shortcuts.is_some() {
            if let Some(binding) = binding {
                self.set_shortcut_action(binding);
            }
        } else if let Some(signal) = self.inspected_signal() {
            if let Some(live) = &mut self.live {
                live.docs.change(&mut self.session, |s| s.write(signal, binding));
            } else {
                self.session.edit_signal(signal, binding);
            }
            self.reconcile_list_focus();
        }
        self.close_picker(w, cx);
    }
    pub fn pick_control(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if i >= self.session.controls().len() {
            return;
        }
        if self.keyboard_position_hidden(i) {
            self.list = true;
            self.input_scroll.scroll_to_item(i + 1);
        }
        self.key_focus = if self.page == Page::Test && self.session.unit().kind.standard_keyboard() {
            ControlFocus::Physical
        } else {
            ControlFocus::None
        };
        self.session.select(i);
        if self.page == Page::Configure {
            self.open_inspector(None, w, cx);
            self.remember_via_control();
        }
    }
    // The picker keeps its source even when the user changes a command's destination.
    pub(super) fn offboard_key(&self) -> Option<Key> {
        if let Some(p) = &self.picker {
            return p.offboard;
        }
        match self.key_focus {
            ControlFocus::Offboard(key)
                if self.list && (self.popup.is_some() || self.session.offboard_keys().contains(&key)) =>
            {
                Some(key)
            }
            _ => None,
        }
    }
    pub(super) fn can_inspect(&self) -> bool {
        let s = &self.session;
        match self.offboard_key() {
            Some(key) => s.offboard_keys().contains(&key),
            None => s.can_edit() || s.native_editable(),
        }
    }
    fn can_combine(&self) -> bool {
        self.shortcuts.is_none()
            && !self.session.native
            && self.session.layer > 0
            && matches!(self.inspected_signal(), Some(Signal::StickDiagonal(_)))
    }

    fn inspected_signal(&self) -> Option<Signal> {
        self.offboard_key().map(Signal::Key).or_else(|| self.session.signal(self.session.selected))
    }
    fn inspected_binding(&self, layer: usize) -> Option<(usize, &Binding)> {
        let s = &self.session;
        match self.offboard_key() {
            Some(k) => s.profile().lookup(layer, &s.unit().id, &Signal::Key(k).into()),
            None => s.resolve(s.selected, layer),
        }
    }
    pub(super) fn open_inspector(&mut self, key: Option<Key>, w: &mut Window, cx: &mut Context<Self>) {
        self.popup = Some(w.mouse_position());
        self.key_focus = key.map_or(ControlFocus::None, ControlFocus::Offboard);
        self.hovered = None;
        self.focus_actions(w, cx);
    }

    fn focus_actions(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.key_points = None;
        self.action_cursor = None;
        if self.can_inspect() {
            self.action_search.update(cx, |field, cx| {
                field.set_value("", w, cx);
                field.focus(w, cx);
            });
        } else {
            w.focus(&self.focus, cx);
        }
    }

    fn razer_layer_rows(&self, cx: &Context<Self>) -> Option<Div> {
        let s = &self.session;
        let t = self.theme;
        let assignments = s.razer_layer_assignments()?;
        let pending = self.inventory_pending();
        let mut rows = col().gap(px(2.)).child(text(s.native_name(), 12., t.sub).mx(px(7.)).truncate());
        for (layer, (label, modified)) in assignments.into_iter().enumerate() {
            let name = s.layer_name(layer).to_owned();
            let selected = layer == s.active_layer();
            let status = if modified { " · Brouillon" } else { "" };
            let description = format!("{name} · {label}{status}");
            let hint = if pending {
                "Ferme ce panneau pour actualiser les appareils.".to_owned()
            } else {
                description.clone()
            };
            let target = s.target()?;
            let control = s.control().id.clone();
            rows = rows.child(
                button(("razer-layer", layer), description, cx, move |studio, w, cx| {
                    let s = &studio.session;
                    if studio.popup.is_some()
                        && !studio.inventory_pending()
                        && !studio.is_saving()
                        && s.target().as_ref() == Some(&target)
                        && s.razer_layer_assignments().is_some()
                        && s.control().id == control
                        && s.active_layer() != layer
                    {
                        studio.session.preview_layer(layer);
                        let reference = studio.previous_layer_points();
                        studio.focus_actions(w, cx);
                        studio.key_points = reference;
                    }
                })
                .aria_selected(selected)
                .px(px(7.))
                .h(px(28.))
                .gap(px(5.))
                .when(selected, |d| d.bg(rgb(t.tint)))
                .when_else(selected || pending, |d| d.cursor_default(), |d| d.hover(move |d| d.bg(rgb(t.hover))))
                .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                .child(text(name, 12., if selected { t.accent } else { t.sub }).w(px(76.)).flex_shrink_0())
                .child(bold(label, 13., t.text).flex_1().min_w_0().truncate())
                .when(modified, |d| d.child(dot(t.accent).flex_shrink_0()))
                .when(selected, |d| d.child(icon("check", 13., t.accent))),
            );
        }
        Some(rows.children(self.key_points_panel(cx)))
    }

    fn inspector_summary(&self, resolved: Option<(usize, &Binding)>, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let s = &self.session;
        let summary = col().mb(px(5.)).rounded(px(9.)).bg(rgb(t.bg));
        if let Some(rows) = self.razer_layer_rows(cx) {
            return summary.p(px(5.)).child(rows);
        }
        let scope = if s.native {
            if s.native_profiles().is_some() {
                format!("{} · {}", s.native_name(), s.layer_name(s.active_layer()))
            } else {
                s.native_name()
            }
        } else if let Some(p) = s.profiles.get(s.profile) {
            format!("{} · {}", p.name, p.layers[s.layer].name)
        } else {
            "Neuron".into()
        };
        let shown = if let Some(k) = self.offboard_key() {
            resolved.map_or_else(|| model::key_label(k), |(_, a)| s.action_label(a))
        } else if s.native {
            s.native_detail(s.selected)
        } else if s.signal(s.selected).is_none() {
            "Géré par l’appareil".into()
        } else {
            s.visible_label(s.selected)
        };
        let mut heading = row().gap(px(6.)).child(text(scope, 12., t.dim).flex_1().min_w_0().truncate());
        if let Some(library) = self.inspected_key_layers() {
            heading = heading.child(
                button("key-layers", "Voir cette touche sur toutes les couches", cx, move |studio, w, cx| {
                    studio.open_library(library, w, cx)
                })
                .h(px(24.))
                .px(px(5.))
                .gap(px(3.))
                .hover(move |d| d.bg(rgb(t.hover)))
                .tooltip(|w, cx| Tooltip::new("Voir cette touche sur toutes les couches   ⇧⌘L").build(w, cx))
                .child(bold("Toutes les couches", 12., t.sub))
                .child(icon("chevron-right", 13., t.dim)),
            );
        }
        let mut summary = summary.p(px(11.)).gap(px(4.)).child(heading).child(bold(shown, 16., t.text).truncate());
        if let Some(key) = self.shared_via_key() {
            let note = format!("Affectation partagée · {} positions VIA", s.via_sources(key).len());
            summary = summary.child(
                button("via-sources", note.clone(), cx, move |studio, w, cx| {
                    studio.open_library(Library::ViaSources(key), w, cx)
                })
                .h(px(26.))
                .gap(px(4.))
                .hover(move |d| d.bg(rgb(t.hover)))
                .tooltip(|w, cx| Tooltip::new("Voir les touches qui envoient le même signal").build(w, cx))
                .child(bold(note, 12., t.green))
                .child(icon("chevron-right", 13., t.green)),
            );
        }
        summary.when(!s.native, |d| {
            d.when_some(resolved.filter(|(l, _)| *l != s.layer), |d, (l, _)| {
                d.child(text(format!("Hérité de {}", s.neuron_layers()[l].name), 12., t.dim).truncate())
            })
        })
    }

    pub fn inspector(&self, pos: Point<Pixels>, w: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let t = self.theme;
        let s = &self.session;
        let c = s.control();
        let size = w.viewport_size();
        let (width, height) = (f32::from(size.width), f32::from(size.height));
        let x = f32::from(pos.x);
        // Open beside the callout, keeping its action and label visible.
        let margin =
            if self.session.unit().kind.is_mouse() && (x - NAV < 235. || width - x < 235.) { 110. } else { 40. };
        let x = if self.list {
            width - SIDE - 28.
        } else if x > (width + NAV) / 2. {
            x - SIDE - margin
        } else {
            x + margin
        };
        let space = if s.native { 450. } else { 550. };
        let top = (f32::from(pos.y) - 180.).clamp(BAR + 80., (height - space).max(BAR + 80.));
        let title = if let Some(key) = self.offboard_key() {
            format!("{} · Hors schéma", model::key_label(key))
        } else if let Some(key) = self.shared_via_key()
            && let Some(index) = s.via_source_index(key)
        {
            let (layer, pos) = s.via_sources(key)[index];
            let name = standard_keyboard::via::POSITIONS[pos];
            let source = standard_keyboard::via::physical(name);
            format!("{source} → {} · VIA {layer}", model::key_label(key))
        } else if s.unit().kind == Device::Keyboard && s.native {
            format!("Touche {}", c.position + 1)
        } else {
            self.keyboard_guide_name(c).unwrap_or_else(|| c.name.clone())
        };
        let mut pane = col()
            .id("inspector")
            .absolute()
            .occlude()
            .left(px(x.clamp(NAV + 8., width - SIDE - 8.)))
            .top(px(top))
            .w(px(SIDE))
            .max_h(px(height - top - 12.))
            .overflow_y_scroll()
            .bg(rgb(t.panel))
            .rounded(px(14.))
            .border_1()
            .border_color(rgb(t.stroke))
            .shadow_xl()
            .p(px(12.))
            .gap(px(1.))
            .on_mouse_down_out(cx.listener(|s, _, w, cx| s.close_inspector(w, cx)))
            .child(row().pl(px(6.)).child(bold(title, 15., t.text).truncate()).child(gap()).child(tool(
                "x",
                "Fermer",
                t,
                cx,
                Self::close_inspector,
            )));
        let resolved = self.inspected_binding(s.layer);
        pane = pane.child(self.inspector_summary(resolved, cx));
        if !s.native && matches!(s.signal(s.selected), Some(Signal::StickDiagonal(_))) {
            let hint = if s.stick_cardinal_only() {
                s.inactive_diagonals()
            } else if matches!(resolved, Some((_, Binding::CombineDirections))) {
                "Les deux directions utilisent les actions de cette couche."
            } else if resolved.is_some() {
                "Cette action remplace les deux directions."
            } else {
                "Par défaut, les deux directions sont actives ensemble. Choisis une action pour les remplacer."
            };
            pane = pane.child(text(hint, 12., t.sub).p(px(6.)).line_height(px(17.)));
        }
        if !self.can_inspect() {
            return self.live_inspector(pane, cx);
        }
        let active = (!s.native).then(|| kind(resolved.filter(|(l, _)| *l == s.layer).map(|(_, a)| a)));
        self.action_menu(pane, active, cx)
    }

    pub(super) fn keys_panel(&self, p: &Picker, cx: &Context<Self>) -> Div {
        let t = self.theme;
        if p.recording {
            return col()
                .h(px(175.))
                .items_center()
                .justify_center()
                .gap(px(14.))
                .child(icon("keyboard", 35., t.accent))
                .child(bold("Appuie sur une touche ou une combinaison", 16., t.text))
                .child(text(
                    if p.unsupported {
                        "Touche non reconnue. Réessaie ou appuie sur Échap."
                    } else {
                        "Échap pour annuler · Raccourcis système réservés"
                    },
                    13.,
                    t.sub,
                ));
        }
        let query = self.search.read(cx).value();
        let mut mods = row().gap(px(7.)).child(text("Modificateurs", 13., t.sub)).child(gap());
        for (i, key) in MODS.into_iter().enumerate() {
            let on = p.modifiers[i];
            mods = mods.child(
                button(("mod", i), key.to_string(), cx, move |s, _, _| {
                    let mods = &mut s.picker.as_mut().unwrap().modifiers;
                    mods[i] = !mods[i];
                })
                .w(px(42.))
                .h(px(32.))
                .bg(rgb(if on { t.tint } else { t.raised }))
                .hover(move |d| d.bg(rgb(t.hover)))
                .child(bold(model::key_label(key), 16., if on { t.accent } else { t.text })),
            );
        }
        let keys = matching_keys(&query);
        let mut grid = col().id(format!("key-list-{query}")).overflow_y_scroll().h(px(210.)).gap(px(6.));
        if keys.is_empty() {
            grid = grid.child(text("Aucune touche trouvée", 14., t.dim));
        }
        for group in keys.chunks(5) {
            let mut r = row().gap(px(7.)).flex_shrink_0();
            for &key in group {
                let on = p.key == Some(key);
                r = r.child(
                    button(("choice", key.usage() as usize), key.to_string(), cx, move |s, _, _| {
                        s.picker.as_mut().unwrap().key = Some(key)
                    })
                    .w(px(84.))
                    .h(px(36.))
                    .border_1()
                    .border_color(rgb(if on { t.accent } else { t.stroke }))
                    .bg(rgb(if on { t.tint } else { t.raised }))
                    .hover(move |d| d.border_color(rgb(t.accent)))
                    .child(bold(model::key_label(key), 12., if on { t.accent } else { t.text }).truncate()),
                );
            }
            grid = grid.child(r);
        }
        col()
            .gap(px(14.))
            .child(Input::new(&self.search).aria_label("Rechercher une touche"))
            .when(!p.trigger || self.shortcut_edit().is_some_and(|e| e.hold()), |d| d.child(mods))
            .child(grid)
    }

    pub fn dialog(&self, p: &Picker, cx: &Context<Self>) -> Div {
        let shortcut = self.shortcut_edit();
        if shortcut.is_none() && self.session.native {
            return self.device_dialog(p, cx);
        }
        let s = &self.session;
        let t = self.theme;
        let title = match p.kind {
            Kind::Device => "Commander un appareil",
            Kind::Text => "Saisir du texte",
            Kind::Script => "Associer un script",
            Kind::Profile => "Changer de profil Neuron",
            Kind::Keys if p.trigger => "Touche de déclenchement",
            Kind::Keys => "Raccourci clavier",
            Kind::Mouse => "Boutons et défilement",
            Kind::Media => "Commandes multimédias",
            Kind::Layer => "Changer de couche",
            Kind::Off => "Désactiver cette entrée ?",
            Kind::Combine => "Combiner les deux directions ?",
            Kind::Inherit if s.layer > 0 => "Hériter de la couche précédente ?",
            Kind::Inherit if matches!(s.signal(s.selected), Some(Signal::StickDiagonal(_))) => {
                "Combiner les deux directions ?"
            }
            Kind::Inherit => "Rétablir l’action d’origine ?",
            Kind::Other => unreachable!(),
        };
        let mut panel = col()
            .w(px(if p.kind == Kind::Script { 600. } else { 500. }))
            .bg(rgb(t.panel))
            .rounded(px(16.))
            .border_1()
            .border_color(rgb(t.stroke))
            .p(px(24.))
            .gap(px(18.))
            .occlude()
            .child(row().child(bold(title, 18., t.text)).child(gap()).child(tool(
                "x",
                "Fermer",
                t,
                cx,
                Self::close_picker,
            )))
            .child(text(
                if let Some(edit) = shortcut {
                    format!("Raccourcis   /   {}", edit.combination())
                } else {
                    let name = p.offboard.map_or_else(|| s.control().name.clone(), model::key_label);
                    format!("{}   /   {}   /   {}", s.unit().name, s.profile().layers[s.layer].name, name)
                },
                13.,
                t.sub,
            ));
        if shortcut.is_none() && self.inspected_signal() == Some(Signal::Button(1)) {
            panel = panel.child(text(
                if self.live.is_some() {
                    "Clic principal · Vérifie que tu gardes un moyen de cliquer avant de recharger ce profil."
                } else {
                    "Clic principal · Ce changement reste limité à la simulation."
                },
                13.,
                t.accent,
            ));
        }
        if p.kind == Kind::Keys {
            panel = panel.child(self.keys_panel(p, cx));
        } else if p.kind == Kind::Device {
            panel = panel.child(self.command_panel(p, cx));
        } else if let Some(script) = &p.script {
            panel = panel.child(self.snippet_panel(script, cx));
        } else if let Some(field) = &p.text {
            panel = panel.child(Textarea::new(field).aria_label("Texte à saisir")).child(text(
                "Entrée pour aller à la ligne · ⌘Entrée pour valider",
                13.,
                t.sub,
            ));
        } else {
            if p.kind == Kind::Profile {
                panel = panel.child(Input::new(&self.search).aria_label("Rechercher un profil Neuron"));
                if let Some(Binding::Profile { profile }) = &p.choice
                    && !s.saved_profiles.contains_key(profile)
                {
                    panel = panel.child(text("Le profil ciblé est introuvable. Choisis un autre profil.", 13., t.sub));
                }
            }
            if p.kind == Kind::Layer && (shortcut.is_some() || s.layer_count() > 1) {
                let mut modes = segments(t);
                for (i, (mode, label)) in [
                    (LayerMode::MoveTo, "Aller à"),
                    (LayerMode::Hold, "Maintenir"),
                    (LayerMode::Toggle, "Basculer"),
                    (LayerMode::OneShot, "Une fois"),
                ]
                .into_iter()
                .enumerate()
                {
                    if mode == LayerMode::Hold && shortcut.is_some_and(|e| !e.hold()) {
                        continue;
                    }
                    let on = mode == p.layer_mode;
                    modes = modes.child(
                        segment(t, on, ("mode", i), label, cx, move |studio, _, _| {
                            let picker = studio.picker.as_mut().unwrap();
                            picker.layer_mode = mode;
                            if let Some(Binding::Layer { mode: m, layer }) = &mut picker.choice {
                                *m = mode;
                                if studio.shortcuts.is_some()
                                    || (mode != LayerMode::MoveTo && layer == &studio.session.profile().layers[0].id)
                                {
                                    picker.choice = None;
                                }
                            }
                        })
                        .flex_1()
                        .h(px(32.))
                        .child(bold(label, 12., t.segment_ink(on))),
                    );
                }
                panel = panel.child(modes).child(text(
                    match p.layer_mode {
                        LayerMode::Hold => "Activer tant que le bouton reste enfoncé.",
                        LayerMode::Toggle => "Activer ou désactiver à chaque pression.",
                        LayerMode::OneShot => "Activer pour la prochaine pression uniquement.",
                        LayerMode::MoveTo => "Quitter les autres couches et passer à la couche choisie.",
                    },
                    13.,
                    t.sub,
                ));
            }
            let options: Vec<_> = match p.kind {
                Kind::Profile => self.profile_targets(&self.search.read(cx).value()),
                Kind::Mouse => (1..=5)
                    .map(|button| Binding::Button { button })
                    .chain(neuron_core::Cardinal::ALL.map(|direction| Binding::Scroll { direction }))
                    .collect(),
                Kind::Media => [
                    MediaKey::PlayPause,
                    MediaKey::PreviousTrack,
                    MediaKey::NextTrack,
                    MediaKey::Mute,
                    MediaKey::VolumeDown,
                    MediaKey::VolumeUp,
                    MediaKey::BrightnessDown,
                    MediaKey::BrightnessUp,
                ]
                .into_iter()
                .map(|media| Binding::Media { media })
                .collect(),
                Kind::Layer if shortcut.is_some() => self
                    .shortcut_layers(shortcut.unwrap().profiles.as_deref(), p.layer_mode)
                    .into_iter()
                    .map(|l| Binding::layer(p.layer_mode, &l.id.0))
                    .collect(),
                Kind::Layer => s
                    .profile()
                    .layers
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| if p.layer_mode == LayerMode::MoveTo { *i != s.layer } else { *i != 0 })
                    .map(|(_, l)| Binding::layer(p.layer_mode, &l.id.0))
                    .collect(),
                _ => vec![],
            };
            if p.kind == Kind::Layer && options.is_empty() {
                panel = panel.child(text("Ajoute une couche au profil pour pouvoir la cibler.", 13., t.sub));
                if self.live.is_some() && shortcut.is_none() {
                    panel = panel.child(
                        button("new-target-layer", "Nouvelle couche", cx, |studio, w, cx| {
                            studio.open_op(editor::Op::AddLayer, w, cx)
                        })
                        .h(px(36.))
                        .bg(rgb(t.raised))
                        .child(icon("plus", 15., t.sub))
                        .child(bold("Nouvelle couche", 13., t.text)),
                    );
                }
            }
            if p.kind == Kind::Profile && options.is_empty() {
                let message = if self.profile_targets("").is_empty() {
                    "Enregistre un autre profil Neuron pour pouvoir le choisir ici."
                } else {
                    "Aucun profil trouvé."
                };
                panel = panel.child(text(message, 13., t.sub));
            }
            let mut counts = std::collections::BTreeMap::new();
            if p.kind == Kind::Profile {
                for name in s.saved_profiles.values() {
                    *counts.entry(name).or_insert(0) += 1;
                }
            }
            let mut list = col()
                .id("target-actions")
                .track_scroll(&p.scroll)
                .max_h(px(if p.kind == Kind::Layer { 185. } else { 274. }))
                .overflow_y_scroll()
                .gap(px(4.));
            for (i, option) in options.into_iter().enumerate() {
                let name = match &option {
                    Binding::Profile { profile } => {
                        let name = &s.saved_profiles[profile];
                        if counts[name] > 1 { format!("{name} · {profile}") } else { name.clone() }
                    }
                    _ => shortcut.map_or_else(
                        || s.action_label(&option),
                        |e| self.shortcut_label(&option, e.profiles.as_deref()),
                    ),
                };
                let on = p.choice.as_ref() == Some(&option);
                list = list.child(
                    button(("action", i), name.clone(), cx, move |s, w, cx| {
                        s.picker.as_mut().unwrap().choice = Some(option.clone());
                        w.focus(&s.focus, cx);
                    })
                    .aria_selected(on)
                    .h(px(36.))
                    .px(px(12.))
                    .bg(rgb(if on { t.tint } else { t.raised }))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .child(bold(name, 13., if on { t.accent } else { t.text }).truncate())
                    .child(gap())
                    .when(on, |d| d.child(icon("check", 16., t.accent))),
                );
            }
            panel = panel.child(list);
        }
        let result = match p.kind {
            Kind::Off => Some("Désactivé".into()),
            Kind::Combine => self.can_combine().then(|| s.default_label(s.selected, s.layer)),
            Kind::Inherit if p.offboard.is_some() => Some(
                s.layer
                    .checked_sub(1)
                    .and_then(|l| self.inspected_binding(l))
                    .map_or_else(|| model::key_label(p.offboard.unwrap()), |(_, a)| s.action_label(a)),
            ),
            Kind::Inherit => Some(s.inherited_label(s.selected)),
            _ => self.assignment(p, cx).map(|b| {
                shortcut.map_or_else(|| s.action_label(&b), |e| self.shortcut_label(&b, e.profiles.as_deref()))
            }),
        };
        let enabled = result.is_some() && !p.recording;
        let apply_label = if self.live.is_some() && shortcut.is_none() { "Modifier le brouillon" } else { "Appliquer" };
        panel = panel.child(line(t)).child(
            row()
                .gap(px(10.))
                .child(
                    bold(
                        if p.recording {
                            "…".into()
                        } else if matches!(p.kind, Kind::Text | Kind::Script) {
                            result.unwrap_or_default()
                        } else {
                            result.unwrap_or_else(|| "Aucune sélection".into())
                        },
                        14.,
                        t.accent,
                    )
                    .truncate(),
                )
                .child(gap())
                .child(
                    button("cancel", "Annuler", cx, Self::close_picker)
                        .h(px(36.))
                        .px(px(12.))
                        .hover(move |d| d.bg(rgb(t.hover)))
                        .child(bold("Annuler", 13., t.sub)),
                )
                .child(
                    button("apply", apply_label, cx, |s, w, cx| s.apply(w, cx))
                        .h(px(36.))
                        .px(px(16.))
                        .bg(rgb(t.text))
                        .when(!enabled, |d| d.opacity(0.35).cursor_default())
                        .when(enabled, |d| d.hover(|d| d.opacity(0.85)))
                        .child(bold(apply_label, 13., t.bg)),
                ),
        );
        row()
            .absolute()
            .size_full()
            .justify_center()
            .child(
                div()
                    .id("shade")
                    .absolute()
                    .size_full()
                    .occlude()
                    .bg(rgba(0x040608a8))
                    .on_click(cx.listener(|s, _, w, cx| s.close_picker(w, cx))),
            )
            .child(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::{Key, Keystroke, captured_key};

    #[test]
    fn capture_uses_the_same_positions_as_the_router_even_for_shifted_symbols() {
        let azerty = Keystroke::parse("cmd-a").unwrap();
        assert_eq!(captured_key(&azerty, Some((0x0c, false))), Some((Key::Q, [false, false, false, true])));
        let symbol = Keystroke::parse("alt-@").unwrap();
        assert_eq!(captured_key(&symbol, Some((0x13, true))), Some((Key(0x1f), [false, true, true, false])));
    }
}
