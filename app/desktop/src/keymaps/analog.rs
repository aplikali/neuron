//! The native stick's reference frame, independent of Neuron's local rotation.
use super::*;

fn directions(angle: Orientation) -> [&'static str; 4] {
    // Physical top, right, bottom and left, as labelled in Synapse.
    match angle {
        Orientation::Default => ["Haut", "Droite", "Bas", "Gauche"],
        Orientation::Rotated => ["Gauche", "Haut", "Droite", "Bas"],
    }
}

fn gamepad(side: StickSide, color: u32) -> Svg {
    let x = if side == StickSide::Left { 8 } else { 22 };
    let data = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 30 22" width="30" height="22">
      <path d="M10 4H20C25 3 26 5 27 10L28 16C28 20 25 21 22 18L19 15H11L8 18C5 21 2 20 2 16L3 10C4 5 5 3 10 4Z" fill="none" stroke="black" stroke-width="1.7"/>
      <circle cx="{x}" cy="10" r="3.1"/></svg>"#
    );
    svg().data(data.as_bytes()).w(px(23.)).h(px(17.)).text_color(rgb(color))
}

impl StickEdit {
    pub(super) fn supported(s: &Session) -> bool {
        // A no-op is not a valid edit. Check the alternative to the current assignment.
        let other = match s.keymaps().and_then(|m| m.stick.side) {
            Some(StickSide::Left) => StickSide::Right,
            Some(StickSide::Right) => StickSide::Left,
            None => return false,
        };
        Self::new(s, StickAction::Side(other)).is_some()
    }
}

impl Studio {
    fn orientation_guide(&self, angle: Orientation) -> impl IntoElement + use<> {
        let t = self.theme;
        let [top, right, bottom, left] = directions(angle);
        let label = |value: &'static str, x, y| {
            row()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(72.))
                .h(px(20.))
                .justify_center()
                .child(bold(value, 13., t.green))
        };
        let face = div()
            .absolute()
            .left(px(135.))
            .top(px(53.))
            .size(px(74.))
            .rounded_full()
            .bg(rgb(t.panel))
            .border_1()
            .border_color(rgb(t.stroke))
            .when_some(self.art.as_ref(), |el, art| el.child(img(art.stick.clone()).size_full()));
        row()
            .relative()
            .flex_shrink_0()
            .w(px(344.))
            .h(px(180.))
            .rounded(px(12.))
            .bg(rgb(t.bg))
            .id("stick-guide")
            .test_support()
            .aria_label(format!("Haut du pavé · {top}. Droite · {right}. Bas · {bottom}. Gauche · {left}."))
            .child(face)
            .child(
                svg()
                    .data(include_bytes!("../../assets/stick-guide.svg").as_slice())
                    .size_full()
                    .text_color(rgb(t.sub)),
            )
            .child(label(top, 136., 8.))
            .child(label(right, 269., 80.))
            .child(label(bottom, 136., 152.))
            .child(label(left, 3., 80.))
    }

    fn stick_options(
        &self,
        options: [(&'static str, &'static str, StickAction); 2],
        shown: StickSettings,
        cx: &Context<Self>,
    ) -> Div {
        let t = self.theme;
        let mut list = row().w_full().p(px(3.)).gap(px(3.)).rounded(px(11.)).bg(rgb(t.bg));
        for (id, label, choice) in options {
            let on = match choice {
                StickAction::Keymap(_) | StickAction::Mode(_) | StickAction::Click { .. } => unreachable!(),
                StickAction::Side(side) => shown.side == Some(side),
                StickAction::Orientation(turn) => shown.orientation == Some(turn),
            };
            let draft = StickEdit::new(&self.session, choice);
            let ink = if on { t.bg } else { t.sub };
            list = list.child(
                button(id, label, cx, move |studio, w, cx| {
                    if on {
                        return;
                    }
                    studio.preview_stick(draft.clone(), w, cx);
                })
                .aria_selected(on)
                .flex_1()
                .gap(px(6.))
                .h(px(33.))
                .when_else(on, |b| b.cursor_default().bg(rgb(t.green)), |b| b.hover(move |h| h.bg(rgb(t.hover))))
                .child(match choice {
                    StickAction::Keymap(_) | StickAction::Mode(_) | StickAction::Click { .. } => unreachable!(),
                    StickAction::Side(side) => gamepad(side, ink),
                    StickAction::Orientation(Orientation::Default) => icon("arrow-up", 15., ink),
                    StickAction::Orientation(Orientation::Rotated) => icon("rotate-ccw", 15., ink),
                })
                .child(bold(label, 13., ink)),
            );
        }
        list
    }

    pub(super) fn analog_controls(&self, stick: StickSettings, draft: Option<&StickEdit>, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let shown = draft.map_or(stick, |d| d.change.after());
        let editing_side = draft.map(|d| matches!(d.change.edit, StickAction::Side(_)));
        let group = |name, choices, disabled| {
            col()
                .gap(px(7.))
                .child(bold(name, 13., t.sub))
                .child(self.stick_options(choices, shown, cx))
                .when(disabled, |g| g.opacity(0.5).relative().child(div().absolute().inset_0().occlude()))
        };
        let side = group(
            "Affectation du stick",
            [
                ("stick-left", "Stick gauche", StickAction::Side(StickSide::Left)),
                ("stick-right", "Stick droit", StickAction::Side(StickSide::Right)),
            ],
            editing_side == Some(false),
        );
        let turn = group(
            "Orientation",
            [
                ("stick-default", "Par défaut", StickAction::Orientation(Orientation::Default)),
                ("stick-rotated", "Pivoté", StickAction::Orientation(Orientation::Rotated)),
            ],
            editing_side == Some(true),
        );
        row()
            .gap(px(22.))
            .child(col().flex_1().gap(px(20.)).child(side).child(turn))
            .when_some(shown.orientation, |d, angle| d.child(self.orientation_guide(angle)))
    }

    pub(super) fn stick_confirmation(&self, draft: &StickEdit, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let available = draft.available(&self.session);
        let hint = if !available {
            "Le pavé ou ses réglages ont changé. Annule puis actualise avec ⌘R."
        } else if matches!(draft.change.edit, StickAction::Keymap(_)) {
            "Les brouillons restent associés à leur disposition."
        } else if matches!(draft.change.edit, StickAction::Click { .. }) {
            "Seul le clic sur la couche Standard sera modifié."
        } else if matches!(draft.change.edit, StickAction::Mode(_)) {
            "Le clic et les directions peuvent changer de comportement."
        } else if matches!(draft.change.edit, StickAction::Side(_)) {
            "Ce choix pourrait aussi modifier les autres dispositions de ce profil."
        } else {
            "La rotation dans Neuron reste inchangée."
        };
        col()
            .min_h(px(64.))
            .gap(px(8.))
            .child(
                row()
                    .gap(px(10.))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(3.))
                            .child(bold(draft.summary(), 14., t.text))
                            .child(text(hint, 12., t.sub)),
                    )
                    .child(
                        button("cancel-op", "Annuler", cx, |s, w, cx| s.open_op(Op::TartarusKeymaps, w, cx))
                            .h(px(35.))
                            .px(px(12.))
                            .hover(move |d| d.bg(rgb(t.hover)))
                            .child(bold("Annuler", 13., t.sub)),
                    )
                    .child(
                        button("confirm-op", "Écrire sur le pavé", cx, Self::confirm_op)
                            .h(px(35.))
                            .px(px(14.))
                            .bg(rgb(t.text))
                            .when_else(available, |d| d.hover(|h| h.opacity(0.88)), |d| d.opacity(0.4).cursor_default())
                            .child(bold("Écrire sur le pavé", 13., t.bg)),
                    ),
            )
            .when(available, |d| {
                d.child(text(
                    "Sauvegarde sur ce Mac avant écriture. Ne change ni de profil ni de disposition.",
                    12.,
                    t.sub,
                ))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{Orientation, directions};
    #[test]
    fn guide_labels_physical_edges_clockwise_from_the_top() {
        assert_eq!(directions(Orientation::Default), ["Haut", "Droite", "Bas", "Gauche"]);
        assert_eq!(directions(Orientation::Rotated), ["Gauche", "Haut", "Droite", "Bas"]);
    }
}
