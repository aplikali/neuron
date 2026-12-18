//! Choose a keymap or edit one stick setting on the active profile.
mod analog;
mod directions;
pub(crate) use directions::Directions;
mod modes;
pub(crate) use modes::diagram;

use super::*;
use editor::Op;
use gpui_kit::base::TestSupportExt;
use neuron_devices::razer::tartarus::{
    Keymaps, Orientation, StickAction, StickChange, StickMode, StickSettings, StickSide, indicators,
};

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

#[derive(Clone, PartialEq, Eq)]
pub struct StickEdit {
    id: neuron_core::DeviceId,
    address: String,
    pub change: StickChange,
}

impl StickEdit {
    fn new(s: &Session, edit: StickAction) -> Option<Self> {
        let profile = s.stick_slot()?;
        let reading = s.unit().reading.as_ref()?;
        let maps = s.keymaps()?;
        let change = StickChange { profile, keymap: maps.active, before: maps.stick, edit };
        if !reading.supports_stick_edit || s.keypad_blocked().is_some() || !change.matches(profile, maps) {
            return None;
        }
        Some(Self { id: s.unit().id.clone(), address: reading.address.clone(), change })
    }

    pub fn available(&self, s: &Session) -> bool {
        Self::new(s, self.change.edit).as_ref() == Some(self)
    }

    pub fn summary(&self) -> String {
        let (mode, side, orientation) = labels(self.change.before);
        let (new_mode, new_side, new_orientation) = labels(self.change.after());
        match self.change.edit {
            StickAction::Keymap(k) => format!("Disposition {} → {k}", self.change.keymap),
            StickAction::Click { from, to } => {
                format!("Clic du stick · {} → {}", model::key_label(from), model::key_label(to))
            }
            StickAction::Mode(_) => format!("{mode} → {new_mode}"),
            StickAction::Side(_) => format!("Affectation du stick · {side} → {new_side}"),
            StickAction::Orientation(_) => format!("Orientation · {orientation} → {new_orientation}"),
        }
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

    // Keep a refresh on the selected USB port. A bare model ID would scan every twin.
    fn keymap_address(&self) -> Option<&str> {
        let unit = self.session.units.get(self.session.slot)?;
        let address = unit.reading.as_ref()?.address.as_str();
        let (_, Some(_)) = neuron_io::units::split_address(address)? else { return None };
        (unit.kind == Device::TartarusV2 && self.session.device_ready() && self.live.is_some()).then_some(address)
    }

    pub(super) fn refresh_keymaps(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.modal != Some(Op::TartarusKeymaps) || self.is_saving() {
            return;
        }
        let Some(address) = self.keymap_address().map(str::to_owned) else { return };
        let Some(live) = &mut self.live else { return };
        if live.busy {
            return;
        }
        // Only this explicit read can update the panel. Normal inventory events stay deferred.
        live.busy = true;
        self.modal = Some(Op::ReadingKeymaps(live.docs.epoch));
        cx.notify();
        // Interaction tests supply the result without starting a transport.
        if cfg!(test) {
            return;
        }
        let Some(reader) = live.reader.clone() else {
            live.busy = false;
            self.modal = Some(Op::Error("Le moteur est indisponible.".into()));
            return;
        };
        let task = cx.background_spawn(async move {
            if !neuron_io::input::input_monitoring_granted() {
                return Err("Autorise Neuron dans Surveillance de l’entrée, puis relance l’app.");
            }
            Ok(reader.refresh_device(Some(&address)))
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |studio, cx| studio.finish_keymaps(result, cx));
        })
        .detach();
    }

    pub(super) fn finish_keymaps(
        &mut self,
        result: Result<neuron_runtime::Inventory, &'static str>,
        cx: &mut Context<Self>,
    ) {
        let Some(live) = &mut self.live else { return };
        live.busy = false;
        cx.notify();
        // Escape or a new dialog can overtake the read. Never reopen it or disturb a draft.
        let Some(Op::ReadingKeymaps(epoch)) = self.modal else {
            self.inventory_changed(cx);
            return;
        };
        // A newer save takes priority, just as it does for a full inventory read.
        if epoch != live.docs.epoch {
            self.modal = Some(Op::TartarusKeymaps);
            self.inventory_changed(cx);
            return;
        }
        let inventory = match result {
            Ok(inventory) => inventory,
            Err(error) => {
                self.modal = Some(Op::Error(error.into()));
                return;
            }
        };
        let same_pad = self.keymap_address().is_some_and(|address| {
            inventory
                .devices
                .iter()
                .any(|d| d.id == self.session.unit().id.0 && d.address() == address && d.error.is_none() && !d.asleep)
        });
        self.modal = Some(if same_pad {
            Op::TartarusKeymaps
        } else {
            Op::Error(
                "Pavé indisponible ou remplacé. Vérifie la connexion, ferme ce message puis actualise avec ⌘R.".into(),
            )
        });
        self.apply_inventory(inventory, cx);
    }

    pub fn keymaps_panel(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let s = &self.session;
        let draft = match &self.modal {
            Some(Op::EditStick(draft)) => Some(draft),
            _ => None,
        };
        let action = draft.map(|d| d.change.edit);
        let picking = match action {
            Some(StickAction::Keymap(k)) => Some(k),
            _ => None,
        };
        let mut panel = col().gap(px(12.));
        let active = s.unit().reading.as_ref().and_then(|r| r.active);
        let targeted = self.keymap_address().is_some();
        let header = row().h(px(26.));
        let mut header = if let Some(edit) = draft {
            header
                .gap(px(10.))
                .child(text(s.unit().name.clone(), 13., t.sub).min_w_0().truncate())
                .child(
                    bold(format!("Profil {} · Disposition {}", edit.change.profile, edit.change.keymap), 13., t.text)
                        .flex_shrink_0(),
                )
                .child(gap())
                .child(bold("Aperçu", 13., t.text))
        } else {
            let label = match (active, s.keymaps()) {
                (Some(n), Some(maps)) => format!("Profil actif {n}  ·  Disposition {}", maps.active),
                (Some(n), None) => format!("Profil actif {n}"),
                (None, _) => "Profil actif inconnu".to_owned(),
            };
            header.child(text(label, 13., t.sub))
        };
        if draft.is_none() && targeted {
            let help =
                div()
                    .id("keymap-help")
                    .aria_label("Changer de disposition")
                    .child(icon("circle-question-mark", 15., t.sub))
                    .tooltip(|w, cx| {
                        Tooltip::new(concat!(
                        "Le bouton du milieu près du stick change de disposition s’il a gardé sa fonction d’origine. ",
                        "Actualise ensuite avec ⌘R."
                    )).max_w(px(310.)).build(w, cx)
                    });
            header = header.gap(px(7.)).child(help).child(gap());
            if self.live.as_ref().is_some_and(|l| l.busy) {
                let label = if matches!(self.modal, Some(Op::ReadingKeymaps(_))) {
                    "Lecture du pavé…"
                } else {
                    "Analyse en cours…"
                };
                header = header.child(text(label, 12., t.sub));
            } else {
                header = header.child(
                    button("refresh-keymaps", "Actualiser le pavé", cx, Self::refresh_keymaps)
                        .h(px(26.))
                        .px(px(7.))
                        .hover(move |d| d.bg(rgb(t.hover)))
                        .child(icon("refresh-cw", 13., t.sub))
                        .child(bold("Actualiser", 12., t.sub))
                        .child(text("⌘R", 12., t.dim)),
                );
            }
        }
        panel = panel.child(header);
        if let (Some(maps), Some(active)) = (s.keymaps(), active) {
            let mut rows = col().gap(px(6.));
            for pair in maps.names.chunks(2) {
                let mut cards = row().gap(px(8.));
                for (n, name) in pair {
                    let on = *n == maps.active;
                    let dirty = s.drafts.get(&(s.unit().id.clone(), active, Some(*n))).is_some_and(|d| d.count() > 0);
                    let name = if name.is_empty() { "Sans nom" } else { name };
                    let selected = picking == Some(*n);
                    let choice = StickEdit::new(s, StickAction::Keymap(*n));
                    let enabled = targeted
                        && (draft.is_none() || picking.is_some())
                        && (choice.is_some() || (on && picking.is_some()));
                    cards = cards.child(
                        row()
                            .id(("keymap", usize::from(*n)))
                            .test_support()
                            .aria_label(format!("Disposition {n} · {name} · {}", indicator_label(*n)))
                            .aria_selected(selected || (picking.is_none() && on))
                            .when(enabled, |card| {
                                card.role(Role::Button).cursor_pointer().hover(move |d| d.bg(rgb(t.hover))).on_click(
                                    cx.listener(move |studio, _, w, cx| {
                                        studio.preview_stick(choice.clone(), w, cx);
                                    }),
                                )
                            })
                            .flex_1()
                            .min_w_0()
                            .h(px(34.))
                            .rounded(px(9.))
                            .px(px(11.))
                            .gap(px(9.))
                            .border_1()
                            .border_color(rgb(if selected {
                                t.text
                            } else if on {
                                t.green
                            } else {
                                t.stroke
                            }))
                            .when(selected || (picking.is_none() && on), |d| d.bg(rgb(t.tint)))
                            .when(selected, |d| d.child(icon("arrow-right", 13., t.text)))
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
            panel = panel.child(rows);
        }
        if self.live.is_some() && !targeted {
            panel = panel.child(text("Pour actualiser, ferme ce panneau puis appuie sur ⌘R.", 13., t.sub));
        }
        if s.keymaps().is_none() && !targeted {
            panel = panel.child(text("Disposition inconnue.", 13., t.text));
        } else if active.is_some()
            && let Some(reason) = s.keypad_blocked()
        {
            panel = panel.child(text(reason, 13., t.text));
        }
        if let (Some(k), Some(draft)) = (picking, draft) {
            let name = s
                .keymaps()
                .and_then(|m| m.names.iter().find(|(n, _)| *n == k))
                .map(|(_, name)| name.as_str())
                .filter(|name| !name.is_empty())
                .unwrap_or("Sans nom");
            return panel
                .child(line(t))
                .child(
                    col()
                        .h(px(222.))
                        .items_center()
                        .justify_center()
                        .gap(px(12.))
                        .child(lights(k, t))
                        .child(bold(format!("Disposition {k} · {name}"), 18., t.text).max_w(px(580.)).truncate())
                        .child(text(
                            if k == 8 {
                                indicator_label(k)
                            } else {
                                format!("Voyants attendus · {}", indicator_label(k))
                            },
                            13.,
                            t.sub,
                        ))
                        .child(text("Les touches et le mode du stick seront relus après activation.", 13., t.sub)),
                )
                .child(line(t))
                .child(self.stick_confirmation(draft, cx));
        }
        let stick = s.keymaps().map(|m| m.stick).unwrap_or_default();
        let (mode, side, orientation) = labels(stick);
        let mode_edit = matches!(action, Some(StickAction::Mode(_)));
        let mode_enabled = targeted
            && [StickMode::Analog, StickMode::FourWay]
                .into_iter()
                .any(|m| StickEdit::new(s, StickAction::Mode(m)).is_some());
        let shown = match action {
            Some(StickAction::Mode(m)) => Some(m),
            _ => stick.mode,
        };
        let mut heading = row().gap(px(8.)).h(px(30.)).child(bold("Stick", 16., t.text));
        if mode_enabled && let Some(shown) = shown {
            heading = heading.child(self.mode_options(shown, draft.is_none() || mode_edit, cx));
        } else if stick.mode.is_some() {
            heading = heading.child(bold(mode, 13., t.sub));
        }
        heading = heading.child(gap());
        if draft.is_none() && self.live.as_ref().is_some_and(|l| l.reader.is_some()) && s.device_ready() {
            heading = heading.child(
                button("observe-stick", "Observer le stick en direct", cx, Self::observe_stick)
                    .h(px(23.))
                    .px(px(6.))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .child(dot(t.green))
                    .child(bold("En direct", 12., t.sub)),
            );
        }
        if draft.is_none() && s.stick_slot().is_some() {
            heading = heading.child(self.tune_stick_button("keymap-tune-stick", cx));
        }
        panel = panel.child(line(t)).child(heading);
        let editable = targeted && StickEdit::supported(s);
        if (mode_edit
            || (draft.is_none() && matches!(shown, Some(StickMode::FourWay | StickMode::EightWay)))
            || (mode_enabled && !editable))
            && let Some(shown) = shown
        {
            panel = panel.child(self.mode_guide(shown, action, cx));
        } else if editable {
            panel = panel.child(self.analog_controls(stick, draft, cx));
        } else {
            let description = if stick.mode.is_some() {
                format!("Affectation · {side}     Orientation · {orientation}")
            } else {
                "Mode inconnu".to_owned()
            };
            panel = panel.child(bold(description, 13., t.text));
            if targeted && s.keypad_blocked().is_none() {
                let (id, hint) = if stick.mode.is_none() || stick.side.is_none() || stick.orientation.is_none() {
                    ("stick-incomplete", "Lecture incomplète du stick. Actualise le pavé avec ⌘R.")
                } else {
                    (
                        "stick-readonly",
                        "Lecture seule. Vérifie le profil actif, l’identification USB et le firmware 1.02.",
                    )
                };
                panel = panel.child(text(hint, 13., t.sub).line_height(px(19.)).id(id).test_support());
            }
        }
        panel = panel.child(line(t));
        if let Some(draft) = draft {
            return panel.child(self.stick_confirmation(draft, cx));
        }
        let mut actions = row();
        if self.live.is_some() && s.device_ready() && s.keymaps().is_some() && active.is_some() {
            actions = actions.child(
                button("compare-sticks", "Comparer les profils", cx, Self::compare_sticks)
                    .h(px(34.))
                    .px(px(12.))
                    .bg(rgb(t.raised))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .child(bold("Comparer les profils", 13., t.text)),
            );
        }
        if self.directions_available() && !matches!(shown, Some(StickMode::FourWay | StickMode::EightWay)) {
            actions = actions.child(
                button("edit-directions", "Directions dans Neuron", cx, |studio, w, cx| {
                    studio.choose_direction(0, w, cx)
                })
                .ml(px(8.))
                .h(px(34.))
                .px(px(10.))
                .bg(rgb(t.raised))
                .hover(move |d| d.bg(rgb(t.hover)))
                .child(bold("Directions", 13., t.text)),
            );
        }
        if s.keymaps().is_none_or(|m| m.click.is_none())
            && !s.profiles.is_empty()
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
        if editable || mode_enabled {
            let hint = if matches!(shown, Some(StickMode::FourWay | StickMode::EightWay)) && self.directions_available()
            {
                if shown == Some(StickMode::FourWay) {
                    "Une direction à la fois. Clique sur une flèche pour lui attribuer une action dans Neuron."
                } else {
                    "Clique sur une direction pour la régler dans Neuron. Les diagonales Auto combinent deux touches."
                }
            } else if !mode_enabled {
                "Le mode d’entrée est modifiable sur le profil hybride 1 uniquement."
            } else if editable {
                "Le schéma montre les directions du pavé avant la rotation dans Neuron."
            } else {
                "Les réglages analogiques de Neuron sont conservés quand tu changes de mode."
            };
            panel.child(col().min_h(px(64.)).justify_between().child(actions).child(text(hint, 12., t.sub)))
        } else {
            panel.child(actions)
        }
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
                panel.child(text("Lecture impossible. Reviens aux dispositions et actualise avec ⌘R.", 13., t.text))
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
                        "Ces valeurs peuvent correspondre à la dernière disposition modifiée. Pour voir le mode en cours, reviens aux dispositions et actualise avec ⌘R.",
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
