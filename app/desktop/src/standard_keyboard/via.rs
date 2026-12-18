//! Native VIA actions use the physical ANSI matrix, independently of local labels and bindings.
use super::*;
use editor::Op;
use neuron_devices::via::{self, Change, LayerAction, LayerConflict};
use neuron_io::ViaSnapshot;

/// The physical preview is tied to one Raw HID registry entry. Never persist it in a profile.
#[derive(Clone, Default)]
pub(crate) struct Preview {
    pub(crate) connection: Option<u64>,
    request: Option<u64>,
    // Only the physical position survives a refresh, never its previous signal.
    resume: Option<usize>,
    snapshot: Option<std::sync::Arc<ViaSnapshot>>,
    // Explicit keyboard usages in layer and physical order. Transparent cells
    // have no determined signal without the active layer stack.
    sources: Arc<BTreeMap<Key, Vec<(usize, usize)>>>,
    error: Option<String>,
    workspace: bool,
    pub(crate) layer: usize,
    pub(crate) names: Vec<String>,
    pub(super) reference: bool,
    pub(super) focus: Option<usize>,
    pub(crate) selected: Option<usize>,
    saved: bool,
}

impl Preview {
    pub(crate) fn new(connection: Option<u64>) -> Self {
        Self { connection, ..Default::default() }
    }

    pub(crate) fn select(&mut self, i: usize) {
        self.selected = Some(i);
        self.saved = false;
    }

    pub(crate) fn refresh(&mut self, position: Option<usize>) {
        let resume = position.or(self.resume);
        self.invalidate();
        self.resume = resume;
    }

    pub(crate) fn start_read(&mut self, token: u64) {
        self.request = Some(token);
    }

    pub(crate) fn invalidate(&mut self) {
        self.resume = None;
        self.request = None;
        self.snapshot = None;
        self.sources = Arc::default();
        self.names.clear();
        self.error = None;
        self.saved = false;
        self.focus = None;
        self.selected = None;
    }

    pub(crate) fn set(&mut self, result: Result<ViaSnapshot, String>) {
        self.invalidate();
        match result {
            Ok(s) if self.connection == s.connection() && !s.map.layers.is_empty() => {
                self.layer = self.layer.min(s.map.layers.len() - 1);
                self.names = (0..s.map.layers.len()).map(|i| format!("Couche {i}")).collect();
                let mut sources = BTreeMap::<Key, Vec<_>>::new();
                for layer in 0..s.map.layers.len() {
                    for pos in 0..via::POSITIONS.len() {
                        if let Some(code) = s.map.code(layer, pos)
                            && Key(code).name().is_some()
                        {
                            sources.entry(Key(code)).or_default().push((layer, pos));
                        }
                    }
                }
                self.sources = Arc::new(sources);
                self.snapshot = Some(std::sync::Arc::new(s));
            }
            Ok(_) => self.error = Some("Connexion USB modifiée. Actualise avec ⌘R.".into()),
            Err(e) => self.error = Some(e),
        }
    }

    pub(crate) fn code(&self, layer: usize, position: usize) -> Option<u16> {
        self.snapshot.as_ref()?.map.code(layer, position)
    }

    pub(super) fn keys(&self, layer: usize) -> Option<[u16; 84]> {
        let map = &self.snapshot.as_ref()?.map;
        let cells = map.layers.get(layer)?;
        Some(via::POSITIONS.map(|(r, c)| cells[usize::from(r) * via::COLS + usize::from(c)]))
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Panel {
    snapshot: std::sync::Arc<ViaSnapshot>,
    layer: usize,
    selected: usize,
    choice: Option<u16>,
    mode: Option<LayerAction>,
}

impl Panel {
    pub(crate) fn pending_change(&self) -> Option<Change> {
        self.choice.and_then(|to| self.edit(to))
    }

    fn edit(&self, to: u16) -> Option<Change> {
        let edit = Change { layer: self.layer, position: self.selected, to };
        self.snapshot.map.accepts(edit).then_some(edit)
    }
}

// Stable physical positions in VIA order. Never derive a write address from screen coordinates.
const ROWS: [&str; 6] = [
    "escape f1 f2 f3 f4 f5 f6 f7 f8 f9 f10 f11 f12 print_screen insert delete",
    "grave 1 2 3 4 5 6 7 8 9 0 minus equal backspace page_up",
    "tab q w e r t y u i o p left_bracket right_bracket backslash page_down",
    "caps_lock a s d f g h j k l semicolon quote enter home",
    "left_shift z x c v b n m comma period slash right_shift up end",
    "left_control left_alt left_gui space right_gui fn right_control left down right",
];

const EXTRA: [&[u16]; 2] = [
    &[0x68, 0x69, 0x6a, 0x6b, 0x6c, 0x6d, 0x6e, 0x6f, 0x70, 0x71, 0x72, 0x73, 0xe6],
    &[0xa8, 0xaa, 0xa9, 0xac, 0xae, 0xab, 0xad, 0xbe, 0xbd, 0, 1],
];

pub(crate) static POSITIONS: LazyLock<Vec<&str>> =
    LazyLock::new(|| ROWS.iter().flat_map(|row| row.split_whitespace()).collect());

pub(super) fn caps() -> impl Iterator<Item = (&'static str, Cap)> {
    POSITIONS.iter().copied().map(|name| {
        let cap = match name {
            "fn" => Cap { x: 11., y: 5., width: 1., height: 1. },
            "print_screen" => Cap { x: 13., y: 0., width: 1., height: 1. },
            _ => Board::Air75.layout(false)[&Key::from_name(name).unwrap()],
        };
        (name, cap)
    })
}

pub(crate) fn physical(name: &str) -> String {
    match name {
        "fn" => "Fn".into(),
        "print_screen" => "Capture".into(),
        _ => model::key_label(Key::from_name(name).unwrap()),
    }
}

fn action_name(action: LayerAction) -> &'static str {
    match action {
        LayerAction::Hold => "Maintenir",
        LayerAction::Toggle => "Basculer",
        LayerAction::Move => "Aller à",
        LayerAction::OneShot => "Prochaine touche",
        LayerAction::Default => "Base temporaire",
    }
}

fn abbr(action: LayerAction) -> &'static str {
    match action {
        LayerAction::Hold => "MO",
        LayerAction::Toggle => "TG",
        LayerAction::Move => "TO",
        LayerAction::OneShot => "OSL",
        LayerAction::Default => "DF",
    }
}

pub(super) fn label(code: u16) -> String {
    if let Some((action, n)) = LayerAction::decode(code) {
        return format!("{}({n})", abbr(action));
    }
    match code {
        0x46 => return "Impr.".into(),
        0x47 => return "Défil.".into(),
        0x64 => return "ISO".into(),
        0xe4..=0xe7 => return model::key_label(Key(code)),
        _ => {}
    }
    if let Some(name) = Key(code).name() {
        let key = model::key_label(Key(code));
        return air75_legend(name).unwrap_or_else(|| legend(name, &key)).into();
    }
    match code {
        0 => "Off",
        1 => "▽",
        0xa8 => "Muet",
        0xa9 => "Vol +",
        0xaa => "Vol −",
        0xab => "Suiv.",
        0xac => "Préc.",
        0xad => "Stop",
        0xae => "▶ / Ⅱ",
        0xbd => "☀ +",
        0xbe => "☀ −",
        0x7821 => "RGB",
        0x7823 => "Teinte",
        0x7827 => "LED +",
        0x7828 => "LED −",
        0x7829 => "Vit. +",
        0x782a => "Vit. −",
        0x7e02 => "2,4 G",
        0x7e03 => "BT 1",
        0x7e04 => "BT 2",
        0x7e05 => "BT 3",
        0x7e06 => "Mission",
        0x7e07 => "Rech.",
        0x7e08 => "Siri",
        0x7e0a => "Écran",
        0x7e0b => "Zone",
        0x7e0c => "Côté +",
        0x7e0d => "Côté −",
        0x7e0e => "Mode",
        0x7e0f => "Coul.",
        0x7e10 => "Vit. +",
        0x7e11 => "Vit. −",
        0x7e12 => "Reset",
        0x7e13 => "Veille",
        0x7e14 => "Batt.",
        0x7e15 => "NPD",
        _ => return format!("{code:04X}"),
    }
    .into()
}

pub(crate) fn assignment(code: u16) -> String {
    if let Some((action, _)) = LayerAction::decode(code) {
        return format!("{} · {}", label(code), action_name(action));
    }
    match code {
        0 => "Aucune".into(),
        1 => "▽ Hériter".into(),
        _ => label(code),
    }
}

impl Session {
    pub(crate) fn via_preview(&self) -> Option<&Preview> {
        let reading = self.units.get(self.slot)?.reading.as_ref()?;
        (reading.via_usb && self.device_ready()).then_some(&reading.via)
    }

    pub(crate) fn via_code(&self, position: usize) -> Option<u16> {
        let p = self.via_preview()?;
        p.code(p.layer, position)
    }

    pub(crate) fn via_sources(&self, key: Key) -> &[(usize, usize)] {
        self.via_preview().and_then(|p| p.sources.get(&key)).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn via_source_index(&self, key: Key) -> Option<usize> {
        let p = self.via_preview()?;
        self.via_sources(key).binary_search(&(p.layer, p.focus?)).ok()
    }

    pub(crate) fn via_source_matches(&self, layer: usize, pos: usize, query: &str) -> bool {
        let name = POSITIONS[pos];
        let terms = navigation::searchable(&format!(
            "couche {layer} {} {} {}",
            physical(name),
            air75_legend(name).unwrap_or_default(),
            self.via_aliases(name)
        ));
        let mut words = query.split_whitespace().peekable();
        while let Some(word) = words.next() {
            if word == "couche"
                && let Some(number) = words.peek().and_then(|n| n.parse::<usize>().ok())
            {
                if number != layer {
                    return false;
                }
                words.next();
            } else if matches!(word.as_bytes(), [b'a'..=b'z']) {
                if word != name {
                    return false;
                }
            } else if !terms.contains(word) {
                return false;
            }
        }
        true
    }

    fn via_aliases(&self, name: &str) -> String {
        let local = Key::from_name(name)
            .and_then(|key| self.controls().iter().find(|c| c.position == usize::from(key.usage())));
        format!("{} {}", name.replace('_', " "), local.map_or("", |c| c.name.as_str()))
    }

    // Use the same assignment matching in both directions: across a layer's keys or one key's layers.
    pub(crate) fn via_matches(&self, code: u16, context: &str, query: &str) -> bool {
        if let Some(action) = LayerAction::ALL.into_iter().find(|&a| abbr(a).eq_ignore_ascii_case(query)) {
            return LayerAction::decode(code).is_some_and(|(a, _)| a == action);
        }
        let key = Key(code).name().unwrap_or_default();
        if matches!(query.as_bytes(), [b'a'..=b'z']) {
            return key == query;
        }
        let terms = navigation::searchable(&format!(
            "{context} {} {} {}",
            label(code),
            self.via_aliases(key),
            assignment(code)
        ));
        query.split_whitespace().all(|word| {
            if matches!(word.as_bytes(), [b'a'..=b'z']) {
                terms.split_whitespace().any(|term| term == word)
            } else {
                terms.contains(word)
            }
        })
    }

    // Search physical positions, never the deduplicated list of Neuron signals.
    pub(crate) fn via_results(&self, query: &str) -> Vec<usize> {
        use navigation::searchable;
        let mut exact = Vec::new();
        let mut other = Vec::new();
        let query = query.trim();
        for (i, &name) in POSITIONS.iter().enumerate() {
            let Some(code) = self.via_code(i) else { continue };
            let source = searchable(&physical(name));
            let key = Key(code).name().unwrap_or_default();
            let symbol = searchable(&label(code));
            let cap = air75_legend(name).unwrap_or_default();
            if [name, &source, key, &symbol].contains(&query) || cap.eq_ignore_ascii_case(query) {
                exact.push(i);
            } else if self.via_matches(code, &format!("{source} {cap} {}", self.via_aliases(name)), query) {
                other.push(i);
            }
        }
        exact.extend(other);
        exact
    }
}

impl Studio {
    pub(crate) fn via_available(&self) -> bool {
        let u = self.session.unit();
        u.id.0 == via::AIR75 && Board::for_unit(u) == Board::Air75
    }

    pub(crate) fn via_preview_mut(&mut self) -> Option<&mut Preview> {
        let reading = self.session.units.get_mut(self.session.slot)?.reading.as_mut()?;
        reading.via_usb.then_some(&mut reading.via)
    }

    pub(crate) fn load_via_preview(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.session.via_preview() else { return };
        if p.connection.is_none() || p.request.is_some() || p.snapshot.is_some() || p.error.is_some() {
            return;
        }
        let Some(live) = &mut self.live else { return };
        let Some(reader) = live.reader.clone() else { return };
        live.preview_token += 1;
        let token = live.preview_token;
        self.via_preview_mut().unwrap().start_read(token);
        let task = cx.background_spawn(async move { reader.via_keymap() });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |studio, cx| {
                studio.finish_via_preview(token, result);
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn refreshing_via_position(&self) -> bool {
        self.page == Page::Configure
            && self
                .session
                .via_preview()
                .is_some_and(|p| p.resume.is_some() && (p.request.is_some() || self.inventory_pending()))
    }

    pub(crate) fn finish_via_preview(&mut self, token: u64, result: Result<ViaSnapshot, String>) {
        // A refresh or reconnect invalidates outstanding requests.
        let current = self.page == Page::Configure
            && !self.list
            && !self.inventory_blocked()
            && self.key_focus == ControlFocus::None;
        let Some((slot, p)) = self
            .session
            .units
            .iter_mut()
            .enumerate()
            .filter_map(|(slot, u)| Some((slot, &mut u.reading.as_mut()?.via)))
            .find(|(_, p)| p.request == Some(token))
        else {
            return;
        };
        let resume = p.resume;
        let layer = p.layer;
        p.set(result);
        if current
            && slot == self.session.slot
            && !p.reference
            && p.layer == layer
            && let Some(pos) = resume
            && p.code(layer, pos).is_some()
        {
            if p.workspace {
                p.select(pos);
            } else {
                p.focus = Some(pos);
                self.align_via_focus();
            }
        }
    }

    // A reference guide or a signal in the list does not identify a physical switch.
    pub(crate) fn via_comparison_position(&self) -> Option<usize> {
        let p = self.session.via_preview()?;
        if self.page != Page::Configure || self.list || p.reference {
            return None;
        }
        let pos = if p.workspace { p.selected? } else { p.focus? };
        let code = p.code(p.layer, pos)?;
        if !p.workspace && self.via_control(code).is_some_and(|i| !self.control_selected(i)) {
            return None;
        }
        Some(pos)
    }

    pub(crate) fn shared_via_key(&self) -> Option<Key> {
        let s = &self.session;
        let p = s.via_preview()?;
        if self.page != Page::Configure || self.inventory_pending() || p.workspace || p.reference || self.list {
            return None;
        }
        let neuron_core::Signal::Key(key) = s.signal(s.selected)? else { return None };
        let physical = self.control_selected(s.selected) && s.via_source_index(key).is_some();
        (s.via_sources(key).len() > 1 && (self.key_focus == ControlFocus::SharedViaSignal || physical)).then_some(key)
    }

    pub(crate) fn preview_via_source(&mut self, key: Key, index: usize) {
        if self.shared_via_key() != Some(key) {
            return;
        }
        let Some(&(layer, pos)) = self.session.via_sources(key).get(index) else { return };
        if let Some(p) = self.via_preview_mut() {
            p.focus = Some(pos);
            self.preview_via_layer(layer);
        }
    }

    pub(crate) fn can_find_via(&self) -> bool {
        self.via_mode() && !self.inventory_pending() && self.session.via_code(0).is_some()
    }

    pub(crate) fn via_mode(&self) -> bool {
        self.page == Page::Configure && self.session.via_preview().is_some_and(|p| p.workspace)
    }

    pub(crate) fn set_via_mode(&mut self, on: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.is_saving() {
            return;
        }
        if self.session.via_preview().is_none() {
            if on {
                self.open_op(Op::Error("Branche le NuPhy en USB, passe en mode filaire et actualise avec ⌘R. En Bluetooth, les affectations Neuron restent disponibles.".into()),w,cx);
            }
            return;
        }
        let p = self.via_preview_mut().unwrap();
        // Transfer the physical selection only when leaving a workspace.
        // The other workspace may still point at an earlier switch.
        if p.workspace == on {
            return;
        }
        if on {
            p.selected = p.focus;
        } else {
            p.focus = p.selected;
        }
        p.workspace = on;
        p.reference = false;
        p.saved = false;
        self.list = false;
        self.key_focus = ControlFocus::None;
        self.hovered = None;
        self.popup = None;
        self.load_via_preview(cx);
        self.align_via_focus();
        cx.notify();
    }

    // Neuron binds the emitted signal. Keep the physical anchor as the layer changes.
    pub(super) fn align_via_focus(&mut self) {
        self.key_focus = ControlFocus::None;
        if !self.via_mode()
            && let Some(p) = self.session.via_preview()
            && let Some(position) = p.focus
            && let Some(code) = p.code(p.layer, position)
            && let Some(index) = self.via_control(code)
        {
            self.session.selected = index;
            self.key_focus = ControlFocus::Physical;
        }
    }

    pub(crate) fn preview_via_layer(&mut self, layer: usize) {
        let Some(p) = self.via_preview_mut() else { return };
        if layer >= p.names.len() {
            return;
        }
        p.layer = layer;
        p.reference = false;
        p.saved = false;
        self.list = false;
        self.align_via_focus();
        self.hovered = None;
    }

    pub(crate) fn via_board(&self, width: f32, height: f32, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let p = self.session.via_preview().unwrap();
        let mut body = col().flex_1().min_w_0().h_full().child(self.context_bar(width, cx));
        let Some(snapshot) = &p.snapshot else {
            let message = p.error.as_deref().unwrap_or(if p.request.is_some() || self.refreshing_via_position() {
                "Lecture des couches VIA…"
            } else {
                "Branche un seul Air75 V2 en mode filaire, puis actualise avec ⌘R."
            });
            return body.child(row().flex_1().justify_center().child(text(message.to_owned(), 14., t.sub)));
        };
        let map = &snapshot.map;
        let detail = if let Some(i) = p.selected {
            let source = physical(caps().nth(i).unwrap().0);
            let code = map.code(p.layer, i).unwrap();
            let state = if p.saved {
                "Enregistré et vérifié"
            } else if map.editable(p.layer, i) {
                "Modifier"
            } else {
                "Lecture seule"
            };
            format!("{source} → {} · {state}", label(code))
        } else {
            "Sélectionne une touche pour modifier son affectation.".into()
        };
        body = body.child(
            row()
                .flex_1()
                .min_h_0()
                .relative()
                .justify_center()
                .overflow_hidden()
                .child(img(self.grid.clone()).object_fit(ObjectFit::Cover).absolute().size_full())
                .child(self.standard_keyboard(width, height, cx)),
        );
        body.child(
            row()
                .h(px(64.))
                .px(px(INSET))
                .gap(px(12.))
                .child(bold(format!("Couche {}", p.layer), 13., t.text))
                .child(text(detail, 12., if p.saved { t.green } else { t.sub }).truncate())
                .child(gap())
                .child(text("▽ Hériter", 12., t.dim)),
        )
    }

    pub(crate) fn open_via_at(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.is_saving() || !self.via_mode() {
            return;
        }
        let Some(p) = self.via_preview_mut() else { return };
        let Some(snapshot) = p.snapshot.clone() else { return };
        p.select(i);
        if snapshot.map.editable(p.layer, i) {
            let panel = Panel { snapshot, layer: p.layer, selected: i, choice: None, mode: None };
            self.open_op(Op::Via(panel), w, cx);
        }
        cx.notify();
    }

    fn save_via(&mut self, cx: &mut Context<Self>) {
        if self.is_saving() || !self.via_mode() {
            return;
        }
        let Some(Op::Via(v)) = &self.modal else { return };
        let Some(edit) = v.pending_change() else { return };
        let Some(live) = &mut self.live else { return };
        let Some(reader) = live.reader.clone() else { return };
        let snapshot = (*v.snapshot).clone();
        self.modal = None;
        live.pending = Some("Sauvegarde et écriture sur le NuPhy… Ne débranche pas le clavier.");
        let task = cx.background_spawn(async move { reader.save_via(snapshot, edit) });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |studio, cx| {
                if let Some(live) = &mut studio.live {
                    live.pending = None;
                }
                if let Some(p) = studio.via_preview_mut() {
                    p.set(result);
                    if p.snapshot.is_some() {
                        p.saved = true;
                        p.selected = Some(edit.position);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn via_view(&mut self) -> Option<&mut Panel> {
        if let Some(Op::Via(v)) = &mut self.modal { Some(v) } else { None }
    }

    fn via_grid(&self, v: &Panel, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let mut grid = div().relative().w_full().h(px(294.));
        for (i, (name, cap)) in caps().enumerate() {
            let code = if i == via::FN && v.layer == 0 { Some(via::FN1) } else { Key::from_name(name).map(Key::usage) };
            let Some(code) = code else { continue };
            let caption = label(code);
            let font = if caption.chars().count() > 4 && cap.width == 1. {
                10.
            } else if caption.len() > 2 {
                12.
            } else {
                14.
            };
            let title = if code == via::FN1 {
                format!("{caption} · Maintenir pour activer la couche 1")
            } else {
                model::key_label(Key(code))
            };
            let selected = v.choice == Some(code);
            let ink = if selected {
                t.bg
            } else if code <= 1 {
                t.dim
            } else {
                t.text
            };
            grid = grid.child(
                button(("via-key", i), title.clone(), cx, move |s, _, _| {
                    if let Some(v) = s.via_view() {
                        v.choice = Some(code);
                    }
                })
                .absolute()
                .left(px(1. + cap.x * 49.))
                .top(px(cap.y * 49.))
                .w(px(cap.width * 49. - 4.))
                .h(px(45.))
                .aria_selected(selected)
                .bg(rgb(if selected { t.green } else { t.raised }))
                .when(!selected, |b| b.hover(move |d| d.bg(rgb(t.hover))))
                .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
                .child(bold(caption, font, ink).whitespace_nowrap()),
            );
        }
        grid
    }

    fn via_action_picker(&self, v: &Panel, mode: LayerAction, cx: &Context<Self>) -> Div {
        use LayerAction::*;
        let t = self.theme;
        let mut actions = col().w(px(270.)).gap(px(5.));
        for (i, action) in LayerAction::ALL.into_iter().enumerate() {
            let on = action == mode;
            let name = action_name(action);
            actions = actions.child(
                button(("via-action", i), name, cx, move |s, _, _| {
                    if let Some(panel) = s.via_view() {
                        panel.mode = Some(action);
                        panel.choice = panel.choice.and_then(LayerAction::decode).and_then(|(_, n)| action.encode(n));
                    }
                })
                .h(px(42.))
                .px(px(12.))
                .w_full()
                .gap(px(8.))
                .aria_selected(on)
                .bg(rgb(if on { t.raised } else { t.panel }))
                .hover(move |d| d.bg(rgb(t.hover)))
                .child(bold(name, 13., if on { t.text } else { t.sub }))
                .child(gap())
                .child(text(abbr(action), 12., if on { t.green } else { t.dim })),
            );
        }
        let info = match mode {
            Hold => "La couche reste active tant que tu maintiens la touche.",
            Toggle => "Un appui active la couche. Un second la désactive.",
            Move => "Passe à cette couche et quitte les autres couches superposées.",
            OneShot => "Appuie puis relâche pour utiliser la couche sur la prochaine touche.",
            Default => "Change la base jusqu’à la mise hors tension. Les autres couches actives restent superposées.",
        };
        let mut targets = row().gap(px(6.));
        for n in 0..v.snapshot.map.layers.len() {
            let Some(code) = mode.encode(n) else { continue };
            let on = v.choice == Some(code);
            let valid = v.edit(code).is_some();
            let title = format!("{} · {}", action_name(mode), label(code));
            targets = targets.child(
                button(("via-target", n), title, cx, move |s, _, _| {
                    if let Some(panel) = s.via_view() {
                        panel.choice = Some(code);
                    }
                })
                .h(px(42.))
                .flex_1()
                .aria_selected(on)
                .bg(rgb(if on && valid {
                    t.green
                } else if on {
                    t.hover
                } else {
                    t.raised
                }))
                .when(!on, |d| d.hover(move |d| d.bg(rgb(t.hover))))
                .child(bold(
                    n.to_string(),
                    15.,
                    if on && valid {
                        t.bg
                    } else if valid || on {
                        t.text
                    } else {
                        t.dim
                    },
                )),
            );
        }
        let summary = v.choice.map_or_else(
            || "Choisis une couche de destination.".to_owned(),
            |code| format!("{} → {} · {}", physical(caps().nth(v.selected).unwrap().0), label(code), action_name(mode)),
        );
        row().gap(px(22.)).child(actions).child(div().w(px(1.)).h(px(230.)).bg(rgb(t.stroke))).child(
            col()
                .flex_1()
                .min_w_0()
                .gap(px(16.))
                .child(bold("Couche de destination", 14., t.text))
                .child(targets)
                .child(bold(summary, 14., t.text))
                .child(text(info, 13., t.sub)),
        )
    }

    pub(crate) fn via_panel(&self, panel: &Panel, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let v = panel;
        let map = &v.snapshot.map;
        let mut body = col().gap(px(12.));
        let mut tabs = row().rounded(px(9.)).p(px(3.)).bg(rgb(t.bg));
        for (layers, name) in [(false, "Touches"), (true, "Couche du clavier")] {
            let on = layers == v.mode.is_some();
            tabs = tabs.child(
                button(("via-tab", layers as usize), name, cx, move |s, _, _| {
                    if let Some(panel) = s.via_view()
                        && panel.mode.is_some() != layers
                    {
                        panel.mode = layers.then_some(LayerAction::Hold);
                        panel.choice = None;
                    }
                })
                .h(px(26.))
                .px(px(12.))
                .aria_selected(on)
                .when(on, |d| d.bg(rgb(t.raised)))
                .child(bold(name, 13., if on { t.text } else { t.sub })),
            );
        }
        let bar = row().child(tabs).child(gap()).child(text(
            format!("Position US · {} · Couche {}", physical(caps().nth(v.selected).unwrap().0), v.layer),
            13.,
            t.sub,
        ));
        body = body.child(bar);
        if let Some(mode) = v.mode {
            body = body.child(self.via_action_picker(v, mode, cx));
        } else {
            body = body.child(self.via_grid(v, cx));
            for codes in EXTRA {
                let mut strip = row().gap(px(4.));
                for &code in codes {
                    if code == 1 && v.layer == 0 {
                        continue;
                    }
                    let title = match code {
                        0 => "Aucune".into(),
                        1 => "Hériter".into(),
                        0xe6 => "⌥ D".into(),
                        _ => label(code),
                    };
                    let on = v.choice == Some(code);
                    strip = strip.child(
                        button(("via-extra", usize::from(code)), title.clone(), cx, move |s, _, _| {
                            if let Some(v) = s.via_view() {
                                v.choice = Some(code);
                            }
                        })
                        .flex_1()
                        .h(px(28.))
                        .bg(rgb(if on { t.green } else { t.raised }))
                        .aria_selected(on)
                        .child(bold(title, 12., if on { t.bg } else { t.text })),
                    );
                }
                body = body.child(strip);
            }
        }
        let i = v.selected;
        let last_fn = map.last_fn(v.layer, i);

        let mut footer = row().gap(px(10.));
        let code = map.code(v.layer, i).unwrap();
        let source = physical(caps().nth(i).unwrap().0);
        let current = label(code);
        let detail = format!("{source} · {current} (0x{code:04X})");
        footer = footer.child(bold(detail, 13., t.text));
        let action = if last_fn && v.choice.is_some_and(|c| c != code) {
            format!("Écrire sans {current}")
        } else {
            "Écrire sur le clavier".to_owned()
        };
        let enabled = v.pending_change().is_some() && self.via_mode();
        if let Some(to) = v.choice {
            footer = footer.child(bold(format!("→ {} (0x{to:04X})", label(to)), 13., t.green));
        }
        footer = footer
            .child(gap())
            .child(
                button("via-cancel", "Annuler", cx, |s, w, cx| s.close_op(w, cx))
                    .h(px(34.))
                    .px(px(12.))
                    .child(bold("Annuler", 13., t.sub)),
            )
            .child(
                button("via-save", action.clone(), cx, move |s, _, cx| {
                    if enabled {
                        s.save_via(cx)
                    }
                })
                .h(px(34.))
                .px(px(14.))
                .bg(rgb(if enabled { t.green } else { t.raised }))
                .child(bold(action, 13., if enabled { t.bg } else { t.dim })),
            );
        let conflict = v.choice.and_then(|to| map.layer_conflict(Change { layer: v.layer, position: i, to }));
        let note = match conflict {
            Some(LayerConflict::ToggleReturn(n)) if n == v.layer => {
                format!("Cette touche hérite du retour. Choisis TG({n}) pour le conserver.")
            }
            Some(LayerConflict::ToggleReturn(n)) if map.editable(n, i) => {
                format!("Sur la couche {n}, affecte d’abord TG({n}) à cette même touche pour pouvoir revenir.")
            }
            Some(LayerConflict::ToggleReturn(n)) => {
                format!("Cette position ne permet pas de revenir depuis la couche {n}. Choisis une autre touche.")
            }
            Some(LayerConflict::Higher) => "Choisis une couche supérieure à la couche de départ.".into(),
            Some(LayerConflict::Occupied(n)) if map.editable(n, i) => {
                format!("Choisis d’abord Hériter à cette position sur la couche {n} pour garder la touche accessible.")
            }
            Some(LayerConflict::Occupied(n)) => {
                format!("Cette position est protégée sur la couche {n}. Choisis une autre touche.")
            }
            Some(LayerConflict::MissingReturn(a, n)) => format!(
                "Sur la couche {n}, ajoute d’abord une touche de retour {0}(0) pour Mac ou {0}(2) pour Windows.",
                abbr(a)
            ),
            Some(LayerConflict::LastReturn) => "Ajoute une autre touche de retour avant de remplacer celle-ci.".into(),
            None if v.choice == Some(code) => "Cette affectation est déjà enregistrée.".into(),
            None if last_fn && v.choice.is_some() => format!(
                "Tu vas supprimer la dernière touche {current} de la couche {}. Pour garder cet accès, affecte {current} à une autre touche.",
                v.layer
            ),
            None if last_fn => format!(
                "Pour déplacer {current}, affecte d’abord {current} à une autre touche de la couche {}.",
                v.layer
            ),
            None if v.mode == Some(LayerAction::Toggle) && v.choice == LayerAction::Toggle.encode(v.layer) => {
                "Cette touche désactivera la couche. Ajoute la même bascule sur la couche de départ.".into()
            }
            None if v.choice == LayerAction::Move.encode(2) => {
                "La couche Windows (2) restera superposée à la base. Pour revenir à la base, utilise TO(0).".into()
            }
            None if v.mode.is_some() => {
                "Seul un appui sur la touche activera la couche. Neuron sauvegarde le clavier avant l’écriture.".into()
            }
            None if v.choice == Some(via::FN1) => {
                "Maintenir cette touche activera la couche 1. Tu pourras ensuite réaffecter la touche Fn d’origine."
                    .into()
            }
            None => "Une seule touche sera modifiée. Neuron sauvegarde toutes les couches avant l’écriture.".into(),
        };
        body.child(line(t)).child(footer.h(px(34.))).child(text(note, 12., t.sub))
    }
}

#[cfg(feature = "snapshots")]
pub(crate) fn sample() -> ViaSnapshot {
    let mut layers = vec![[1; via::CELLS]; 8];
    for (i, (name, _)) in caps().enumerate() {
        let (r, c) = via::POSITIONS[i];
        layers[0][usize::from(r) * via::COLS + usize::from(c)] = match name {
            "fn" => 0x5221,
            "print_screen" => 0x7e0b,
            "f1" => 0xbe,
            "f2" => 0xbd,
            "f3" => 0x7e06,
            "f4" => 0x7e07,
            "f5" => 0x7e08,
            "f6" => 0x7e15,
            "f7" => 0xac,
            "f8" => 0xae,
            "f9" => 0xab,
            "f10" => 0xa8,
            "f11" => 0xaa,
            "f12" => 0xa9,
            _ => Key::from_name(name).unwrap().usage(),
        };
    }
    ViaSnapshot::preview(via::Keymap { version: 12, layers })
}

#[cfg(test)]
mod tests {
    use super::{EXTRA, Key, caps, via};

    #[test]
    fn via_layer_labels_distinguish_the_action_from_the_physical_fn_key() {
        assert_eq!(super::physical("fn"), "Fn");
        for (prefix, name) in [(0x5220, "MO"), (0x5260, "TG"), (0x5200, "TO"), (0x5280, "OSL"), (0x5240, "DF")] {
            for n in 0..8 {
                assert_eq!(super::label(prefix + n), format!("{name}({n})"));
            }
        }
    }

    #[test]
    fn via_edge_positions_match_the_air75_definition() {
        let names: Vec<_> = caps().map(|(name, _)| name).collect();
        assert_eq!(names.len(), via::POSITIONS.len());
        assert_eq!(names[via::FN], "fn");
        for (name, expected) in [
            ("print_screen", (2, 14)),
            ("insert", (0, 15)),
            ("delete", (0, 14)),
            ("page_up", (1, 16)),
            ("page_down", (2, 16)),
            ("home", (1, 15)),
            ("end", (2, 15)),
            ("a", (3, 1)),
            ("enter", (3, 13)),
            ("fn", (5, 10)),
            ("right_control", (3, 14)),
            ("up", (4, 14)),
            ("left", (5, 13)),
            ("down", (5, 14)),
            ("right", (5, 15)),
        ] {
            let position = names.iter().position(|&s| s == name).unwrap();
            assert_eq!(via::POSITIONS[position], expected, "{name}");
        }
    }

    #[test]
    fn via_picker_can_restore_every_editable_keycode() {
        let mut choices: std::collections::BTreeSet<u16> =
            caps().filter_map(|(name, _)| Key::from_name(name).map(Key::usage)).collect();
        choices.extend(EXTRA.into_iter().flatten().copied());
        for action in via::LayerAction::ALL {
            choices.extend((0..8).map(|n| action.encode(n).unwrap()));
        }
        for layer in [7, 0] {
            if layer == 0 {
                choices.remove(&1);
            }
            let editable = (0..=u16::MAX).filter(|&code| via::assignable(layer, code));
            assert_eq!(choices, editable.collect());
        }
    }
}
