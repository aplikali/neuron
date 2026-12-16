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

    pub(super) fn mode_guide(&self, mode: StickMode) -> Div {
        let t = self.theme;
        let (title, hint) = match mode {
            StickMode::Analog => ("Analogique pur", "Le côté et l’orientation seront relus sur le pavé."),
            StickMode::FourWay => ("4 directions", "Haut, droite, bas et gauche. Les touches se règlent dans Synapse."),
            StickMode::EightWay => ("8 directions", "Les quatre diagonales peuvent être affectées dans Synapse."),
        };
        row()
            .h(px(180.))
            .gap(px(24.))
            .px(px(28.))
            .bg(rgb(t.bg))
            .rounded(px(12.))
            .child(diagram(mode, 112., t.green))
            .child(
                col()
                    .flex_1()
                    .gap(px(9.))
                    .child(bold(title, 16., t.text))
                    .child(text(hint, 13., t.sub))
                    .when(mode != StickMode::Analog, |d| {
                        d.child(text("Si le clic ne répond plus, vérifie son affectation dans Synapse.", 13., t.sub))
                    }),
            )
    }
}
