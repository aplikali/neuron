//! A reference for the positions macOS can report. Product names and USB IDs
//! do not describe a keyboard's geometry or the legends printed on its keys.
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

const HEIGHT: f32 = 6.25;
const COMPACT: f32 = 15.;
const FULL: f32 = 22.75;

fn layout(external: bool, french: bool) -> &'static BTreeMap<Key, Cap> {
    static BUILT_IN: LazyLock<BTreeMap<Key, Cap>> = LazyLock::new(|| positions(false, false));
    static BUILT_IN_FR: LazyLock<BTreeMap<Key, Cap>> = LazyLock::new(|| positions(false, true));
    static EXTERNAL: LazyLock<BTreeMap<Key, Cap>> = LazyLock::new(|| positions(true, false));
    static EXTERNAL_FR: LazyLock<BTreeMap<Key, Cap>> = LazyLock::new(|| positions(true, true));
    match (external, french) {
        (false, false) => &BUILT_IN,
        (false, true) => &BUILT_IN_FR,
        (true, false) => &EXTERNAL,
        (true, true) => &EXTERNAL_FR,
    }
}

fn positions(external: bool, french: bool) -> BTreeMap<Key, Cap> {
    let mut keys = BTreeMap::new();
    let mut place = |mut x: f32, y, width, height, names: &str| {
        for name in names.split_whitespace() {
            let key = Key::from_name(name).expect("known keyboard position");
            assert!(keys.insert(key, Cap { x, y, width, height }).is_none());
            x += width;
        }
    };
    place(0., 0., 1.25, 1., "escape");
    place(1.75, 0., 1., 1., "f1 f2 f3 f4");
    place(6.125, 0., 1., 1., "f5 f6 f7 f8");
    place(10.5, 0., 1., 1., "f9 f10 f11 f12");
    // ISO macOS virtual key 0x0A (Section) is beside 1, and 0x32 (Grave)
    // is beside left Shift. Keep the key codes used by the event tap.
    place(0., 1.25, 1., 1., if french { "intl_backslash" } else { "grave" });
    place(1., 1.25, 1., 1., "1 2 3 4 5 6 7 8 9 0 minus equal");
    place(13., 1.25, 2., 1., "backspace");
    place(0., 2.25, 1.5, 1., "tab");
    place(1.5, 2.25, 1., 1., "q w e r t y u i o p left_bracket right_bracket");
    // Leave the Caps Lock position empty. Neuron handles it separately.
    place(1.75, 3.25, 1., 1., "a s d f g h j k l semicolon quote");
    if french {
        place(12.75, 3.25, 1., 1., "backslash");
        place(13.75, 2.25, 1.25, 2., "enter");
        place(0., 4.25, 1.25, 1., "left_shift");
        place(1.25, 4.25, 1., 1., "grave");
    } else {
        place(13.5, 2.25, 1.5, 1., "backslash");
        place(12.75, 3.25, 2.25, 1., "enter");
        place(0., 4.25, 2.25, 1., "left_shift");
    }
    place(2.25, 4.25, 1., 1., "z x c v b n m comma period slash");
    place(12.25, 4.25, 2.75, 1., "right_shift");
    let extra = if external { 0.5 } else { 0. };
    place(0., 5.25, 1. + extra, 1., "left_control left_alt left_gui");
    place(3. + extra * 3., 5.25, 6., 1., "space");
    place(9. + extra * 3., 5.25, 1. + extra, 1., "right_gui right_alt right_control");
    if external {
        place(14.75, 0., 1., 1., "f13 f14 f15 f16 f17 f18 f19 f20");
        place(15.375, 1.25, 1., 1., "insert home page_up");
        place(15.375, 2.25, 1., 1., "delete end page_down");
        place(16.375, 4.25, 1., 1., "up");
        place(15.375, 5.25, 1., 1., "left down right");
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

    pub(super) fn keyboard_position_hidden(&self, index: usize) -> bool {
        !self.list
            && self.session.unit().kind.standard_keyboard()
            && self.session.controls().get(index).is_some_and(|c| c.position == 0x64)
            && !self.french_diagram()
    }

    // HID usages are alphabetical. On the diagram, follow the adjoining
    // row or column instead, including keys spanning multiple cells.
    pub(super) fn move_on_keyboard(&mut self, direction: &str) {
        let board = layout(self.session.unit().kind == Device::ExternalKeyboard, self.french_diagram());
        let s = &mut self.session;
        let at = |control: &model::Control| {
            let neuron_core::Signal::Key(key) = control.signal? else { return None };
            board.get(&key)
        };
        // The ISO-only key can still be selected in the complete list.
        let Some(from) = at(s.control()).or_else(|| board.get(&Key::LEFT_SHIFT)) else { return };
        let next = s
            .controls()
            .iter()
            .enumerate()
            .filter_map(|(i, control)| {
                let to = at(control)?;
                let dx = to.x - from.x + (to.width - from.width) / 2.;
                let dy = to.y - from.y + (to.height - from.height) / 2.;
                let (distance, drift, span) = match direction {
                    "up" => (-dy, dx, to.width + from.width),
                    "down" => (dy, dx, to.width + from.width),
                    "left" => (-dx, dy, to.height + from.height),
                    "right" => (dx, dy, to.height + from.height),
                    _ => return None,
                };
                (distance > 0. && drift.abs() < span / 2.).then_some((i, distance + drift.abs()))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, _)) = next {
            s.selected = i;
        }
        self.key_focus = ControlFocus::Physical;
    }

    pub(super) fn keyboard_guide_name(&self, control: &model::Control) -> Option<String> {
        if self.list || !self.session.unit().kind.standard_keyboard() || !self.french_diagram() {
            return None;
        }
        let neuron_core::Signal::Key(key) = control.signal? else { return None };
        let guide = french_legend(key.name()?)?;
        Some(format!("{guide} · Position US {}", control.name))
    }

    pub(super) fn keyboard_guide(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let mut group = row().rounded(px(9.)).bg(rgb(t.panel)).p(px(3.));
        let current = self.french_diagram();
        for (french, label) in [(false, "US · ANSI"), (true, "FR · ISO")] {
            let on = current == french;
            let guide = if french {
                "AZERTY français Apple · Entrée haute"
            } else {
                "QWERTY américain · Entrée horizontale"
            };
            let tip = format!("{guide} · Les affectations gardent leur position US");
            group = group.child(
                button(("keyboard-guide", french as usize), tip.clone(), cx, move |s, _, _| {
                    s.preferences.set_french_diagram(&s.session.unit().id.0, french);
                })
                .aria_selected(on)
                .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                .px(px(10.))
                .h(px(28.))
                .when(on, |d| d.bg(rgb(t.raised)))
                .hover(move |d| d.bg(rgb(t.hover)))
                .child(bold(label, 11., if on { t.text } else { t.sub })),
            );
        }
        group
    }

    pub(super) fn standard_keyboard(&self, width: f32, height: f32, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let s = &self.session;
        let external = s.unit().kind == Device::ExternalKeyboard;
        let french = self.french_diagram();
        let columns = if external { FULL } else { COMPACT };
        let pitch = ((width - 56.) / columns).min((height - 44.) / HEIGHT).clamp(20., 66.);
        let gap = (pitch * 0.09).clamp(3., 6.);
        let mut face = div()
            .relative()
            .w(px(columns * pitch + 20.))
            .h(px(HEIGHT * pitch + 20.))
            .rounded(px(15.))
            .bg(rgb(t.panel))
            .border_1()
            .border_color(rgb(t.stroke))
            .shadow_lg();
        for (i, control) in s.controls().iter().enumerate() {
            let Some(neuron_core::Signal::Key(key)) = control.signal else { continue };
            let Some(cap) = layout(external, french).get(&key) else { continue };
            let name = key.name().unwrap_or_default();
            let guide = french.then(|| french_legend(name)).flatten();
            let label = guide.unwrap_or_else(|| legend(name, &control.native));
            let source = guide.map_or_else(|| control.name.clone(), |g| format!("{g} · Position US {}", control.name));
            let bound = s.visible_binding(i).is_some();
            let hint = if bound { format!("{source} → {}", s.visible_label(i)) } else { source };
            let selected = self.control_selected(i) && (self.page != Page::Test || s.trace.is_some());
            let ink = if bound { t.green } else { t.text };
            let font = (pitch * if label.chars().count() > 2 { 0.26 } else { 0.33 }).clamp(10., 16.);
            let fill = if selected { t.tint } else { t.raised };
            let stroke = if selected {
                t.accent
            } else if bound {
                t.green
            } else {
                t.stroke
            };
            let radius = px((pitch * 0.15).min(9.));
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
                .border_1()
                .border_color(rgb(stroke))
                .when(french && name == "enter", |cap| {
                    // The upper row overhangs the lower stem of ISO Return.
                    cap.group("iso-enter").rounded_tl_none().child(
                        div()
                            .id("iso-enter-wing")
                            .test_support()
                            .absolute()
                            .left(px(-pitch * 0.25 - 1.))
                            .top(px(-1.))
                            .w(px(pitch * 0.25 + 2.))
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
