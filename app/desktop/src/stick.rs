//! Local response of the Neuron direction bindings. The keypad keeps its own settings.
mod preview;
use super::*;
use editor::Op;
use neuron_core::DeviceId;
use neuron_devices::razer::tartarus::{Orientation, StickMode};
use neuron_io::config::{StickRoute, StickTuning, StickTurn};
use preview::Preview;

const ROUTES: [StickRoute; 3] = [StickRoute::Neuron, StickRoute::Gamepad, StickRoute::Both];

const TURNS: [(StickTurn, &str); 4] = [
    (StickTurn::None, "Aucune"),
    (StickTurn::Left, "90° à gauche"),
    (StickTurn::Right, "90° à droite"),
    (StickTurn::Half, "180°"),
];

#[derive(Clone, PartialEq, Eq)]
pub struct Draft {
    pub id: DeviceId,
    pub slot: u8,
    pub original: StickTuning,
    pub tuning: StickTuning,
    pub error: Option<String>,
    row: usize,
    orientation: Option<Orientation>,
    mode: Option<StickMode>,
    preview: Entity<Preview>,
}

impl Session {
    pub fn stick_mode(&self) -> Option<StickMode> {
        self.keymaps().and_then(|m| m.stick.mode)
    }

    pub fn stick_cardinal_only(&self) -> bool {
        match self.stick_mode() {
            Some(StickMode::FourWay) => true,
            Some(StickMode::EightWay) => false,
            _ => self.unit().stick_tuning.cardinal_only,
        }
    }

    pub fn inactive_diagonals(&self) -> &'static str {
        if self.stick_mode() == Some(StickMode::FourWay) {
            "Passe en 8 directions sur le pavé pour utiliser les diagonales."
        } else {
            "Diagonales désactivées. Active-les dans « Régler dans Neuron »."
        }
    }

    pub fn stick_slot(&self) -> Option<u8> {
        let u = self.units.get(self.slot)?;
        if u.kind != Device::TartarusV2 || !u.identified || !self.device_ready() {
            return None;
        }
        u.reading.as_ref()?.active.filter(|n| (1..=4).contains(n))
    }
}

impl Draft {
    fn digital(&self) -> bool {
        matches!(self.mode, Some(StickMode::FourWay | StickMode::EightWay))
    }

    fn gamepad_only(&self) -> bool {
        self.mode.is_some() && self.tuning.route_for(self.mode) == StickRoute::Gamepad
    }

    fn set_route(&mut self, route: StickRoute) {
        if self.digital() {
            self.tuning.dpad_route = route;
        } else {
            self.tuning.route = route;
        }
    }

    fn set_turn(&mut self, turn: StickTurn) {
        if self.digital() {
            self.tuning.dpad_turn = turn;
        } else {
            self.tuning.turn = turn;
        }
    }

    fn defaults(&self) -> StickTuning {
        if self.digital() {
            StickTuning { dpad_route: StickRoute::Neuron, dpad_turn: StickTurn::None, ..self.tuning }
        } else {
            StickTuning { dpad_route: self.tuning.dpad_route, dpad_turn: self.tuning.dpad_turn, ..Default::default() }
        }
    }

    fn available(&self, s: &Session) -> bool {
        s.stick_slot() == Some(self.slot)
            && s.unit().id == self.id
            && self.original == s.unit().stick_tuning
            && self.mode == s.stick_mode()
            && s.keymaps().and_then(|m| m.stick.orientation) == self.orientation
    }

    pub fn can_save(&self, s: &Session) -> bool {
        self.available(s) && self.tuning != s.unit().stick_tuning
    }

    pub fn hint(&self, s: &Session) -> &str {
        if !self.available(s) {
            return "Le pavé, le profil ou le réglage du stick a changé. Rouvre les réglages.";
        }
        self.error.as_deref().unwrap_or(if self.digital() {
            "Sur ce Mac · Commun aux modes 4 et 8 directions du profil actif."
        } else {
            "Sur ce Mac · Toutes les dispositions analogiques du profil actif."
        })
    }

    fn route_index(&self) -> usize {
        ROUTES.iter().position(|&route| route == self.tuning.route_for(self.mode)).unwrap()
    }

    fn turn_index(&self) -> usize {
        let current = if self.digital() { self.tuning.dpad_turn } else { self.tuning.turn };
        TURNS.iter().position(|(turn, _)| *turn == current).unwrap()
    }

    fn changed(&mut self, cx: &mut App) {
        self.error = None;
        self.preview.update(cx, |p, cx| p.configure(self.tuning, cx));
    }

    fn adjust(&mut self, right: bool, cx: &mut App) {
        match self.row {
            3 => {
                let step = if right { 1 } else { ROUTES.len() - 1 };
                self.set_route(ROUTES[(self.route_index() + step) % ROUTES.len()]);
            }
            0 => self.tuning.cardinal_only = !right,
            1 => {
                let step = if right { 1 } else { TURNS.len() - 1 };
                self.set_turn(TURNS[(self.turn_index() + step) % TURNS.len()].0);
            }
            _ => {
                let change = if right { 5 } else { -5 };
                self.tuning.deadzone =
                    self.tuning.deadzone.saturating_add_signed(change).clamp(StickTuning::MIN, StickTuning::MAX);
            }
        }
        self.changed(cx);
    }
}

impl Studio {
    pub fn tune_stick_button(&self, id: &'static str, cx: &Context<Self>) -> impl IntoElement {
        let t = self.theme;
        button(id, "Régler le stick dans Neuron", cx, Self::open_stick)
            .h(px(23.))
            .px(px(6.))
            .gap(px(5.))
            .hover(move |d| d.bg(rgb(t.hover)))
            .child(icon("sliders-horizontal", 13., t.sub))
            .child(bold("Régler dans Neuron", 12., t.sub))
    }

    pub(super) fn open_stick(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(slot) = self.session.stick_slot() else { return };
        let u = self.session.unit();
        let mode = self.session.stick_mode();
        let orientation = self.session.keymaps().and_then(|m| m.stick.orientation);
        let preview = cx.new(|_| Preview::new(self.theme, u.stick_tuning, orientation));
        let draft = Draft {
            id: u.id.clone(),
            slot,
            original: u.stick_tuning,
            tuning: u.stick_tuning,
            error: None,
            mode,
            row: match mode {
                Some(StickMode::FourWay | StickMode::EightWay) => 3,
                Some(StickMode::Analog) if u.stick_tuning.route == StickRoute::Gamepad => 3,
                _ => 0,
            },
            orientation,
            preview,
        };
        self.open_op(Op::Stick(draft), w, cx);
    }

    pub(super) fn stick_key(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(Op::Stick(d)) = &mut self.modal else { return };
        match key {
            "up" | "down" if d.gamepad_only() => return,
            "up" | "down" if d.digital() => d.row = if d.row == 3 { 1 } else { 3 },
            "up" if d.mode.is_none() => d.row = (d.row + 2) % 3,
            "down" if d.mode.is_none() => d.row = (d.row + 1) % 3,
            "up" => d.row = (d.row + 3) % 4,
            "down" => d.row = (d.row + 1) % 4,
            "left" | "right" => d.adjust(key == "right", cx),
            _ => return,
        }
        cx.notify();
    }

    pub fn stick_panel(&self, d: &Draft, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let heading = |index: usize, label: &'static str| {
            row()
                .gap(px(7.))
                .child(dot(if index == d.row { t.green } else { t.stroke }))
                .child(bold(label, 13., t.text))
        };
        let choices = |index: usize, labels: &[&'static str], selected: usize| {
            let mut list = row().gap(px(4.)).rounded(px(10.)).p(px(3.)).bg(rgb(t.bg));
            for (i, &label) in labels.iter().enumerate() {
                let on = i == selected;
                let id = match index {
                    0 => "stick-mode",
                    3 => "stick-route",
                    _ => "stick-turn",
                };
                list = list.child(
                    button((id, i), label, cx, move |s, _, cx| {
                        if let Some(Op::Stick(d)) = &mut s.modal {
                            d.row = index;
                            if index == 3 {
                                d.set_route(ROUTES[i]);
                            } else if index == 0 {
                                d.tuning.cardinal_only = i == 0;
                            } else {
                                d.set_turn(TURNS[i].0);
                            }
                            d.changed(cx);
                        }
                    })
                    .aria_selected(on)
                    .flex_1()
                    .h(px(32.))
                    .when_else(on, |b| b.bg(rgb(t.green)), |b| b.hover(move |h| h.bg(rgb(t.hover))))
                    .child(bold(label, 13., if on { t.bg } else { t.sub })),
                );
            }
            list
        };
        let z = d.tuning.deadzone;
        let step = |right: bool| {
            let (id, icon_name, desc, enabled) = if right {
                ("stick-more", "plus", "Augmenter la zone morte", z < StickTuning::MAX)
            } else {
                ("stick-less", "minus", "Diminuer la zone morte", z > StickTuning::MIN)
            };
            button(id, desc, cx, move |s, _, cx| {
                if let Some(Op::Stick(d)) = &mut s.modal {
                    d.row = 2;
                    d.adjust(right, cx);
                }
            })
            .size(px(30.))
            .bg(rgb(t.raised))
            .when_else(enabled, |b| b.hover(move |h| h.bg(rgb(t.hover))), |b| b.opacity(0.35).cursor_default())
            .child(icon(icon_name, 14., t.text))
        };
        let mut bar = row().flex_1().gap(px(3.));
        for n in 1..=20 {
            bar = bar.child(div().flex_1().h(px(8.)).rounded(px(2.)).bg(rgb(if n * 5 <= z {
                t.green
            } else {
                t.stroke
            })));
        }
        let controls = col()
            .flex_1()
            .min_w_0()
            .gap(px(12.))
            .child(heading(0, "Diagonales"))
            .child(choices(0, &["Désactivées", "Activées"], usize::from(!d.tuning.cardinal_only)))
            .child(text(
                if d.tuning.cardinal_only {
                    "↗   Haut ou Droite, selon l’angle du stick."
                } else {
                    "↗   Haut et Droite, sauf si la diagonale a sa propre action."
                },
                12.,
                t.sub,
            ))
            .child(heading(1, "Rotation supplémentaire"))
            .child(choices(1, &TURNS.map(|(_, label)| label), d.turn_index()))
            .child(
                row()
                    .gap(px(9.))
                    .child(text(
                        match d.orientation {
                            Some(Orientation::Rotated) => "Haut du pavé · Pivoté",
                            Some(Orientation::Default) => "Haut du pavé",
                            None => "Direction reçue · Haut",
                        },
                        12.,
                        t.sub,
                    ))
                    .child(icon("arrow-right", 13., t.dim))
                    .child(bold(format!("Neuron · {}", d.preview.read(cx).top()), 12., t.green)),
            )
            .child(heading(2, "Zone morte"))
            .child(
                row()
                    .gap(px(12.))
                    .child(step(false))
                    .child(bar)
                    .child(bold(format!("{z} %"), 13., t.text).w(px(40.)))
                    .child(step(true)),
            );
        let has_defaults = d.tuning == d.defaults();
        let digital = d.digital();
        col()
            .gap(px(12.))
            .child(
                row()
                    .gap(px(6.))
                    .child(
                        text(
                            self.session
                                .units
                                .iter()
                                .find(|u| u.id == d.id)
                                .map(|u| u.name.clone())
                                .unwrap_or_default(),
                            13.,
                            t.sub,
                        )
                        .min_w_0()
                        .truncate(),
                    )
                    .child(text(format!("·  Profil actif {}", d.slot), 13., t.sub).flex_shrink_0())
                    .child(gap())
                    .child(
                        div()
                            .id("stick-help")
                            .aria_label("Aide sur les réglages du stick")
                            .child(icon("circle-question-mark", 15., t.sub))
                            .tooltip(move |w, cx| {
                                Tooltip::new(if digital {
                                    "Le pavé détermine les directions. La rotation s’applique uniquement aux actions de Neuron."
                                } else { concat!(
                                    "Les flèches indiquent la direction après rotation. L’essai ne déclenche aucune action. ",
                                    "Augmente la zone morte si le stick réagit au repos. ",
                                    "Après un changement de profil sur le pavé, actualise avec ⌘R."
                                ) }).max_w(px(315.)).build(w, cx)
                            }),
                    )
                    .child(
                        button("reset-stick", "Rétablir les valeurs par défaut", cx, |s, _, cx| {
                            if let Some(Op::Stick(d)) = &mut s.modal {
                                d.tuning = d.defaults();
                                if d.digital() { d.row = 3; }
                                d.changed(cx);
                            }
                        })
                        .when(has_defaults, |b| b.opacity(0.45).cursor_default())
                        .child(icon("rotate-ccw", 13., t.sub))
                        .child(bold("Par défaut", 12., t.sub)),
                    ),
            )
            .child(line(t))
            .when_some(d.mode, |p, mode| {
                let label = match mode {
                    StickMode::Analog => "Analogique pur",
                    StickMode::FourWay => "D-Pad · 4 directions",
                    StickMode::EightWay => "D-Pad · 8 directions",
                };
                let info = match d.tuning.route_for(d.mode) {
                    StickRoute::Neuron => "Quitte OpenJoystickDriver. Si le stick ne répond pas, mets le routage en pause puis reprends-le.",
                    StickRoute::Gamepad => "Ouvre OpenJoystickDriver pour jouer. Neuron garde les autres touches du pavé.",
                    StickRoute::Both => "Ouvre OpenJoystickDriver puis actualise avec ⌘R. Les réglages ci-dessous concernent Neuron.",
                };
                p.child(row().gap(px(18.)).child(heading(3, label)).child(
                    choices(3, &["Neuron", "Manette", "Les deux"], d.route_index()).flex_1()
                )).child(text(info, 12., t.sub).line_height(px(17.)))
            })
            .when(!d.gamepad_only() && !digital, |panel| panel.child(row().gap(px(22.)).child(controls).child(d.preview.clone())))
            .when(digital && !d.gamepad_only(), |panel| {
                let mode = d.mode.unwrap();
                let hint = if mode == StickMode::FourWay {
                    "Une direction à la fois. Le pavé décide quand passer à la suivante."
                } else {
                    "Une diagonale active deux directions, sauf si tu lui attribues une action."
                };
                let up = ["↑ Haut", "← Gauche", "→ Droite", "↓ Bas"][d.turn_index()];
                panel.child(row().gap(px(20.))
                    .child(keymaps::diagram(mode, 92., t.green))
                    .child(col().flex_1().gap(px(10.))
                        .child(row().child(heading(1, "Rotation supplémentaire")).child(gap())
                            .child(text("↑ reçu   →   ", 13., t.sub)).child(bold(up, 13., t.green)))
                        .child(choices(1, &TURNS.map(|(_, label)| label), d.turn_index()))
                        .child(text(hint, 12., t.sub).line_height(px(17.)))))
            })
            .child(line(t))
    }
}
