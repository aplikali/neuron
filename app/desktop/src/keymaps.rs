//! Inspect the active keymap and compare stored stick settings without switching profiles.
use super::*;
use gpui_kit::base::TestSupportExt;
use neuron_devices::razer::tartarus::{Keymaps, Orientation, StickMode, StickSettings, StickSide, indicators};

#[derive(Clone, PartialEq, Eq)]
pub enum Comparison {
    Loading(u64),
    Ready(Vec<StickSettings>),
    Failed,
}

fn labels(stick: StickSettings) -> (&'static str, &'static str, &'static str) {
    let side = match stick.side {
        Some(StickSide::Left) => "Gauche",
        Some(StickSide::Right) => "Droit",
        None => "Inconnue",
    };
    let orientation = match stick.orientation {
        Some(Orientation::Default) => "Par défaut",
        Some(Orientation::Rotated) => "Pivoté",
        None => "Inconnue",
    };
    match stick.mode {
        Some(StickMode::Analog) => ("Analogique pur", side, orientation),
        Some(StickMode::FourWay) => ("4 directions", "—", "—"),
        Some(StickMode::EightWay) => ("8 directions", "—", "—"),
        None => ("Inconnu", "Inconnue", "Inconnue"),
    }
}

fn indicator_label(n: u8) -> String {
    let colors = indicators(n)
        .unwrap_or_default()
        .into_iter()
        .zip(["orange", "vert", "bleu"])
        .filter_map(|(on, color)| on.then_some(color))
        .collect::<Vec<_>>();
    if colors.is_empty() { "Voyants éteints".into() } else { colors.join(", ") }
}

fn lights(n: u8, t: Palette) -> Div {
    let mut dots = row().gap(px(4.)).flex_shrink_0();
    if let Some(on) = indicators(n) {
        for (lit, color) in on.into_iter().zip([0xffa525, 0x53c36b, 0x488eff]) {
            dots = dots.child(dot(if lit { color } else { t.stroke }).size(px(8.)));
        }
    }
    dots
}

impl Session {
    pub fn keymaps(&self) -> Option<&Keymaps> {
        self.units.get(self.slot)?.reading.as_ref()?.keymaps.as_ref()
    }
}

impl Studio {
    pub fn disposition(&self, id: &'static str, cx: &Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let maps = self.session.keymaps();
        let label = maps.map_or("Disposition inconnue".into(), |m| format!("Disposition {}", m.active));
        button(id, format!("{label} · Voir les dispositions et le stick"), cx, |s, w, cx| {
            s.open_op(editor::Op::TartarusKeymaps, w, cx)
        })
        .justify_start()
        .w_full()
        .h(px(36.))
        .px(px(10.))
        .bg(rgb(t.raised))
        .hover(move |d| d.bg(rgb(t.hover)))
        .when_some(maps, |d, m| d.child(lights(m.active, t)))
        .child(bold(label, 12., t.text))
        .when_some(maps, |d, m| {
            let name = m.names.iter().find(|(n, _)| *n == m.active).map(|(_, name)| name.clone()).unwrap_or_default();
            d.child(text(name, 12., t.sub).min_w_0().truncate())
        })
        .child(gap())
        .child(icon("chevron-right", 14., t.dim))
    }

    pub fn keymaps_panel(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let s = &self.session;
        let mut panel = col().gap(px(12.));
        if let Some(maps) = s.keymaps() {
            let active = s.unit().reading.as_ref().and_then(|r| r.active).unwrap_or_default();
            panel = panel.child(text(format!("Profil actif {active}  ·  Disposition {}", maps.active), 13., t.sub));
            let mut rows = col().gap(px(6.));
            for pair in maps.names.chunks(2) {
                let mut cards = row().gap(px(8.));
                for (n, name) in pair {
                    let on = *n == maps.active;
                    let dirty = s.drafts.get(&(s.unit().id.clone(), active, Some(*n))).is_some_and(|d| d.count() > 0);
                    let name = if name.is_empty() { "Sans nom" } else { name };
                    cards = cards.child(
                        row()
                            .id(("keymap", usize::from(*n)))
                            .test_support()
                            .aria_label(format!("Disposition {n} · {name} · {}", indicator_label(*n)))
                            .aria_selected(on)
                            .flex_1()
                            .min_w_0()
                            .h(px(40.))
                            .rounded(px(9.))
                            .px(px(11.))
                            .gap(px(9.))
                            .border_1()
                            .border_color(rgb(if on { t.green } else { t.stroke }))
                            .when(on, |d| d.bg(rgb(t.tint)))
                            .child(bold(n.to_string(), 13., t.sub).w(px(10.)))
                            .child(lights(*n, t))
                            .child(text(name.to_owned(), 13., t.text).min_w_0().truncate())
                            .child(gap())
                            .when(dirty, |d| d.child(dot(t.accent)))
                            .when(on, |d| d.child(icon("check", 15., t.green))),
                    );
                }
                rows = rows.child(cards);
            }
            panel = panel.child(rows)
                .child(text("Si le bouton du milieu près du stick a gardé sa fonction d’origine, il change de disposition. Ferme ce panneau puis actualise avec ⌘R.",13.,t.sub).line_height(px(19.)));
        }
        if let Some(reason) = s.keypad_blocked() {
            panel = panel.child(text(reason, 13., t.text));
        }
        let stick = s.keymaps().map(|m| m.stick).unwrap_or_default();
        let (mode, side, orientation) = labels(stick);
        let mut heading = row().gap(px(8.)).child(section("Stick", t)).child(gap());
        if self.live.as_ref().is_some_and(|l| l.reader.is_some()) && s.device_ready() {
            heading = heading.child(
                button("observe-stick", "Observer le stick en direct", cx, Self::observe_stick)
                    .h(px(23.))
                    .px(px(6.))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .child(dot(t.green))
                    .child(bold("En direct", 12., t.sub)),
            );
        }
        if s.stick_slot().is_some() {
            heading = heading.child(self.tune_stick_button("keymap-tune-stick", cx));
        }
        panel = panel.child(line(t)).child(heading);
        let description = if stick.mode == Some(StickMode::Analog) {
            format!("{mode}  ·  Affectation : {side}  ·  Orientation : {orientation}")
        } else if stick.mode.is_none() {
            "Mode inconnu".to_owned()
        } else {
            mode.to_owned()
        };
        panel = panel.child(bold(description,13.,t.text))
            .child(text("Si le clic ne répond pas, vérifie son affectation dans Synapse. Sauvegarde le profil avant d’essayer le mode Analogique pur, sans le réinitialiser.",13.,t.sub).line_height(px(19.)));
        let mut actions = row();
        if self.live.is_some() && s.device_ready() && s.keymaps().is_some() && !s.unit().id.0.contains('@') {
            actions = actions.child(
                button("compare-sticks", "Comparer les profils", cx, Self::compare_sticks)
                    .h(px(34.))
                    .px(px(12.))
                    .bg(rgb(t.raised))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .child(bold("Comparer les profils", 13., t.text)),
            );
        }
        if !s.profiles.is_empty()
            && s.device_ready()
            && s.native_profiles().is_some_and(|p| p.shown().state == razer::Load::Ready)
            && let Some(i) = s.controls().iter().position(|c| c.id.0 == "stick_click")
        {
            actions = actions.child(gap()).child(
                button("bind-stick", "Affecter le clic dans Neuron", cx, move |studio, w, cx| {
                    studio.close_op(w, cx);
                    studio.set_workspace(false, cx);
                    studio.pick_control(i, w, cx);
                })
                .h(px(34.))
                .px(px(12.))
                .bg(rgb(t.text))
                .hover(|d| d.opacity(0.9))
                .child(bold("Affecter le clic dans Neuron", 13., t.bg)),
            );
        }
        panel.child(actions)
    }
}

impl Studio {
    fn compare_sticks(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let s = &self.session;
        let (Some(live), Some(maps)) = (&mut self.live, s.keymaps()) else { return };
        let unit = s.unit();
        let Some(reading) = &unit.reading else { return };
        let Some(active) = reading.active else { return };
        let (id, address, keymap) = (unit.id.0.clone(), reading.address.clone(), maps.active);
        live.preview_token += 1;
        let token = live.preview_token;
        let reader = live.reader.clone();
        self.open_op(editor::Op::TartarusSticks(Comparison::Loading(token)), w, cx);
        // Snapshot and interaction fixtures supply the completion without a transport.
        let Some(reader) = reader else { return };
        let task = cx.background_spawn(async move { reader.tartarus_sticks(&id, &address, active, keymap) });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |studio, cx| {
                studio.finish_comparison(token, result, cx);
            });
        })
        .detach();
    }

    pub(super) fn finish_comparison(
        &mut self,
        token: u64,
        result: Result<Vec<StickSettings>, String>,
        cx: &mut Context<Self>,
    ) {
        if self.modal == Some(editor::Op::TartarusSticks(Comparison::Loading(token))) {
            self.modal = Some(editor::Op::TartarusSticks(result.map_or(Comparison::Failed, Comparison::Ready)));
            cx.notify();
        }
    }

    pub fn sticks_panel(&self, data: &Comparison, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let mut panel = col().gap(px(14.));
        panel = match data {
            Comparison::Loading(_) => panel.child(text("Lecture des profils du pavé…", 13., t.sub)),
            Comparison::Failed => {
                panel.child(text("Lecture impossible. Ferme ce panneau puis actualise le pavé avec ⌘R.", 13., t.text))
            }
            Comparison::Ready(settings) => {
                let active = self.session.unit().reading.as_ref().and_then(|r| r.active);
                let mut table = col().gap(px(5.)).child(
                    row()
                        .px(px(12.))
                        .h(px(26.))
                        .child(bold("Profil", 12., t.sub).flex_1())
                        .child(bold("Mode", 12., t.sub).w(px(136.)))
                        .child(bold("Affectation", 12., t.sub).w(px(112.)))
                        .child(bold("Orientation", 12., t.sub).w(px(100.))),
                );
                for &stick in settings {
                    let n = stick.profile;
                    let on = Some(n) == active;
                    let (mode, side, orientation) = labels(stick);
                    table = table.child(
                        row()
                            .id(("stick-profile", usize::from(n)))
                            .test_support()
                            .aria_label(format!("Profil {n} · {mode} · {side} · {orientation}"))
                            .aria_selected(on)
                            .px(px(11.))
                            .h(px(44.))
                            .rounded(px(9.))
                            .border_1()
                            .border_color(rgb(if on { t.green } else { t.stroke }))
                            .when(on, |d| d.bg(rgb(t.tint)))
                            .child(
                                row()
                                    .flex_1()
                                    .gap(px(8.))
                                    .child(bold(format!("Profil {n}"), 13., t.text))
                                    .when(on, |d| d.child(text("Actif", 12., t.green))),
                            )
                            .child(text(mode, 13., t.text).w(px(136.)))
                            .child(text(side, 13., t.text).w(px(112.)))
                            .child(text(orientation, 13., t.text).w(px(100.))),
                    );
                }
                panel.child(table).child(
                    text(
                        "L’affectation et l’orientation s’appliquent en mode analogique pur. Après un changement sur le pavé, ferme ce panneau et actualise avec ⌘R.",
                        13.,
                        t.sub,
                    )
                    .line_height(px(19.)),
                )
            }
        };
        panel.child(line(t)).child(self.back_to_keymaps(cx))
    }

    pub fn back_to_keymaps(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        row().child(
            button("back-keymaps", "Retour aux dispositions", cx, |s, w, cx| {
                s.open_op(editor::Op::TartarusKeymaps, w, cx)
            })
            .h(px(34.))
            .px(px(12.))
            .bg(rgb(t.raised))
            .hover(move |d| d.bg(rgb(t.hover)))
            .child(icon("chevron-left", 14., t.sub))
            .child(bold("Retour aux dispositions", 13., t.text)),
        )
    }
}
