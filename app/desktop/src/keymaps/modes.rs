//! The native input mode is independent of Neuron's local diagonal policy.
use super::*;

fn diagram(mode: StickMode, size: f32, ink: u32) -> Svg {
    let count = match mode {
        StickMode::Analog => 0,
        StickMode::FourWay => 4,
        StickMode::EightWay => 8,
    };
    let mut shapes = String::from(r#"<circle cx="24" cy="24" r="4" fill="black"/>"#);
    if count == 0 {
        shapes.push_str(r#"<circle cx="24" cy="24" r="19"/>"#);
    }
    for i in 0..count {
        shapes
            .push_str(&format!(r#"<path transform="rotate({} 24 24)" d="M24 15V4M19 9L24 4L29 9"/>"#, i * 360 / count));
    }
    let width = if size < 30. { 3.5 } else { 1.5 };
    let data = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 48 48" fill="none" stroke="black" stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round">{shapes}</svg>"#
    );
    svg().data(data.as_bytes()).size(px(size)).text_color(rgb(ink))
}

const ROWS: &[&str] = &[
    "escape f1 f2 f3 f4 f5 f6 f7 f8 f9 f10 f11 f12",
    "f13 f14 f15 f16 f17 f18 f19 f20 f21 f22 f23 f24",
    "grave 1 2 3 4 5 6 7 8 9 0 minus equal backspace",
    "tab q w e r t y u i o p left_bracket right_bracket backslash",
    "caps_lock a s d f g h j k l semicolon quote enter",
    "z x c v b n m comma period slash up",
    "home page_up page_down end delete space left down right",
    "intl_backslash insert print_screen scroll_lock pause num_lock num_slash num_asterisk num_minus num_plus num_equal",
    "num_0 num_1 num_2 num_3 num_4 num_5 num_6 num_7 num_8 num_9 num_period num_enter",
];

fn keycap(name: &str, key: Key) -> String {
    match name {
        "intl_backslash" => "ISO".into(),
        "insert" => "Ins".into(),
        "print_screen" => "Impr.".into(),
        "scroll_lock" => "Défil.".into(),
        "pause" => "Pause".into(),
        "num_lock" => "Verr.".into(),
        "num_slash" => "÷".into(),
        "num_asterisk" => "×".into(),
        "num_minus" => "−".into(),
        "num_plus" => "+".into(),
        "num_equal" => "=".into(),
        "num_period" => "N .".into(),
        "num_enter" => "N ↩".into(),
        _ if name.starts_with("num_") => format!("N {}", &name[4..]),
        _ => model::key_label(key),
    }
}

impl Studio {
    pub(super) fn preview_stick(&mut self, choice: Option<StickEdit>, w: &mut Window, cx: &mut Context<Self>) {
        match &self.modal {
            Some(Op::TartarusKeymaps) => {}
            Some(Op::EditStick(old)) if old.available(&self.session) => {}
            _ => return,
        }
        match choice {
            Some(edit) if edit.available(&self.session) => self.open_op(Op::EditStick(edit), w, cx),
            None => self.open_op(Op::TartarusKeymaps, w, cx),
            _ => {}
        }
    }

    pub(super) fn mode_options(&self, shown: StickMode, enabled: bool, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let mut bar = row().rounded(px(10.)).p(px(3.)).gap(px(2.)).bg(rgb(t.bg));
        for (id, label, mode) in [
            ("mode-analog", "Analogique pur", StickMode::Analog),
            ("mode-four", "4 directions", StickMode::FourWay),
            ("mode-eight", "8 directions", StickMode::EightWay),
        ] {
            let selected = shown == mode;
            let ink = if selected { t.bg } else { t.sub };
            let choice = StickEdit::new(&self.session, StickAction::Mode(mode));
            bar = bar.child(
                button(id, label, cx, move |s, w, cx| {
                    if enabled && !selected {
                        s.preview_stick(choice.clone(), w, cx);
                    }
                })
                .aria_selected(selected)
                .h(px(26.))
                .gap(px(5.))
                .px(px(6.))
                .when(selected, |d| d.bg(rgb(t.green)))
                .when_else(enabled && !selected, |d| d.hover(move |h| h.bg(rgb(t.hover))), |d| d.cursor_default())
                .child(diagram(mode, 16., ink))
                .child(bold(label, 12., ink)),
            );
        }
        bar.when(!enabled, |d| d.opacity(0.55))
    }

    pub(super) fn mode_guide(&self, mode: StickMode, action: Option<StickAction>, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let mut info = col().flex_1().min_w_0().gap(px(8.));
        if matches!(action, Some(StickAction::Mode(_))) {
            info = info.child(bold("Aperçu du mode", 15., t.text)).child(text(
                "Le mode du stick sera relu après le changement.",
                13.,
                t.sub,
            ));
        } else {
            let click = self.session.keymaps().and_then(|m| m.click);
            let shown = match action {
                Some(StickAction::Click { to, .. }) => Some(to),
                _ => click,
            };
            let editable = mode == StickMode::EightWay
                && click.is_some()
                && action.is_none()
                && self.session.stick_slot() == Some(1)
                && self.session.keypad_blocked().is_none()
                && self.session.unit().reading.as_ref().is_some_and(|r| r.supports_stick_edit);
            let label = shown.map(model::key_label).unwrap_or_else(|| "Lecture indisponible".into());
            if action.is_none() && self.directions_available() {
                let s = &self.session;
                info = info
                    .child(section("Directions · Neuron", t))
                    .child(
                        bold(format!("{} · {}", s.profile().name, s.profile().layers[s.layer].name), 13., t.text)
                            .truncate(),
                    )
                    .child(line(t));
            }
            info = info.child(section("Sur le pavé · Standard", t)).child(
                button("center-key", "Clic du stick", cx, move |s, w, cx| {
                    if editable {
                        s.open_op(Op::CenterKey, w, cx);
                    }
                })
                .w_full()
                .h(px(42.))
                .px(px(12.))
                .bg(rgb(t.raised))
                .child(bold("Clic du stick", 14., t.text))
                .child(gap())
                .child(bold(label, 14., if shown.is_some() { t.green } else { t.sub }))
                .when_else(
                    editable,
                    |d| d.hover(move |d| d.bg(rgb(t.hover))).child(icon("pen-line", 15., t.sub)),
                    |d| d.cursor_default(),
                ),
            );
        }
        row()
            .h(px(180.))
            .gap(px(18.))
            .px(px(12.))
            .bg(rgb(t.bg))
            .rounded(px(12.))
            .when_else(
                action.is_none() && self.directions_available(),
                |el| el.child(self.compass(None, cx)),
                |el| el.child(diagram(mode, 116., t.green)),
            )
            .child(info)
    }

    pub(super) fn stick_keyboard(&self, from: Option<Key>, local: bool, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let mut grid = col().gap(px(if local { 4. } else { 6. }));
        // On-screen HID positions also work when macOS reserves a function key.
        for keys in ROWS {
            let mut strip = row().justify_center().gap(px(5.));
            for name in keys.split_whitespace() {
                let to = Key::from_name(name).expect("known keyboard position");
                let label = keycap(name, to);
                let choice = if local {
                    None
                } else {
                    from.and_then(|from| StickEdit::new(&self.session, StickAction::Click { from, to }))
                };
                let selected = from == Some(to);
                let width = match name {
                    "space" => 190.,
                    "enter" => 84.,
                    "scroll_lock" | "print_screen" | "pause" | "num_lock" => 61.,
                    _ => 39.,
                };
                strip = strip.child(
                    button(
                        (if local { "direction-position" } else { "center-position" }, usize::from(to.usage())),
                        model::key_label(to),
                        cx,
                        move |studio, w, cx| {
                            if local {
                                studio.direction_action(Some(Binding::keys(&[to])));
                            } else if let Some(edit) = &choice
                                && edit.available(&studio.session)
                            {
                                studio.open_op(Op::EditStick(edit.clone()), w, cx);
                            }
                        },
                    )
                    .w(px(width))
                    .h(px(if local { 28. } else { 34. }))
                    .aria_selected(selected)
                    .when_else(
                        selected,
                        |d| d.bg(rgb(t.green)).cursor_default(),
                        |d| d.bg(rgb(t.raised)).hover(move |d| d.bg(rgb(t.hover))),
                    )
                    .child(bold(label, 13., if selected { t.bg } else { t.text })),
                );
            }
            grid = grid.child(strip);
        }
        grid
    }

    pub(crate) fn center_keyboard(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let s = &self.session;
        let Some(maps) = s.keymaps() else { return self.back_to_keymaps(cx) };
        let Some(from) = maps.click else { return self.back_to_keymaps(cx) };
        if maps.stick.mode != Some(StickMode::EightWay) || s.stick_slot() != Some(1) || s.keypad_blocked().is_some() {
            return self.back_to_keymaps(cx);
        }
        col()
            .gap(px(16.))
            .child(
                row()
                    .child(bold(format!("Profil 1 · Disposition {}", maps.active), 14., t.text))
                    .child(gap())
                    .child(text(format!("Touche actuelle · {}", model::key_label(from)), 13., t.green)),
            )
            .child(self.stick_keyboard(Some(from), false, cx))
            .child(text("Choisis une position du clavier pour prévisualiser le changement.", 13., t.sub))
            .child(line(t))
            .child(self.back_to_keymaps(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{Key, ROWS};
    #[test]
    fn every_readable_center_key_can_be_restored() {
        let keys: Vec<_> =
            ROWS.iter().flat_map(|row| row.split_whitespace()).map(|name| Key::from_name(name).unwrap()).collect();
        for usage in 0..=u8::MAX {
            let key = Key(u16::from(usage));
            let selectable = keys.iter().filter(|&&k| k == key).count();
            assert_eq!(selectable, usize::from(key.name().is_some() && !key.is_modifier()), "{key}");
        }
    }
}
