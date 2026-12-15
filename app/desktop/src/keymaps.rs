//! Inspect only the active hardware profile. The physical selector remains in control.
use super::*;
use gpui_kit::base::TestSupportExt;
use neuron_devices::razer::tartarus::{Keymaps, StickMode, indicators};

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
        let mode = match s.keymaps().and_then(|m| m.stick) {
            Some(StickMode::Analog) => "Stick · Analogique pur",
            Some(StickMode::FourWay) => "Stick · 4 directions",
            Some(StickMode::EightWay) => "Stick · 8 directions",
            None => "Stick · Mode inconnu",
        };
        panel = panel.child(line(t)).child(section(mode,t))
            .child(text("Si le clic ne répond pas, vérifie dans Synapse qu’il n’est pas désactivé. Neuron attend le clic du stick droit (XInput).",13.,t.text).line_height(px(19.)))
            .child(text("Sauvegarde le profil dans Synapse, puis essaie Personnaliser → Stick → Analogique pur sur la disposition concernée. Évite de réinitialiser le profil entier.",13.,t.sub).line_height(px(19.)));
        if !s.profiles.is_empty()
            && s.device_ready()
            && s.native_profiles().is_some_and(|p| p.shown().state == razer::Load::Ready)
            && let Some(i) = s.controls().iter().position(|c| c.id.0 == "stick_click")
        {
            panel = panel.child(
                row().justify_end().child(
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
                ),
            );
        }
        panel
    }
}
