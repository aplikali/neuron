//! Keep daily switches one click away, regardless of library size.
use super::*;
use gpui_kit::component::input::Input;
use standard_keyboard::via;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Library {
    Devices,
    Keys,
    ViaKeys,
    ViaSources(Key),
    ViaLayers(usize),
    NativeProfiles,
    NativeLayers,
    KeyLayers(usize),
    DeviceSettings,
    Profiles,
    Layers,
}
use Library::*;

pub struct Switcher {
    library: Library,
    cursor: Option<usize>,
    area: naga::Area,
    scroll: ScrollHandle,
}

impl Switcher {
    fn position(&self, s: &Session, query: &str) -> usize {
        // Keep the list in its natural order. Return alone confirms the current item.
        self.cursor.unwrap_or_else(|| {
            if self.area == naga::Area::All && query.trim().is_empty() { self.library.active(s) } else { 0 }
        })
    }
    pub fn reset(&mut self, s: &Session, query: &str) {
        self.cursor = None;
        self.scroll.scroll_to_item(self.position(s, query));
    }
}

impl Library {
    fn show_search(self, s: &Session) -> bool {
        self != DeviceSettings || self.count(s) > 7
    }
    fn count(self, s: &Session) -> usize {
        match self {
            ViaKeys => {
                if s.via_code(0).is_some() {
                    via::POSITIONS.len()
                } else {
                    0
                }
            }
            ViaSources(key) => s.via_sources(key).len(),
            Keys => s.controls().len(),
            Devices => s.units.len(),
            DeviceSettings => {
                s.unit().reading.as_ref().filter(|r| r.active_name().is_some()).map_or(0, |r| r.choices().len())
            }
            NativeProfiles => s.native_profiles().map_or(0, |p| p.slots.len()),
            Profiles => s.profiles.len(),
            Layers => s.neuron_layers().len(),
            ViaLayers(_) => s.via_preview().map_or(0, |p| p.names.len()),
            NativeLayers if let Some(p) = s.via_preview() => p.names.len(),
            NativeLayers | KeyLayers(_) => s.native_layers().len(),
        }
    }
    fn active(self, s: &Session) -> usize {
        match self {
            ViaKeys => s.via_preview().and_then(|p| p.selected).unwrap_or_default(),
            ViaSources(key) => s.via_source_index(key).unwrap_or_default(),
            Keys => s.selected,
            Devices => s.slot,
            DeviceSettings => {
                let r = s.unit().reading.as_ref().unwrap();
                r.choices().iter().position(|(n, _)| Some(*n) == r.active).unwrap_or_default()
            }
            NativeProfiles => s.native_profiles().unwrap().selected,
            Profiles => s.profile,
            Layers => s.layer,
            ViaLayers(_) => s.via_preview().map_or(0, |p| p.layer),
            NativeLayers if let Some(p) = s.via_preview() => p.layer,
            NativeLayers | KeyLayers(_) => s.unit().native_layer,
        }
    }
    fn item(self, s: &Session, i: usize) -> (&str, &'static str) {
        match self {
            ViaKeys => (via::POSITIONS[i], "keyboard"),
            ViaSources(key) => (via::POSITIONS[s.via_sources(key)[i].1], "keyboard"),
            Keys => (&s.controls()[i].name, "keyboard"),
            Devices => (
                &s.units[i].name,
                match s.units[i].kind {
                    Device::Mouse | Device::Naga => "mouse",
                    _ => "keyboard",
                },
            ),
            DeviceSettings => (s.unit().reading.as_ref().unwrap().choices()[i].1, "cpu"),
            NativeProfiles => (&s.native_profiles().unwrap().slots[i].name, "cpu"),
            Profiles => (&s.profiles[i].name, profile_icon(&s.profiles[i].name)),
            Layers => (&s.neuron_layers()[i].name, "layers"),
            ViaLayers(_) => (&s.via_preview().unwrap().names[i], "cpu"),
            NativeLayers if let Some(p) = s.via_preview() => (&p.names[i], "cpu"),
            NativeLayers | KeyLayers(_) => (&s.native_layers()[i].0, "cpu"),
        }
    }
    pub(super) fn results(self, s: &Session, query: &str) -> Vec<usize> {
        let query = searchable(query);
        let items = 0..self.count(s);
        if query.trim().is_empty() {
            return items.collect();
        }
        if self == ViaKeys {
            return s.via_results(&query);
        }
        if let ViaSources(key) = self {
            let sources = s.via_sources(key);
            return items.filter(|&i| s.via_source_matches(sources[i].0, sources[i].1, &query)).collect();
        }
        let mut words = Vec::new();
        let mut drafts_only = false;
        let mut active_only = false;
        let mut last_read_only = false;
        let mut target_number = None;
        // Match metadata against the row itself. "Désactivé" contains
        // "active" after accent folding and F12 contains the digit 2.
        let mut tokens = query.split_whitespace().peekable();
        while let Some(word) = tokens.next() {
            match (self, word) {
                (Keys | KeyLayers(_) | NativeProfiles, "brouillon") => drafts_only = true,
                (KeyLayers(_), "active") | (NativeProfiles, "actif") => active_only = true,
                (NativeProfiles, "derniere") if tokens.peek() == Some(&"lecture") => {
                    tokens.next();
                    last_read_only = true;
                }
                (KeyLayers(_) | ViaLayers(_), "couche") | (NativeProfiles, "profil")
                    if let Some(n) = tokens.peek().and_then(|n| n.parse::<usize>().ok()) =>
                {
                    tokens.next();
                    if target_number.replace(n).is_some_and(|previous| previous != n) {
                        return Vec::new();
                    }
                }
                _ => words.push(word),
            }
        }
        // A bare number selects the slot or VIA layer, not a digit in
        // another row's name or assignment. Keep "FPS 3" searchable.
        if matches!(self, NativeProfiles | ViaLayers(_))
            && target_number.is_none()
            && let [word] = words.as_slice()
            && let Ok(n) = word.parse::<usize>()
        {
            target_number = Some(n);
            words.clear();
        }
        if let ViaLayers(pos) = self {
            let Some(preview) = s.via_preview() else { return Vec::new() };
            // VIA uses zero-based layers. Once the row is specified, match
            // the remaining terms against its assignment alone.
            let assignment = words.join(" ");
            return items
                .filter(|&i| {
                    if target_number.is_some_and(|n| n != i) {
                        return false;
                    }
                    let context = if target_number.is_some() { "" } else { &preview.names[i] };
                    preview
                        .code(i, pos)
                        .is_some_and(|code| assignment.is_empty() || s.via_matches(code, context, &assignment))
                })
                .collect();
        }
        let letter = match words.as_slice() {
            [word] if matches!(word.as_bytes(), [b'a'..=b'z']) => Key::from_name(word),
            _ => None,
        };
        if self == Keys && (s.native || s.unit().kind == Device::Naga) {
            // Keep exact assignments ahead of partial matches (F1 before F17),
            // and keep duplicate assignments in physical order.
            let phrase = words.join(" ");
            let mut exact = Vec::new();
            let mut other = Vec::new();
            for i in items {
                if drafts_only && s.native_change(i).is_none() {
                    continue;
                }
                let name = if s.unit().kind == Device::Naga { s.naga_button_name(i) } else { s.list_name(i) };
                let name = searchable(&name);
                let action = searchable(&s.assignment_label(i));
                if name == phrase || action == phrase {
                    exact.push(i);
                } else if match letter {
                    Some(key) if s.native => s.native_has_letter(i, key),
                    _ => words.iter().all(|&word| name.contains(word) || action.contains(word)),
                } {
                    other.push(i);
                }
            }
            exact.extend(other);
            return exact;
        }
        if self == Keys {
            // Enter should select D even when A sends D. Keep the remaining
            // matches, including action names, in physical list order.
            let mut found = Vec::new();
            for (i, control) in s.controls().iter().enumerate() {
                let name = searchable(&control.name);
                let symbol = searchable(&control.native);
                let key = control.id.0.trim_start_matches("key:").replace('_', " ");
                if [name.as_str(), &symbol, &key].contains(&query.trim()) {
                    found.insert(0, i);
                    continue;
                }
                let action = s.visible_binding(i).map_or_else(String::new, |a| searchable(&s.action_label(a)));
                let terms = format!("{name} {symbol} {key} {action}");
                if query.split_whitespace().all(|word| terms.contains(word)) {
                    found.push(i);
                }
            }
            return found;
        }
        items
            .filter(|&i| {
                let (name, _) = self.item(s, i);
                let mut terms = searchable(name);
                if self == NativeProfiles {
                    let n = s.native_profiles().unwrap().slots[i].number;
                    let status = s.razer_slot_status(n);
                    let modified = s.razer_slot_modified(n);
                    if target_number.is_some_and(|number| number != usize::from(n))
                        || active_only && !matches!(status, Some(live::State::Ready))
                        || last_read_only && matches!(status, None | Some(live::State::Ready))
                        || drafts_only && !modified
                    {
                        return false;
                    }
                    terms.push_str(&format!(" profil {}", searchable(razer_status_label(status))));
                    if modified {
                        terms.push_str(" brouillon");
                    }
                    return words.iter().all(|word| terms.contains(word));
                }
                if let KeyLayers(pos) = self {
                    if target_number.is_some_and(|n| n != i + 1) || active_only && !s.defy_layer_active(i) {
                        return false;
                    }
                    let (label, modified) = s.defy_assignment(i, pos);
                    if drafts_only && !modified {
                        return false;
                    }
                    if let Some(key) = letter {
                        return key.name() == Some(terms.as_str()) || s.assignment_has_letter((i, pos), key);
                    }
                    terms.push_str(&format!(" couche {} {}", i + 1, searchable(&label)));
                    // Keep partial status matches while the user is still typing.
                    if modified {
                        terms.push_str(" brouillon");
                    }
                    if s.defy_layer_active(i) {
                        terms.push_str(" active");
                    }
                    return words.iter().all(|word| terms.contains(word));
                }
                if self == Devices {
                    terms.push(' ');
                    terms.push_str(&searchable(manufacturer(s.units[i].kind)));
                    if let Some(r) = &s.units[i].reading {
                        terms.push_str(&searchable(&format!(" {} {}", r.model, r.connection)));
                    }
                }
                query.split_whitespace().all(|word| terms.contains(word))
            })
            .collect()
    }
}

fn razer_status_label(status: Option<&live::State>) -> &'static str {
    match status {
        Some(live::State::Ready) => "Actif",
        Some(_) => "Dernière lecture",
        None => "",
    }
}

fn manufacturer(kind: Device) -> &'static str {
    match kind {
        Device::Mouse | Device::Naga | Device::Tartarus | Device::TartarusV2 | Device::Other => "Razer",
        Device::Keyboard => "Dygma",
        Device::MacKeyboard => "Apple MacBook",
        Device::ExternalKeyboard => "clavier externe keyboard",
    }
}

fn profile_icon(name: &str) -> &'static str {
    match name {
        "Bureau" => "monitor",
        "Gaming" => "gamepad-2",
        "Création" => "pen-tool",
        "Photo" => "image",
        "Montage" => "film",
        "Musique" => "music-2",
        "Dessin" => "brush",
        "Développement" => "code-xml",
        "Écriture" => "pen-line",
        "Streaming" => "radio",
        "Lecture" => "book-open",
        "Tableur" => "table",
        "Navigation" => "compass",
        "Présentation" => "presentation",
        "Voyage" => "plane",
        _ => "layers",
    }
}

pub(super) fn searchable(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|ch| match ch {
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'à' | 'â' | 'ä' => 'a',
            'ç' => 'c',
            '’' => '\'',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            other => other,
        })
        .collect()
}

impl Session {
    fn assignment_label(&self, i: usize) -> String {
        if self.native { self.native_detail(i) } else { self.visible_label(i) }
    }

    pub(super) fn list_name(&self, index: usize) -> String {
        let c = &self.controls()[index];
        if self.native && self.unit().kind == Device::Keyboard {
            format!("Touche {}", c.position + 1)
        } else {
            c.name.clone()
        }
    }

    fn razer_slot_status(&self, number: u8) -> Option<&live::State> {
        let reading = self.unit().reading.as_ref()?;
        (reading.razer.as_ref()?.active == number).then_some(&reading.status)
    }

    fn razer_slot_modified(&self, number: u8) -> bool {
        self.native_drafts().any(|((id, slot, _), _)| *id == self.unit().id && *slot == number)
    }

    fn defy_layer_active(&self, index: usize) -> bool {
        self.unit()
            .reading
            .as_ref()
            .is_some_and(|r| r.status == live::State::Ready && r.active == Some(index as u8 + 1))
    }
}

impl Studio {
    pub(super) fn can_find_assignments(&self) -> bool {
        let s = &self.session;
        self.page == Page::Configure
            && (s.native || s.unit().kind == Device::Naga)
            && s.device_ready()
            && !s.controls().is_empty()
            && s.has_native()
            && s.keypad_blocked().is_none()
            && s.native_profiles().is_none_or(|p| p.shown().state == razer::Load::Ready)
            && !self.inventory_pending()
    }

    pub(super) fn inspected_key_layers(&self) -> Option<Library> {
        let s = &self.session;
        if self.popup.is_some()
            && s.native
            && s.units.get(s.slot)?.kind == Device::Keyboard
            && s.native_layers().len() > 1
        {
            Some(KeyLayers(s.controls().get(s.selected)?.position))
        } else {
            None
        }
    }

    pub fn open_library(&mut self, library: Library, w: &mut Window, cx: &mut Context<Self>) {
        let library = match library {
            NativeLayers if let Some(pos) = self.via_comparison_position() => ViaLayers(pos),
            _ => library,
        };
        if library != DeviceSettings && library.count(&self.session) == 0 {
            return;
        }
        self.popup = None;
        let search = library.show_search(&self.session);
        self.filter.update(cx, |field, cx| {
            field.set_value("", w, cx);
            if search {
                field.focus(w, cx);
            }
        });
        if !search {
            w.focus(&self.focus, cx);
        }
        let mut switcher = Switcher { library, cursor: None, area: naga::Area::All, scroll: ScrollHandle::new() };
        switcher.reset(&self.session, "");
        self.switcher = Some(switcher);
        self.hovered = None;
        cx.notify();
    }
    pub fn close_library(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.switcher = None;
        w.focus(&self.focus, cx);
        cx.notify();
    }
    pub(super) fn choose(&mut self, library: Library, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        match library {
            Devices => {
                self.reset_device_view();
                self.session.select_slot(i);
                self.device_scroll.scroll_to_item(i);
                self.load_preview(cx);
            }
            Profiles => {
                self.session.select_profile(i);
            }
            Layers => self.change_layer(i),
            ViaSources(key) => self.preview_via_source(key, i),
            ViaKeys => {
                if self.can_find_via()
                    && self.session.via_code(i).is_some()
                    && let Some(p) = self.via_preview_mut()
                {
                    p.select(i);
                }
            }
            Keys => {
                self.close_library(w, cx);
                if self.can_find_assignments() && i < self.session.controls().len() {
                    // Every Naga result has a drawing, including controls on other plates.
                    self.focus_control(i, self.list || self.session.unit().kind != Device::Naga);
                } else if self.session.unit().kind.standard_keyboard() {
                    self.input_scroll.scroll_to_item(i + 1);
                    self.pick_control(i, w, cx);
                }
                return;
            }
            ViaLayers(_) => {
                if !self.search_interrupted(library) {
                    self.preview_via_layer(i);
                }
            }
            NativeLayers if self.session.via_preview().is_some() => self.preview_via_layer(i),
            NativeLayers => self.session.preview_layer(i),
            KeyLayers(pos) => {
                if self.search_interrupted(library) {
                    return;
                }
                self.close_library(w, cx);
                let s = &mut self.session;
                if self.page == Page::Configure
                    && s.native
                    && s.unit().kind == Device::Keyboard
                    && let Some((_, keys)) = s.native_layers().get(i)
                    && let Some(index) = keys.iter().position(|key| key.position == pos)
                {
                    s.preview_layer(i);
                    self.pick_control(index, w, cx);
                    if let Some(center) = self.control_center.get() {
                        self.popup = Some(center);
                    }
                }
                return;
            }
            DeviceSettings => self.activate(self.session.unit().reading.as_ref().unwrap().choices()[i].0, cx),
            NativeProfiles => self.select_native_profile(i, cx),
        }
        self.close_library(w, cx);
    }
    fn search_interrupted(&self, library: Library) -> bool {
        match library {
            ViaKeys => !self.can_find_via(),
            ViaSources(key) => self.shared_via_key() != Some(key),
            ViaLayers(pos) => self.inventory_pending() || self.via_comparison_position() != Some(pos),
            KeyLayers(pos) => {
                self.inventory_pending()
                    || self.session.controls().get(self.session.selected).is_none_or(|c| c.position != pos)
            }
            Keys => (self.session.native || self.session.unit().kind == Device::Naga) && !self.can_find_assignments(),
            _ => false,
        }
    }

    fn library_results(&self, library: Library, query: &str) -> Vec<usize> {
        let s = &self.session;
        if library == Keys && s.unit().kind == Device::Naga {
            let area = self.switcher.as_ref().map_or(naga::Area::All, |p| p.area);
            return s.naga_results(area, &searchable(query));
        }
        if library != Keys || s.native || !self.shows_french_guide() || query.trim().is_empty() {
            return library.results(s, query);
        }
        // Match the printed key before folding accents. The legends é and è
        // refer to two different number keys, neither of which is E.
        let typed = query.trim().to_lowercase();
        let us = typed.strip_prefix("us ").or_else(|| typed.strip_prefix("position us "));
        // Match single key symbols, leaving punctuation in action names alone.
        let symbol = match us.unwrap_or(&typed).trim() {
            "’" => "'",
            "-" => "−",
            "\\" => "＼",
            other => other,
        };
        if us.is_some() {
            return Keys.results(s, symbol);
        }
        // A pasted legend may contain a separate combining mark.
        let typed = match symbol {
            "e\u{301}" => "é",
            "e\u{300}" => "è",
            "a\u{300}" => "à",
            "u\u{300}" => "ù",
            "c\u{327}" => "ç",
            other => other,
        };
        let Some(i) = s.controls().iter().position(|c| {
            standard_keyboard::guide_legend(c).is_some_and(|legend| {
                let label = legend.to_lowercase();
                label == typed || label.split_whitespace().any(|part| part == typed)
            })
        }) else {
            return Keys.results(s, typed);
        };
        if searchable(typed) != typed {
            return vec![i];
        }
        let mut results = Keys.results(s, typed);
        results.retain(|&other| other != i);
        results.insert(0, i);
        results
    }

    pub fn navigate(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.switcher.as_ref().is_some_and(|p| self.search_interrupted(p.library)) {
            if key == "escape" {
                self.close_library(w, cx);
            }
            return;
        }
        let Some(p) = &self.switcher else { return };
        let library = p.library;
        let query = self.filter.read(cx).value();
        let results = self.library_results(library, &query);
        let cursor = p.position(&self.session, &query);
        match key {
            "escape" => self.close_library(w, cx),
            "enter" => {
                if let Some(&i) = results.get(cursor) {
                    self.choose(library, i, w, cx);
                }
            }
            _ if !results.is_empty() => {
                let n = results.len();
                let next = (cursor + if key == "up" { n - 1 } else { 1 }) % n;
                let Some(p) = &mut self.switcher else { return };
                p.cursor = Some(next);
                p.scroll.scroll_to_item(next);
                cx.notify();
            }
            _ => {}
        }
    }

    pub fn set_workspace(&mut self, native: bool, cx: &mut Context<Self>) {
        self.session.native = native;
        self.hovered = None;
        self.popup = None;
        self.load_preview(cx);
        cx.notify();
    }

    pub fn profile_selectors(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let s = &self.session;
        let mut bar = row().gap(px(8.)).pl(px(14.)).child(text("Profil Neuron", 12., t.sub));
        let Some(p) = s.profiles.get(s.profile) else {
            return bar.child(
                button("new-profile", "Créer un profil Neuron", cx, |s, w, cx| {
                    s.open_op(editor::Op::AddProfile, w, cx)
                })
                .px(px(12.))
                .h(px(32.))
                .bg(rgb(t.raised))
                .child(icon("plus", 14., t.sub))
                .child(bold("Créer un profil", 13., t.text)),
            );
        };
        for (lib, id, glyph, name) in [
            (Profiles, "profiles", profile_icon(&p.name), &p.name),
            (Layers, "layers", "layers", &p.layers[s.layer].name),
        ] {
            if lib == Layers {
                bar = bar.child(text("/", 15., t.dim));
            }
            let hint =
                format!("{} · {}", if lib == Profiles { "Profil partagé   ⌘P" } else { "Couche partagée   ⌘L" }, name);
            bar = bar.child(
                button(id, hint.clone(), cx, move |s, w, cx| s.open_library(lib, w, cx))
                    .h(px(33.))
                    .max_w(px(137.))
                    .px(px(9.))
                    .gap(px(6.))
                    .bg(rgb(t.raised))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                    .child(icon(glyph, 15., t.sub))
                    .child(bold(name.clone(), 13., t.text).truncate())
                    .when(lib == Profiles && self.dirty(s.profile), |d| d.child(dot(t.accent).flex_shrink_0()))
                    .child(icon("chevron-down", 14., t.dim)),
            );
        }
        bar
    }

    pub fn sidebar(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let mut sidebar = col()
            .w(px(NAV))
            .flex_shrink_0()
            .h_full()
            .border_r_1()
            .border_color(rgb(t.stroke))
            .bg(rgb(t.panel))
            .px(px(12.))
            .pt(px(16.))
            .gap(px(10.));
        sidebar = self.device_sidebar(sidebar, cx);
        if self.page == Page::Configure {
            let count = self.session.native_drafts().count();
            if count > 0 {
                sidebar = sidebar.child(
                    button("native-drafts", "Brouillons natifs", cx, |studio, w, cx| {
                        studio.open_op(editor::Op::NativeDrafts, w, cx)
                    })
                    .h(px(36.))
                    .px(px(10.))
                    .justify_start()
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .child(icon("cpu", 16., t.sub))
                    .child(bold("Brouillons natifs", 13., t.text))
                    .child(gap())
                    .child(bold(count.to_string(), 12., t.accent)),
                );
            }
            sidebar = sidebar
                .child(line(t))
                .child(
                    button("shortcuts", "Raccourcis globaux", cx, Self::open_shortcuts)
                        .h(px(36.))
                        .px(px(10.))
                        .justify_start()
                        .hover(move |d| d.bg(rgb(t.hover)))
                        .child(icon("keyboard", 16., t.sub))
                        .child(bold("Raccourcis", 13., t.text)),
                )
                .child(
                    button("scripts", "Scripts", cx, |s, w, cx| s.switch(Page::Scripts, w, cx))
                        .h(px(36.))
                        .px(px(10.))
                        .justify_start()
                        .hover(move |d| d.bg(rgb(t.hover)))
                        .child(icon("file-code", 16., t.sub))
                        .child(bold("Scripts", 13., t.text))
                        .when(self.modules.dirty(cx), |d| d.child(gap()).child(dot(t.text))),
                )
                .child(
                    button("preferences", "Réglages", cx, Self::open_preferences)
                        .h(px(36.))
                        .px(px(10.))
                        .justify_start()
                        .hover(move |d| d.bg(rgb(t.hover)))
                        .child(icon("settings", 16., t.sub))
                        .child(bold("Réglages", 13., t.text))
                        .child(gap())
                        .child(text("⌘,", 12., t.dim)),
                );
        }
        let mut bottom = row().gap(px(6.)).pb(px(12.)).px(px(4.));
        if self.live.is_some() {
            sidebar = sidebar.child(self.routing_button(cx));
            bottom = bottom.child(self.live_header(cx));
        } else {
            bottom = bottom.child(text("Mode démo", 12., t.sub));
        }
        sidebar.child(line(t)).child(bottom.child(gap()).child(tool(
            if self.preferences.light { "moon" } else { "sun" },
            "Changer de thème",
            t,
            cx,
            |s, w, cx| s.toggle_preference(preferences::Setting::Appearance, w, cx),
        )))
    }

    fn device_sidebar(&self, sidebar: Div, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let s = &self.session;
        let mut list = col()
            .id("device-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.device_scroll)
            .gap(px(4.))
            .pb(px(10.));
        for (i, u) in s.units.iter().enumerate() {
            let on = i == s.slot;
            let color = if on { t.accent } else { t.sub };
            let glyph =
                if u.kind.is_mouse() || u.reading.as_ref().is_some_and(|r| r.mouse) { "mouse" } else { "keyboard" };
            let name = u.name.as_str();
            let (title, suffix) = name
                .rsplit_once(" · ")
                .filter(|(_, end)| {
                    // A receiver's port is displayed in uppercase, unlike its address.
                    u.id.0.contains('@')
                        || (u.id.0.ends_with(end) && s.device_names.get(&u.id.0).is_none_or(|raw| raw != name))
                })
                .unwrap_or((name, ""));
            let (detail, available) = match &u.reading {
                Some(r) if r.status == live::State::Ready => {
                    let info = match (r.active_name(), r.dpi) {
                        (Some(active), Some(dpi)) => format!("{active} · {}", r.dpi_label(dpi)),
                        (Some(active), None) => format!("{active} · {}", r.connection),
                        _ => r.connection.to_owned(),
                    };
                    (info, true)
                }
                Some(r) => (r.status.label().to_owned(), false),
                None => (manufacturer(u.kind).to_owned(), true),
            };
            let modified = s.drafts.iter().any(|((id, ..), draft)| *id == u.id && draft.count() > 0);
            let tooltip = format!("{} · {detail}", u.name);
            list =
                list.child(
                    button(("unit", i), u.name.clone(), cx, move |s, w, cx| s.choose(Devices, i, w, cx))
                        .aria_selected(on)
                        .w_full()
                        .h(px(55.))
                        .justify_start()
                        .px(px(10.))
                        .gap(px(10.))
                        .when(on, |d| d.bg(rgb(t.tint)))
                        .when(!on, |d| d.hover(move |d| d.bg(rgb(t.raised))))
                        .child(row().relative().flex_shrink_0().child(icon(glyph, 18., color)).when(modified, |d| {
                            d.child(
                                dot(t.accent).absolute().top(px(-3.)).right(px(-3.)).id(("unit-draft", i)).tooltip(
                                    |w, cx| Tooltip::new("Modifications à écrire sur l’appareil").build(w, cx),
                                ),
                            )
                        }))
                        .child(
                            col()
                                .flex_1()
                                .min_w_0()
                                .gap(px(3.))
                                .child(
                                    row()
                                        .gap(px(5.))
                                        .child(bold(title.to_owned(), 13., if on { color } else { t.text }).truncate())
                                        .when(!suffix.is_empty(), |d| {
                                            d.child(text(suffix.to_owned(), 11., t.sub).flex_shrink_0())
                                        }),
                                )
                                .child(
                                    row()
                                        .gap(px(5.))
                                        .child(dot(if available { t.green } else { t.dim }).flex_shrink_0())
                                        .child(text(detail, 11., t.sub).truncate()),
                                ),
                        )
                        .tooltip(move |w, cx| Tooltip::new(tooltip.clone()).build(w, cx)),
                );
        }
        sidebar
            .child(
                row()
                    .pl(px(10.))
                    .gap(px(7.))
                    .child(section("Mes appareils", t))
                    .child(text(s.units.len().to_string(), 11., t.dim))
                    .child(gap())
                    .child(
                        button("devices", "Rechercher un appareil", cx, |s, w, cx| s.open_library(Devices, w, cx))
                            .size(px(30.))
                            .hover(move |d| d.bg(rgb(t.hover)))
                            .tooltip(|w, cx| Tooltip::new("Rechercher un appareil   ⌘D").build(w, cx))
                            .child(icon("search", 16., t.dim)),
                    ),
            )
            .child(list)
    }

    pub(super) fn filter_naga(&mut self, area: naga::Area, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &mut self.switcher else { return };
        p.area = area;
        p.reset(&self.session, &self.filter.read(cx).value());
        self.filter.update(cx, |field, cx| field.focus(w, cx));
        cx.notify();
    }

    pub fn library_dialog(&self, p: &Switcher, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let s = &self.session;
        let library = p.library;
        let query = self.filter.read(cx).value();
        let naga = library == Keys && s.unit().kind == Device::Naga;
        let assignment_search =
            naga || matches!(library, ViaKeys | ViaLayers(_) | ViaSources(_)) || library == Keys && s.native;
        let interrupted = self.search_interrupted(library);
        let results = if interrupted { vec![] } else { self.library_results(library, &query) };
        let french_keys = library == Keys && !s.native && self.shows_french_guide();
        let cursor = p.position(s, &query);
        let (title, shortcut, left, top) = match library {
            NativeProfiles => ("Profils natifs", "⇧⌘P", 118., BAR + 60.),
            ViaSources(_) => ("Affectation partagée", "", 24., BAR + 60.),
            ViaKeys => ("Affectations VIA", "⌘F", 24., BAR + 60.),
            Keys if assignment_search => ("Affectations de la couche", "⌘F", 24., BAR + 60.),
            Keys => (
                if french_keys { "Touches · FR et positions US" } else { "Touches · Positions US" },
                if self.page == Page::Configure { "⌘F" } else { "" },
                24.,
                BAR + 60.,
            ),
            NativeLayers => ("Couches du clavier", "⇧⌘L", 24., BAR + 60.),
            ViaLayers(_) | KeyLayers(_) => ("Aperçu par couche", "", 24., BAR + 60.),
            DeviceSettings => (
                if s.native_profiles().is_some() { "Profil actif" } else { "Couche active" },
                "",
                NAV + INSET,
                BAR + 69.,
            ),
            Profiles => ("Profils Neuron", "⌘P", NAV + 92., BAR - 3.),
            Devices => ("Appareils", "⌘D", 12., BAR + 50.),
            Layers => ("Couches Neuron", "⌘L", NAV + 214., BAR - 3.),
        };
        let settings = library == DeviceSettings;
        let count = if settings {
            String::new()
        } else if library == NativeProfiles && query.trim().is_empty() {
            let p = s.native_profiles().unwrap();
            format!("{} / {} emplacements", p.slots.len(), p.capacity)
        } else {
            format!("{} / {}", results.len(), library.count(s))
        };
        let automatic = settings && s.can_switch_automatically();
        let brightness = settings.then(|| self.brightness_button(cx)).flatten();
        let show_immediate = settings
            && (brightness.is_none()
                || library.count(s) > 0
                || s.unit().reading.as_ref().is_some_and(|r| r.adjustable_dpi().is_some()));
        let rows = if automatic || naga {
            6
        } else if matches!(library, NativeLayers | ViaLayers(_)) {
            8
        } else {
            7
        };
        // Fit all five profiles and the lighting control at the minimum window height.
        let item_height = if brightness.is_some() && library.count(s) >= 4 { 32 } else { 40 };
        let height = (library.count(s).min(rows) * (item_height + 2)) as f32;
        let mut list = col().id("options").max_h(px(height)).track_scroll(&p.scroll).overflow_y_scroll().gap(px(2.));
        if results.is_empty() {
            let message =
                if interrupted { "Ferme la recherche pour actualiser les appareils." } else { "Aucun résultat" };
            list = list.child(text(message, 14., t.dim).p(px(16.)));
        }
        for (rank, &i) in results.iter().enumerate() {
            let (name, glyph) = library.item(s, i);
            let active = match library {
                ViaKeys => s.via_preview().is_some_and(|p| p.selected == Some(i)),
                ViaSources(key) => s.via_source_index(key) == Some(i),
                _ => library.active(s) == i,
            };
            let ready =
                s.units.get(s.slot).and_then(|u| u.reading.as_ref()).is_some_and(|r| r.status == live::State::Ready);
            if assignment_search || matches!(library, KeyLayers(_)) {
                let (title, label, modified, live) = if let KeyLayers(pos) = library {
                    let (label, modified) = s.defy_assignment(i, pos);
                    (name.to_owned(), label, modified, s.defy_layer_active(i))
                } else if let ViaSources(key) = library {
                    let (layer, _) = s.via_sources(key)[i];
                    (format!("Couche {layer}"), via::physical(name), false, false)
                } else if let ViaLayers(pos) = library {
                    let Some(code) = s.via_preview().and_then(|p| p.code(i, pos)) else { continue };
                    (name.to_owned(), via::assignment(code), false, false)
                } else if library == ViaKeys {
                    let Some(code) = s.via_code(i) else { continue };
                    (via::physical(name), via::assignment(code), false, false)
                } else {
                    let title = if naga { s.naga_title(i) } else { s.list_name(i) };
                    (title, s.assignment_label(i), s.native_change(i).is_some(), false)
                };
                let title_width = match library {
                    ViaLayers(_) | ViaSources(_) => 92.,
                    KeyLayers(_) => 128.,
                    Keys if naga => 202.,
                    _ => 156.,
                };
                let status = match (modified, naga) {
                    (true, true) => " · Brouillon natif",
                    (true, false) => " · Brouillon",
                    _ => "",
                };
                let state = if live { " · Active" } else { "" };
                let hint = if assignment_search {
                    format!("{title} · {label}{status}")
                } else {
                    format!("{} · {title} · {label}{status}{state}", i + 1)
                };
                list = list.child(
                    button(("option", i), hint.clone(), cx, move |studio, w, cx| studio.choose(library, i, w, cx))
                        .aria_selected(active)
                        .w_full()
                        .h(px(40.))
                        .px(px(10.))
                        .gap(px(8.))
                        .when(rank == cursor, |d| d.bg(rgb(t.raised)))
                        .hover(move |d| d.bg(rgb(t.hover)))
                        .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                        .when(!assignment_search, |d| d.child(text((i + 1).to_string(), 12., t.dim).w(px(20.))))
                        .child(bold(title, 13., t.text).w(px(title_width)).truncate())
                        .when(library == ViaKeys, |d| d.child(text("→", 13., t.dim)))
                        .child(text(label, 13., t.sub).flex_1().min_w_0().truncate())
                        .when(modified, |d| d.child(dot(t.accent).flex_shrink_0()))
                        .when(live, |d| d.child(text("Active", 12., t.green).flex_shrink_0()))
                        .when(active, |d| d.child(icon("check", 15., t.accent))),
                );
                continue;
            }
            let detail = match library {
                Devices => s.units[i].reading.as_ref().map_or_else(
                    || manufacturer(s.units[i].kind).to_owned(),
                    |r| {
                        if r.status == live::State::Ready { r.connection.into() } else { r.status.label().into() }
                    },
                ),
                NativeProfiles => {
                    let n = s.native_profiles().unwrap().slots[i].number;
                    razer_status_label(s.razer_slot_status(n)).into()
                }
                Profiles if self.live.as_ref().map_or(self.demo_active == i, |l| l.docs.active(i)) => {
                    if self.live.as_ref().is_some_and(|l| l.host != neuron_runtime::changes::HostStatus::Active) {
                        "Sélectionné".into()
                    } else {
                        "Actif".into()
                    }
                }
                Profiles => format!("{} couches", s.profiles[i].layers.len()),
                DeviceSettings if active => if s.native_profiles().is_some() { "Actif" } else { "Active" }.into(),
                Keys => s.visible_binding(i).map_or_else(String::new, |a| s.action_label(a)),
                NativeLayers if s.unit().kind == Device::Keyboard && s.defy_layer_active(i) => "Active".into(),
                DeviceSettings if Some(s.unit().reading.as_ref().unwrap().choices()[i].0) == s.native_number() => {
                    "Aperçu".into()
                }
                NativeLayers | ViaLayers(_) | ViaSources(_) | KeyLayers(_) | DeviceSettings | Layers | ViaKeys => {
                    String::new()
                }
            };
            let modified = match library {
                Devices => s.drafts.iter().any(|((id, ..), draft)| *id == s.units[i].id && draft.count() > 0),
                NativeProfiles => s.razer_slot_modified(s.native_profiles().unwrap().slots[i].number),
                Profiles => self.dirty(i),
                NativeLayers => s.draft().is_some_and(|d| d.touches_layer(i)),
                _ => false,
            };
            let guide = if french_keys { self.keyboard_guide_name(&s.controls()[i]) } else { None };
            let name = guide.as_deref().unwrap_or(name);
            list = list.child(
                button(("option", i), name.to_owned(), cx, move |s, w, cx| s.choose(library, i, w, cx))
                    .aria_selected(active)
                    .w_full()
                    .h(px(item_height as f32))
                    .px(px(10.))
                    .gap(px(10.))
                    .when(rank == cursor, |d| d.bg(rgb(t.raised)))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .when_else(
                        library == NativeProfiles,
                        |d| {
                            d.child(
                                row()
                                    .justify_center()
                                    .w(px(23.))
                                    .h(px(23.))
                                    .rounded(px(6.))
                                    .bg(rgb(t.hover))
                                    .flex_shrink_0()
                                    .child(bold(s.native_profiles().unwrap().slots[i].number.to_string(), 12., t.sub)),
                            )
                        },
                        |d| d.child(icon(glyph, 16., if active { t.accent } else { t.dim })),
                    )
                    .child(bold(name.to_owned(), 13., if active { t.accent } else { t.text }).truncate())
                    .child(gap())
                    .when(modified, |d| d.child(dot(t.accent).flex_shrink_0()))
                    .when(!detail.is_empty(), |d| {
                        d.child(
                            text(
                                detail,
                                12.,
                                if (library == NativeProfiles || settings && active) && ready {
                                    t.green
                                } else {
                                    t.dim
                                },
                            )
                            .when(library == Keys, |d| d.max_w(px(116.)).truncate())
                            .flex_shrink_0(),
                        )
                    })
                    .when(active, |d| d.child(icon("check", 15., t.accent))),
            );
        }
        // Keep five mouse profiles and the actions below them visible at 680 px.
        let wheel = settings.then(|| self.mouse_settings_button(mouse_settings::Group::Wheel, cx)).flatten();
        let power = settings.then(|| self.mouse_settings_button(mouse_settings::Group::Power, cx)).flatten();
        let spacing = match (wheel.is_some() || power.is_some() || brightness.is_some(), library.count(s)) {
            (true, 5..) => 2.,
            (true, 4) => 5.,
            (true, 3) => 8.,
            _ => 9.,
        };
        let panel = col()
            .w(px(match library {
                Devices => 350.,
                Keys if assignment_search => 488.,
                Keys if french_keys => 380.,
                ViaLayers(_) | ViaSources(_) => 380.,
                ViaKeys | KeyLayers(_) => 488.,
                _ => 312.,
            }))
            .bg(rgb(t.panel))
            .rounded(px(12.))
            .shadow_xl()
            .occlude()
            .border_1()
            .border_color(rgb(t.stroke))
            .p(px(10.))
            .gap(px(spacing))
            .when(settings, |d| {
                let r = s.unit().reading.as_ref().unwrap();
                d.child(
                    row()
                        .gap(px(7.))
                        .px(px(5.))
                        .pt(px(3.))
                        .child(icon("settings", 15., t.sub))
                        .child(bold("Réglages", 13., t.text))
                        .child(gap())
                        .child(text(r.stats.join(" · "), 12., t.sub).truncate().min_w_0()),
                )
                .when_some(r.adjustable_dpi(), |d, dpi| d.child(self.dpi_controls(dpi, cx)))
                .when_some(self.preset_button(r.active, cx), |d, b| d.child(b))
                .when_some(self.polling_button(cx), |d, b| d.child(b))
                .when_some(wheel, |d, b| d.child(b))
                .when_some(power, |d, b| d.child(b))
                .when_some(brightness, |d, b| d.child(b))
                .when(library.count(s) > 0, |d| d.child(line(t)))
            })
            .when(library.count(s) > 0, |d| {
                d.child(
                    row()
                        .px(px(5.))
                        .pt(px(3.))
                        .gap(px(8.))
                        .child(bold(title, 13., t.sub))
                        .child(text(count, 11., t.dim))
                        .child(gap())
                        .child(text(
                            match library {
                                ViaKeys => format!("Couche {} · ⌘F", s.via_preview().unwrap().layer),
                                ViaSources(key) => format!("Signal {}", model::key_label(key)),
                                ViaLayers(pos) => format!("{} · ⇧⌘L", via::physical(via::POSITIONS[pos])),
                                KeyLayers(pos) => format!("Touche {}", pos + 1),
                                _ => shortcut.to_owned(),
                            },
                            11.,
                            t.dim,
                        )),
                )
                .when(library.show_search(s), |d| d.child(Input::new(&self.filter).aria_label(title)))
                .when(naga && !interrupted, |d| d.child(self.naga_filters(p.area, cx)))
                .child(list)
            })
            .when(s.connected && self.page == Page::Configure && matches!(library, Profiles | Layers), |d| {
                let profile = library == Profiles;
                let (new, manage, add_op, manage_op, title, more) = if profile {
                    (
                        "new-profile",
                        "manage-profile",
                        editor::Op::AddProfile,
                        editor::Op::Profiles,
                        "Nouveau profil",
                        "Gérer le profil",
                    )
                } else {
                    (
                        "new-layer",
                        "manage-layers",
                        editor::Op::AddLayer,
                        editor::Op::Layers,
                        "Nouvelle couche",
                        "Gérer la couche",
                    )
                };
                d.child(line(t)).child(
                    row()
                        .gap(px(6.))
                        .child(
                            button(new, title, cx, move |s, w, cx| s.open_op(add_op.clone(), w, cx))
                                .h(px(33.))
                                .px(px(9.))
                                .bg(rgb(t.raised))
                                .hover(move |d| d.bg(rgb(t.hover)))
                                .child(icon("plus", 14., t.sub))
                                .child(bold(title, 12., t.text)),
                        )
                        .child(gap())
                        .child(
                            button(manage, more, cx, move |s, w, cx| s.open_op(manage_op.clone(), w, cx))
                                .h(px(33.))
                                .px(px(9.))
                                .hover(move |d| d.bg(rgb(t.hover)))
                                .child(bold(more, 12., t.sub))
                                .child(icon("ellipsis", 14., t.sub)),
                        ),
                )
            })
            .when(show_immediate, |d| d.child(text("Application immédiate sur l’appareil.", 12., t.dim).px(px(5.))))
            .when(settings && s.unit().kind == Device::TartarusV2, |d| {
                d.child(self.disposition("settings-keymaps", cx))
            })
            .when(settings && s.unit().identified, |d| {
                d.child(line(t))
                    .when(automatic, |d| {
                        d.child(
                            button("automatic-switching", "Changement automatique", cx, Self::open_switching)
                                .h(px(32.))
                                .px(px(6.))
                                .justify_start()
                                .hover(move |d| d.bg(rgb(t.hover)))
                                .child(icon("arrow-left-right", 14., t.sub))
                                .child(bold("Changement automatique", 13., t.text))
                                .child(gap())
                                .when(s.unit().switching != Default::default(), |d| {
                                    d.child(icon("check", 14., t.accent))
                                }),
                        )
                    })
                    .child(
                        button("rename-device", "Renommer l’appareil", cx, Self::rename_device)
                            .h(px(32.))
                            .px(px(6.))
                            .justify_start()
                            .hover(move |d| d.bg(rgb(t.hover)))
                            .child(icon("pen-line", 14., t.sub))
                            .child(bold("Renommer l’appareil", 13., t.text)),
                    )
            })
            .when(
                library == NativeProfiles && s.connected && s.can_create_slot() && self.page == Page::Configure,
                |d| {
                    d.child(
                        button("add-slot", "Nouveau profil natif", cx, |s, w, cx| {
                            s.open_op(editor::Op::CreateNative, w, cx)
                        })
                        .h(px(34.))
                        .bg(rgb(t.raised))
                        .child(icon("plus", 14., t.sub))
                        .child(bold("Nouveau profil natif", 13., t.text)),
                    )
                },
            )
            .when(library == NativeProfiles && self.page == Page::Configure, |d| {
                d.children(self.mouse_comparison_button(cx)).children(self.mouse_copies_button(cx))
            })
            .when(library == NativeProfiles, |d| {
                d.child(line(t)).child(
                    text("La sélection ne change pas le profil actif sur l’appareil.", 12., t.dim)
                        .px(px(6.))
                        .pb(px(3.)),
                )
            });
        div()
            .absolute()
            .size_full()
            .child(
                div()
                    .id("backdrop")
                    .absolute()
                    .size_full()
                    .occlude()
                    .on_click(cx.listener(|s, _, w, cx| s.close_library(w, cx))),
            )
            .child(if settings {
                // A short window may not have room below the settings button.
                anchored()
                    .position(point(px(left), px(top)))
                    .snap_to_window_with_margin(px(10.))
                    .child(panel)
                    .into_any_element()
            } else {
                panel
                    .absolute()
                    .when_else(
                        matches!(
                            library,
                            NativeProfiles
                                | NativeLayers
                                | ViaLayers(_)
                                | ViaSources(_)
                                | KeyLayers(_)
                                | Keys
                                | ViaKeys
                        ),
                        |d| d.right(px(left)),
                        |d| d.left(px(left)),
                    )
                    .top(px(top))
                    .into_any_element()
            })
    }
}
