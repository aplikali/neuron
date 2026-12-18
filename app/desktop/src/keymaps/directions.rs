//! Direction keys belong to a Neuron profile and layer. Keep this editor out of
//! the keypad's native transactions, including when opened from Disposition.
use super::*;
use neuron_core::{
    Cardinal::*,
    Diagonal::*,
    Signal,
    Signal::{Stick, StickDiagonal},
};

const POINTS: [Signal; 8] = [
    Stick(Up),
    StickDiagonal(UpRight),
    Stick(Right),
    StickDiagonal(DownRight),
    Stick(Down),
    StickDiagonal(DownLeft),
    Stick(Left),
    StickDiagonal(UpLeft),
];

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Directions {
    device: neuron_core::DeviceId,
    profile: String,
    original: Arc<neuron_core::Profile>,
    layer: usize,
    selected: usize,
    changes: std::collections::BTreeMap<usize, Option<Binding>>,
}

fn index(s: &Session, n: usize) -> Option<usize> {
    s.controls().iter().position(|c| c.signal == Some(POINTS[n]))
}

fn local(s: &Session, n: usize) -> Option<&Binding> {
    s.resolve(index(s, n)?, s.layer).filter(|(l, _)| *l == s.layer).map(|(_, a)| a)
}

impl Directions {
    pub(crate) fn changed(&self) -> bool {
        !self.changes.is_empty()
    }

    fn available(&self, studio: &Studio) -> bool {
        let s = &studio.session;
        studio.directions_available()
            && self.device == s.unit().id
            && self.layer == s.layer
            && studio.live.as_ref().is_some_and(|l| l.docs.id(s.profile) == self.profile)
            && self.original.as_ref() == s.profile()
    }
}

fn binding<'a>(s: &'a Session, draft: Option<&'a Directions>, n: usize) -> Option<&'a Binding> {
    let i = index(s, n)?;
    let layer = match draft.and_then(|d| d.changes.get(&n)) {
        Some(Some(a)) => return Some(a),
        Some(None) => s.layer.checked_sub(1)?,
        None => s.layer,
    };
    s.resolve(i, layer).map(|(_, a)| a)
}

fn legend(s: &Session, draft: Option<&Directions>, n: usize) -> String {
    if let Some(action) = binding(s, draft, n).filter(|a| **a != Binding::CombineDirections) {
        return s.action_label(action);
    }
    if let StickDiagonal(diagonal) = POINTS[n] {
        let axes = diagonal.axes().map(|axis| {
            let i = POINTS.iter().position(|p| *p == Stick(axis)).unwrap();
            binding(s, draft, i)
        });
        if axes.iter().any(Option::is_some) {
            return axes.into_iter().flatten().map(|a| s.action_label(a)).collect::<Vec<_>>().join(" + ");
        }
        return "Auto".into();
    }
    "—".into()
}

impl Studio {
    pub(super) fn directions_available(&self) -> bool {
        let s = &self.session;
        self.page == Page::Configure
            && !self.is_saving()
            && self.live.is_some()
            && s.stick_slot().is_some()
            && s.profiles.get(s.profile).and_then(|p| p.layers.get(s.layer)).is_some()
            && s.native_profiles().is_none_or(|p| p.shown().state == razer::Load::Ready)
            && (0..8).all(|n| index(s, n).is_some())
    }

    pub(super) fn choose_direction(&mut self, n: usize, w: &mut Window, cx: &mut Context<Self>) {
        if !self.directions_available() {
            return;
        }
        if let Some(Op::Directions(d)) = &mut self.modal {
            d.selected = n;
            return;
        }
        let s = &self.session;
        let draft = Directions {
            device: s.unit().id.clone(),
            profile: self.live.as_ref().unwrap().docs.id(s.profile).into(),
            original: Arc::new(s.profile().clone()),
            layer: s.layer,
            selected: n,
            changes: Default::default(),
        };
        self.open_op(Op::Directions(Box::new(draft)), w, cx);
    }

    pub(super) fn direction_action(&mut self, value: Option<Binding>) {
        let Some(Op::Directions(d)) = &mut self.modal else { return };
        if value == Some(Binding::CombineDirections)
            && (d.layer == 0 || !matches!(POINTS[d.selected], StickDiagonal(_)))
        {
            return;
        }
        if local(&self.session, d.selected) == value.as_ref() {
            d.changes.remove(&d.selected);
        } else {
            d.changes.insert(d.selected, value);
        }
    }

    fn apply_directions(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Op::Directions(d)) = &self.modal else { return };
        if d.changes.is_empty() || !d.available(self) {
            return;
        }
        let Some(live) = &mut self.live else { return };
        live.docs.change(&mut self.session, |s| {
            for (&n, action) in &d.changes {
                s.write(POINTS[n], action.clone());
            }
        });
        self.close_op(w, cx);
        self.set_workspace(false, cx);
        self.reconcile_list_focus();
    }

    pub(super) fn compass(&self, draft: Option<&Directions>, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let s = &self.session;
        let mut field = div().relative().flex_shrink_0().w(px(350.)).h(px(154.));
        let center = div()
            .absolute()
            .left(px(146.))
            .top(px(48.))
            .size(px(58.))
            .rounded_full()
            .bg(rgb(t.panel))
            .border_1()
            .border_color(rgb(t.stroke))
            .when_some(self.art.as_ref(), |el, art| el.child(img(art.stick.clone()).size_full()));
        field = field.child(center);
        for (n, (x, y)) in
            [(123., 0.), (239., 10.), (246., 60.), (239., 110.), (123., 120.), (7., 110.), (0., 60.), (7., 10.)]
                .into_iter()
                .enumerate()
        {
            let arrow = live::signal_name(POINTS[n]);
            let current = legend(s, draft, n);
            let name = &s.controls()[index(s, n).unwrap()].name;
            let hint = format!("{name} · {current}");
            let selected = draft.is_some_and(|d| d.selected == n);
            let changed = draft.is_some_and(|d| d.changes.contains_key(&n));
            let ink = if selected { t.bg } else { t.text };
            let inactive = s.stick_cardinal_only() && n % 2 == 1;
            field = field.child(
                button(("direction", n), hint.clone(), cx, move |studio, w, cx| studio.choose_direction(n, w, cx))
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(104.))
                    .h(px(34.))
                    .px(px(6.))
                    .gap(px(5.))
                    .aria_selected(selected)
                    .border_1()
                    .border_color(rgb(if selected {
                        t.text
                    } else if changed {
                        t.sub
                    } else {
                        t.stroke
                    }))
                    .when_else(
                        selected,
                        |d| d.bg(rgb(t.text)),
                        |d| d.bg(rgb(t.raised)).hover(move |d| d.bg(rgb(t.hover))),
                    )
                    .when(inactive && !selected, |d| d.opacity(0.55))
                    .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                    .child(bold(arrow, 16., if selected { ink } else { t.sub }))
                    .child(bold(current, 12., ink).min_w_0().truncate()),
            );
        }
        field
    }

    pub(crate) fn directions_panel(&self, d: &Directions, cx: &Context<Self>) -> Div {
        let s = &self.session;
        let t = self.theme;
        if !d.available(self) {
            return col()
                .gap(px(14.))
                .child(text("Le profil ou le pavé a changé. Rouvre les directions.", 13., t.sub))
                .child(self.back_to_keymaps(cx));
        }
        let n = d.selected;
        let current = binding(s, Some(d), n);
        let selected = match current {
            Some(Binding::Keys { keys }) if keys.len() == 1 => Some(keys[0]),
            _ => None,
        };
        let reset = if s.layer > 0 {
            "Hériter"
        } else if n % 2 == 1 {
            "Combiner"
        } else {
            "Effacer"
        };
        let name = s.controls()[index(s, n).unwrap()].name.clone();
        let hint = if n % 2 == 1 && s.stick_cardinal_only() {
            s.inactive_diagonals()
        } else if n % 2 == 1 && Binding::combines_directions(current) {
            "Auto · Les deux directions ensemble."
        } else {
            "Choisis une touche ci-dessous."
        };
        let shortcuts = row()
            .gap(px(6.))
            .child(
                button("direction-reset", reset, cx, |studio, _, _| studio.direction_action(None))
                    .h(px(29.))
                    .px(px(10.))
                    .bg(rgb(t.raised))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .child(bold(reset, 12., t.text)),
            )
            .when(s.layer > 0 && n % 2 == 1, |row| {
                row.child(
                    button("direction-combine", "Combiner les deux directions", cx, |studio, _, _| {
                        studio.direction_action(Some(Binding::CombineDirections))
                    })
                    .h(px(29.))
                    .px(px(10.))
                    .bg(rgb(t.raised))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .child(bold("Combiner", 12., t.text)),
                )
            })
            .child(
                button("direction-off", "Désactiver", cx, |studio, _, _| {
                    studio.direction_action(Some(Binding::Disabled))
                })
                .h(px(29.))
                .px(px(10.))
                .bg(rgb(t.raised))
                .hover(move |d| d.bg(rgb(t.hover)))
                .child(bold("Désactiver", 12., t.text)),
            );
        let info = col()
            .flex_1()
            .min_w_0()
            .gap(px(7.))
            .child(text(format!("{} · {}", s.profile().name, s.profile().layers[s.layer].name), 13., t.sub).truncate())
            .child(bold(format!("{name} · {}", legend(s, Some(d), n)), 16., t.text).truncate())
            .child(text(hint, 12., t.sub))
            .child(shortcuts);
        let count = d.changes.len();
        let status = match count {
            0 => "Toutes les dispositions · Sur ce Mac".into(),
            1 => "1 modification · Sur ce Mac".into(),
            _ => format!("{count} modifications · Sur ce Mac"),
        };
        col()
            .gap(px(10.))
            .child(row().gap(px(18.)).child(self.compass(Some(d), cx)).child(info))
            .child(line(t))
            .child(self.stick_keyboard(selected, true, cx))
            .child(line(t))
            .child(
                row()
                    .gap(px(10.))
                    .child(text(status, 12., t.sub))
                    .child(gap())
                    .child(
                        button("cancel-directions", "Annuler", cx, Self::close_op)
                            .h(px(35.))
                            .px(px(12.))
                            .hover(move |d| d.bg(rgb(t.hover)))
                            .child(bold("Annuler", 13., t.sub)),
                    )
                    .child(
                        button("apply-directions", "Modifier le brouillon", cx, Self::apply_directions)
                            .h(px(35.))
                            .px(px(14.))
                            .bg(rgb(t.text))
                            .when_else(count > 0, |d| d.hover(|h| h.opacity(0.88)), |d| d.opacity(0.4).cursor_default())
                            .child(bold("Modifier le brouillon", 13., t.bg)),
                    ),
            )
    }
}
