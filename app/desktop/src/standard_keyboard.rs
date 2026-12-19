//! Physical guides share the same binding IDs and the same complete list of observable keys.
pub(crate) mod via;
use super::*;
use std::collections::BTreeMap;
use std::sync::LazyLock;

#[derive(Clone, Copy)]
struct Cap {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Board {
    BuiltIn,
    Full,
    Tkl,
    Air75,
}

impl Board {
    fn for_unit(unit: &model::Unit) -> Self {
        if unit.kind != Device::ExternalKeyboard {
            return Self::BuiltIn;
        }
        // Match the HID product, independent of the user's display name and Bluetooth channel.
        if unit.id.0.starts_with("19f5:")
            && unit.reading.as_ref().is_some_and(|r| {
                let model = r.model.to_ascii_lowercase();
                matches!(model.split('-').next(), Some("nuphy air75 v2" | "air75 v2"))
            })
        {
            Self::Air75
        } else {
            Self::Full
        }
    }

    fn size(self) -> (f32, f32) {
        match self {
            Self::BuiltIn => (15., 6.25),
            Self::Full => (22.75, 6.25),
            Self::Tkl => (18.375, 6.25),
            Self::Air75 => (16., 6.),
        }
    }

    fn layout(self, french: bool) -> &'static BTreeMap<Key, Cap> {
        type Layout = LazyLock<BTreeMap<Key, Cap>>;
        static BUILT_IN: Layout = LazyLock::new(|| positions(Board::BuiltIn, false));
        static BUILT_IN_FR: Layout = LazyLock::new(|| positions(Board::BuiltIn, true));
        static EXTERNAL: Layout = LazyLock::new(|| positions(Board::Full, false));
        static EXTERNAL_FR: Layout = LazyLock::new(|| positions(Board::Full, true));
        static TKL: Layout = LazyLock::new(|| positions(Board::Tkl, false));
        static TKL_FR: Layout = LazyLock::new(|| positions(Board::Tkl, true));
        static AIR75: Layout = LazyLock::new(|| positions(Board::Air75, false));
        static AIR75_FR: Layout = LazyLock::new(|| positions(Board::Air75, true));
        match (self, french) {
            (Self::BuiltIn, false) => &BUILT_IN,
            (Self::BuiltIn, true) => &BUILT_IN_FR,
            (Self::Full, false) => &EXTERNAL,
            (Self::Full, true) => &EXTERNAL_FR,
            (Self::Tkl, false) => &TKL,
            (Self::Tkl, true) => &TKL_FR,
            (Self::Air75, false) => &AIR75,
            (Self::Air75, true) => &AIR75_FR,
        }
    }
}

fn positions(board: Board, french: bool) -> BTreeMap<Key, Cap> {
    let air = board == Board::Air75;
    let mut keys = BTreeMap::new();
    let mut place = |mut x: f32, y, width, height, names: &str| {
        for name in names.split_whitespace() {
            let key = Key::from_name(name).expect("known keyboard position");
            assert!(keys.insert(key, Cap { x, y, width, height }).is_none());
            x += width;
        }
    };
    if air {
        place(0., 0., 1., 1., "escape f1 f2 f3 f4 f5 f6 f7 f8 f9 f10 f11 f12");
        place(14., 0., 1., 1., "insert delete");
    } else {
        place(0., 0., 1.25, 1., "escape");
        place(1.75, 0., 1., 1., "f1 f2 f3 f4");
        place(6.125, 0., 1., 1., "f5 f6 f7 f8");
        place(10.5, 0., 1., 1., "f9 f10 f11 f12");
    }
    let top = if air { 1. } else { 1.25 };
    // ISO macOS virtual key 0x0A (Section) is beside 1, and 0x32 (Grave)
    // is beside left Shift. Keep the key codes used by the event tap.
    place(0., top, 1., 1., if french { "intl_backslash" } else { "grave" });
    place(1., top, 1., 1., "1 2 3 4 5 6 7 8 9 0 minus equal");
    place(13., top, 2., 1., "backspace");
    place(0., top + 1., 1.5, 1., "tab");
    place(1.5, top + 1., 1., 1., "q w e r t y u i o p left_bracket right_bracket");
    place(0., top + 2., 1.75, 1., "caps_lock");
    place(1.75, top + 2., 1., 1., "a s d f g h j k l semicolon quote");
    if french {
        place(12.75, top + 2., 1., 1., "backslash");
        place(13.75, top + 1., 1.25, 2., "enter");
        place(0., top + 3., 1.25, 1., "left_shift");
        place(1.25, top + 3., 1., 1., "grave");
    } else {
        place(13.5, top + 1., 1.5, 1., "backslash");
        place(12.75, top + 2., 2.25, 1., "enter");
        place(0., top + 3., 2.25, 1., "left_shift");
    }
    place(2.25, top + 3., 1., 1., "z x c v b n m comma period slash");
    if air {
        place(15., 1., 1., 1., "page_up");
        place(15., 2., 1., 1., "page_down");
        place(15., 3., 1., 1., "home");
        place(12.25, 4., 1.75, 1., "right_shift");
        place(14., 4., 1., 1., "up end");
        place(0., 5., 1.25, 1., "left_control left_alt left_gui");
        place(3.75, 5., 6.25, 1., "space");
        place(10., 5., 1., 1., "right_gui");
        place(12., 5., 1., 1., "right_control left down right");
        return keys;
    }
    let external = matches!(board, Board::Full | Board::Tkl);
    place(12.25, 4.25, 2.75, 1., "right_shift");
    let extra = if external { 0.5 } else { 0. };
    place(0., 5.25, 1. + extra, 1., "left_control left_alt left_gui");
    place(3. + extra * 3., 5.25, 6., 1., "space");
    place(9. + extra * 3., 5.25, 1. + extra, 1., "right_gui right_alt right_control");
    if external {
        place(15.375, 1.25, 1., 1., "insert home page_up");
        place(15.375, 2.25, 1., 1., "delete end page_down");
        place(16.375, 4.25, 1., 1., "up");
        place(15.375, 5.25, 1., 1., "left down right");
        if board == Board::Tkl {
            place(15.375, 0., 1., 1., "f13 f14 f15");
            return keys;
        }
        place(14.75, 0., 1., 1., "f13 f14 f15 f16 f17 f18 f19 f20");
        place(17.375, 3.25, 1., 1., "num_equal");
        place(18.75, 1.25, 1., 1., "num_lock num_slash num_asterisk num_minus");
        place(18.75, 2.25, 1., 1., "num_7 num_8 num_9");
        place(18.75, 3.25, 1., 1., "num_4 num_5 num_6");
        place(18.75, 4.25, 1., 1., "num_1 num_2 num_3");
        place(18.75, 5.25, 2., 1., "num_0");
        place(20.75, 5.25, 1., 1., "num_period");
        place(21.75, 2.25, 1., 2., "num_plus");
        place(21.75, 4.25, 1., 2., "num_enter");
    } else {
        place(12., 5.25, 1., 1., "left");
        place(13., 5.25, 1., 0.5, "up");
        place(13., 5.75, 1., 0.5, "down");
        place(14., 5.25, 1., 1., "right");
    }
    keys
}

// Apple French ISO key legends by the physical input IDs used in profiles.
fn french_legend(name: &str) -> Option<&'static str> {
    Some(match name {
        "intl_backslash" => "@",
        "grave" => "<",
        "1" => "& 1",
        "2" => "é 2",
        "3" => "\" 3",
        "4" => "' 4",
        "5" => "( 5",
        "6" => "§ 6",
        "7" => "è 7",
        "8" => "! 8",
        "9" => "ç 9",
        "0" => "à 0",
        "minus" => ")",
        "equal" => "−",
        "left_bracket" => "^",
        "right_bracket" => "$",
        "quote" => "ù",
        "backslash" => "`",
        "slash" => "=",
        "q" => "A",
        "w" => "Z",
        "a" => "Q",
        "z" => "W",
        "semicolon" => "M",
        "m" => ",",
        "comma" => ";",
        "period" => ":",
        _ => return None,
    })
}

pub(super) fn guide_legend(control: &model::Control) -> Option<&'static str> {
    let neuron_core::Signal::Key(key) = control.signal? else { return None };
    french_legend(key.name()?)
}

fn air75_legend(name: &str) -> Option<&'static str> {
    Some(match name {
        "page_up" => "PgUp",
        "page_down" => "PgDn",
        "home" => "Home",
        "end" => "End",
        "delete" => "Del",
        _ => return None,
    })
}

fn legend<'a>(name: &'a str, fallback: &'a str) -> &'a str {
    match name {
        "intl_backslash" => "ISO",
        "insert" => "Ins",
        "num_lock" => "Num",
        "num_slash" => "/",
        "num_asterisk" => "*",
        "num_plus" => "+",
        "num_minus" => "−",
        "num_enter" => "↩",
        "num_period" => ".",
        "num_equal" => "=",
        "right_control" => "⌃",
        "right_alt" => "⌥",
        "right_gui" => "⌘",
        "right_shift" => "⇧",
        _ => name.strip_prefix("num_").unwrap_or(fallback),
    }
}

impl Studio {
    pub(super) fn french_diagram(&self) -> bool {
        let unit = self.session.unit();
        let detected = unit.reading.as_ref().is_some_and(|r| r.french_keyboard);
        self.preferences.french_diagram(&unit.id.0, detected)
    }

    pub(super) fn via_keys(&self) -> Option<[u16; 84]> {
        let p = self.session.via_preview()?;
        if !self.via_mode() && (p.reference || self.list) {
            return None;
        }
        p.keys(p.layer)
    }

    fn via_control(&self, code: u16) -> Option<usize> {
        self.session.controls().iter().position(|c| c.signal == Some(neuron_core::Signal::Key(Key(code))))
    }

    pub(super) fn remember_via_control(&mut self) {
        let Some(keys) = self.via_keys() else {
            // Reference guides and the list only identify a signal.
            if let Some(p) = self.via_preview_mut() {
                p.focus = None;
            }
            return;
        };
        let Some(neuron_core::Signal::Key(key)) = self.session.signal(self.session.selected) else { return };
        let inspecting = self.popup.is_some();
        let Some(p) = self.via_preview_mut() else { return };
        let code = key.usage();
        if p.focus.is_some_and(|pos| keys.get(pos) == Some(&code)) {
            // A click or a matching prior selection identifies the switch.
            self.key_focus = ControlFocus::Physical;
            return;
        }
        let mut positions = keys.iter().enumerate().filter_map(|(i, &k)| (k == code).then_some(i));
        p.focus = positions.next();
        self.key_focus = if p.focus.is_none() {
            ControlFocus::None
        } else if inspecting && positions.next().is_some() {
            // A search opens the signal binding. Tab still moves to a physical key.
            p.focus = None;
            ControlFocus::SharedViaSignal
        } else {
            ControlFocus::Physical
        };
    }

    pub(super) fn keyboard_position_hidden(&self, index: usize) -> bool {
        if self.list || !self.session.unit().kind.standard_keyboard() {
            return false;
        }
        let Some(neuron_core::Signal::Key(key)) = self.session.controls().get(index).and_then(|c| c.signal) else {
            return false;
        };
        if let Some(keys) = self.via_keys() {
            return !keys.contains(&key.usage());
        }
        !self.keyboard_board().layout(self.french_diagram()).contains_key(&key)
    }

    // HID usages are alphabetical. On the diagram, follow the adjoining
    // row or column instead, including keys spanning multiple cells.
    pub(super) fn move_on_keyboard(&mut self, direction: &str) {
        let native = self.via_mode();
        let focus = self.session.via_preview().and_then(|p| p.focus);
        let mut unbound_origin = None;
        let mut positions = Vec::new();
        let board = self.keyboard_board().layout(self.french_diagram());
        if let Some(keys) = self.via_keys() {
            for (p, (_, cap)) in via::caps().enumerate() {
                if native {
                    positions.push((p, cap, Some(p)));
                } else if let Some(i) = self.via_control(keys[p]) {
                    positions.push((i, cap, Some(p)));
                } else if focus == Some(p) {
                    // A transparent or firmware-only key can remain the origin after a
                    // layer preview. The previous signal may now belong to another key.
                    unbound_origin = Some(cap);
                }
            }
        } else {
            for (i, c) in self.session.controls().iter().enumerate() {
                if let Some(neuron_core::Signal::Key(key)) = c.signal
                    && let Some(cap) = board.get(&key)
                {
                    positions.push((i, *cap, None));
                }
            }
        }
        let current = if native {
            self.session.via_preview().and_then(|p| p.selected).unwrap_or(0)
        } else {
            self.session.selected
        };
        let from = unbound_origin
            .or_else(|| {
                positions
                    .iter()
                    .filter(|(i, _, _)| *i == current)
                    .min_by_key(|(_, _, p)| *p != focus)
                    .map(|(_, cap, _)| *cap)
            })
            .or_else(|| board.get(&Key::LEFT_SHIFT).copied());
        let Some(from) = from else { return };
        let next = positions
            .into_iter()
            .filter_map(|(i, to, position)| {
                let dx = to.x - from.x + (to.width - from.width) / 2.;
                let dy = to.y - from.y + (to.height - from.height) / 2.;
                let (distance, drift, span) = match direction {
                    "up" => (-dy, dx, to.width + from.width),
                    "down" => (dy, dx, to.width + from.width),
                    "left" => (-dx, dy, to.height + from.height),
                    "right" => (dx, dy, to.height + from.height),
                    _ => return None,
                };
                (distance > 0. && drift.abs() < span / 2.).then_some((i, distance + drift.abs(), position))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, _, position)) = next {
            if native {
                self.via_preview_mut().unwrap().select(i);
                return;
            }
            self.session.selected = i;
            if let Some(p) = self.via_preview_mut() {
                p.focus = position;
            }
        } else if unbound_origin.is_some() {
            return;
        }
        self.key_focus = ControlFocus::Physical;
    }

    pub(super) fn shows_french_guide(&self) -> bool {
        !self.list && self.session.unit().kind.standard_keyboard() && self.via_keys().is_none() && self.french_diagram()
    }

    pub(super) fn keyboard_guide_name(&self, control: &model::Control) -> Option<String> {
        if !self.shows_french_guide() {
            return None;
        }
        let guide = guide_legend(control)?;
        Some(format!("{guide} · Position US {}", control.name))
    }

    fn keyboard_board(&self) -> Board {
        let unit = self.session.unit();
        match Board::for_unit(unit) {
            Board::Full if self.preferences.tkl_diagram(&unit.id.0) => Board::Tkl,
            board => board,
        }
    }

    // When the keypad disappears, resume navigation at the right edge of the arrow cluster.
    // Leave the tester's last signal alone.
    pub(super) fn reconcile_tkl_focus(&mut self) {
        if self.page == Page::Configure
            && !self.list
            && self.keyboard_board() == Board::Tkl
            && self.keyboard_position_hidden(self.session.selected)
            && let Some(i) =
                self.session.controls().iter().position(|c| c.signal == Some(neuron_core::Signal::Key(Key::RIGHT)))
        {
            self.focus_control(i, false);
        }
    }

    pub(super) fn keyboard_format(&self, cx: &Context<Self>) -> Option<Div> {
        let current = self.keyboard_board();
        if !matches!(current, Board::Full | Board::Tkl) {
            return None;
        }
        let t = self.theme;
        let mut group = segments(t);
        for (tkl, label, tip) in [
            (false, "Complet", "Afficher le pavé numérique"),
            (true, "TKL", "Sans pavé numérique · Retrouve toutes les touches dans la liste ou avec ⌘F"),
        ] {
            let on = tkl == (current == Board::Tkl);
            group = group.child(
                segment(t, on, ("keyboard-format", tkl as usize), tip, cx, move |s, _, _| {
                    s.preferences.set_tkl_diagram(&s.session.unit().id.0, tkl);
                    s.reconcile_tkl_focus();
                    s.hovered = None;
                })
                .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
                .px(px(10.))
                .h(px(28.))
                .child(bold(label, 11., t.segment_ink(on))),
            );
        }
        Some(group)
    }

    pub(super) fn keyboard_guide(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let mut group = segments(t);
        let current = self.french_diagram();
        let via = self.via_keys().is_some();
        if self.session.via_preview().is_some_and(|p| !p.names.is_empty()) {
            group = group.child(
                segment(t, via, "via-diagram", "Afficher la couche choisie sur le clavier", cx, |s, _, _| {
                    if let Some(p) = s.via_preview_mut()
                        && p.reference
                    {
                        p.reference = false;
                        if s.page == Page::Configure {
                            s.align_via_focus();
                        }
                    }
                })
                .h(px(28.))
                .px(px(10.))
                .child(bold("Clavier", 11., t.segment_ink(via))),
            );
        }
        for (french, label) in [(false, "US · ANSI"), (true, "FR · ISO")] {
            let on = !via && current == french;
            let guide = if french {
                "AZERTY français Apple · Entrée haute"
            } else {
                "QWERTY américain · Entrée horizontale"
            };
            let tip = format!("{guide} · Les affectations gardent leur position US");
            group = group.child(
                segment(t, on, ("keyboard-guide", french as usize), tip.clone(), cx, move |s, _, _| {
                    if let Some(p) = s.via_preview_mut() {
                        p.reference = true;
                    }
                    s.preferences.set_french_diagram(&s.session.unit().id.0, french);
                    s.reconcile_tkl_focus();
                })
                .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                .px(px(10.))
                .h(px(28.))
                .child(bold(label, 11., t.segment_ink(on))),
            );
        }
        group
    }

    pub(super) fn standard_keyboard(&self, width: f32, height: f32, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let s = &self.session;
        let board = self.keyboard_board();
        let french = self.french_diagram();
        let (columns, rows) = board.size();
        let layout = board.layout(french);
        let pitch = ((width - 56.) / columns).min((height - 44.) / rows).clamp(20., 66.);
        let gap = (pitch * 0.09).clamp(3., 6.);
        let mut face = div()
            .relative()
            .w(px(columns * pitch + 20.))
            .h(px(rows * pitch + 20.))
            .rounded(px(15.))
            .bg(rgb(t.panel))
            .border_1()
            .border_color(rgb(t.stroke))
            .shadow_lg();
        let radius = px((pitch * 0.15).min(9.));
        if let Some(keys) = self.via_keys() {
            // Configure selects a physical position. The Tester only knows the signal.
            let native = self.via_mode();
            let preview = self.session.via_preview().unwrap();
            let layer = preview.layer;
            let focus = preview.focus;
            for (p, (name, cap)) in via::caps().enumerate() {
                let code = keys[p];
                let key = Key::from_name(name);
                let original = key.map_or_else(|| "Fn".to_string(), |k| via::label(k.usage()));
                let label = via::label(code);
                let index = if native { None } else { self.via_control(code) };
                let bound = index.filter(|&i| s.visible_binding(i).is_some());
                let selected = if native {
                    preview.selected == Some(p)
                } else if index.is_none() {
                    // Keep the physical marker on inherited and firmware-only cells without
                    // selecting a stale Neuron signal for Enter or ⌘K.
                    self.page == Page::Configure && preview.focus == Some(p)
                } else {
                    index.is_some_and(|i| self.control_selected(i))
                        && if self.page == Page::Test { s.trace.is_some() } else { focus == Some(p) }
                };
                let mut hint = format!("{} · VIA {layer} → {label}", via::physical(name));
                if code == 1 {
                    hint.push_str(" · Hérite des couches actives inférieures");
                }
                if index.is_some() && s.via_sources(Key(code)).len() > 1 {
                    hint.push_str(" · Affectation Neuron partagée");
                }
                if let Some(i) = bound {
                    hint.push_str(&format!(" → {}", s.visible_label(i)));
                }
                let changed = original != label && (Key(code).name().is_some() || code == 1);
                let font = (pitch
                    * if label.chars().count() > 4 {
                        0.21
                    } else if label.chars().count() > 2 {
                        0.25
                    } else {
                        0.33
                    })
                .clamp(8., 16.);
                let ink = if bound.is_some() {
                    t.green
                } else if index.is_some() || (native && code > 1) {
                    t.text
                } else {
                    t.sub
                };
                let id = (if native { "via-slot" } else { "via-position" }, p);
                face = face.child(
                    button(id, hint.clone(), cx, move |studio, w, cx| {
                        if let Some(i) = index {
                            if let Some(view) = studio.via_preview_mut() {
                                view.focus = Some(p);
                            }
                            studio.pick_control(i, w, cx);
                        } else if studio.page == Page::Configure {
                            if !native {
                                studio.set_via_mode(true, w, cx);
                            }
                            studio.open_via_at(p, w, cx);
                        }
                    })
                    .absolute()
                    .left(px(10. + cap.x * pitch + gap / 2.))
                    .top(px(10. + cap.y * pitch + gap / 2.))
                    .w(px(cap.width * pitch - gap))
                    .h(px(pitch - gap))
                    .rounded(radius)
                    .border_1()
                    .border_color(rgb(if selected {
                        t.accent
                    } else if bound.is_some() {
                        t.green
                    } else {
                        t.stroke
                    }))
                    .bg(rgb(if selected {
                        t.tint
                    } else if index.is_some() || (native && code > 1) {
                        t.raised
                    } else {
                        t.panel
                    }))
                    .aria_selected(selected)
                    .when(index == Some(s.selected) && focus == Some(p), |b| {
                        b.children(self.control_anchor(s.selected))
                    })
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                    .when(changed, |b| {
                        b.child(
                            text(original, (pitch * 0.19).clamp(8., 10.), t.dim).absolute().top(px(1.)).left(px(4.)),
                        )
                    })
                    .child(
                        bold(label, font, ink)
                            .line_height(px(font + 1.))
                            .whitespace_nowrap()
                            .when(changed, |d| d.mt(px(9.))),
                    ),
                );
            }
            return face;
        }
        if board == Board::Air75 {
            // Physical landmarks only. None has a standalone input in the editor.
            for (id, label, x, y, width) in [("air-capture", "⛶", 13., 0., 1.), ("air-fn", "Fn", 11., 5., 1.)] {
                face = face.child(
                    row()
                        .id(id)
                        .test_support()
                        .absolute()
                        .left(px(10. + x * pitch + gap / 2.))
                        .top(px(10. + y * pitch + gap / 2.))
                        .w(px(width * pitch - gap))
                        .h(px(pitch - gap))
                        .justify_center()
                        .rounded(radius)
                        .border_1()
                        .border_color(rgb(t.stroke))
                        .child(bold(label, (pitch * 0.3).clamp(10., 16.), t.dim)),
                );
            }
        }
        for (i, control) in s.controls().iter().enumerate() {
            let Some(neuron_core::Signal::Key(key)) = control.signal else { continue };
            let Some(cap) = layout.get(&key) else { continue };
            let name = key.name().unwrap_or_default();
            let guide = french.then(|| french_legend(name)).flatten();
            let printed = if board == Board::Air75 { air75_legend(name) } else { None };
            let label = guide.or(printed).unwrap_or_else(|| legend(name, &control.native));
            let source = guide.map_or_else(|| control.name.clone(), |g| format!("{g} · Position US {}", control.name));
            let bound = s.visible_binding(i).is_some();
            let hint = if bound { format!("{source} → {}", s.visible_label(i)) } else { source };
            let selected = self.control_selected(i) && (self.page != Page::Test || s.trace.is_some());
            let ink = if bound { t.green } else { t.text };
            let font = if printed.is_some() {
                (pitch * 0.24).clamp(8., 14.)
            } else {
                (pitch * if label.chars().count() > 2 { 0.26 } else { 0.33 }).clamp(10., 16.)
            };
            let fill = if selected { t.tint } else { t.raised };
            let stroke = if selected {
                t.accent
            } else if bound {
                t.green
            } else {
                t.stroke
            };
            let iso = french && name == "enter";
            face = face.child(
                button(("keyboard-key", control.position), hint.clone(), cx, move |studio, w, cx| {
                    studio.pick_control(i, w, cx)
                })
                .absolute()
                .left(px(10. + cap.x * pitch + gap / 2.))
                .top(px(10. + cap.y * pitch + gap / 2.))
                .w(px(cap.width * pitch - gap))
                .h(px(cap.height * pitch - gap))
                .rounded(radius)
                .bg(rgb(fill))
                .when(!iso, |cap| cap.border_1().border_color(rgb(stroke)))
                .when(iso, |cap| {
                    // GPUI paints a parent's border last. Paint the stem outline first
                    // so the overhang covers the inside edge, including on Retina.
                    cap.group("iso-enter")
                        .rounded_tl_none()
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .rounded(radius)
                                .rounded_tl_none()
                                .border_1()
                                .border_color(rgb(stroke)),
                        )
                        .child(
                            div()
                                .id("iso-enter-wing")
                                .test_support()
                                .absolute()
                                .left(px(-pitch * 0.25))
                                .top(px(0.))
                                .w(px(pitch * 0.25 + 1.))
                                .h(px(pitch - gap))
                                .rounded_l(radius)
                                .bg(rgb(fill))
                                .border_l_1()
                                .border_t_1()
                                .border_b_1()
                                .border_color(rgb(stroke))
                                .group_hover("iso-enter", move |d| d.bg(rgb(t.hover)))
                                .cursor_pointer()
                                .on_click(cx.listener(move |studio, _, w, cx| {
                                    cx.stop_propagation();
                                    studio.pick_control(i, w, cx);
                                    cx.notify();
                                })),
                        )
                })
                .aria_selected(selected)
                .children(self.control_anchor(i))
                .hover(move |d| d.bg(rgb(t.hover)))
                .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                .child(bold(label.to_owned(), font, ink).line_height(px(font + 1.)).whitespace_nowrap())
                .when(bound, |d| {
                    d.child(div().absolute().top(px(2.)).right(px(2.)).size(px(4.)).rounded_full().bg(rgb(t.green)))
                }),
            );
        }
        face
    }
}
