//! On-demand mouse readings and separate, local lighting designs.
mod preview;
use super::*;
use editor::Op;
use gpui_kit::base::TestSupportExt;
use neuron_devices::razer::brightness::Effect;
use neuron_io::{LightingRead, LightingTarget, MouseLighting};
pub(super) use preview::Designs;

#[derive(Clone, PartialEq, Eq)]
pub enum State {
    Unread,
    Loading(u64),
    Ready(MouseLighting),
    Import(MouseLighting),
    Failed(String),
}

impl Studio {
    pub(super) fn brightness_target(&self) -> Option<LightingTarget> {
        let s = &self.session;
        let unit = s.units.get(s.slot)?;
        let r = unit.reading.as_ref()?;
        let active = match unit.kind {
            Device::Naga => None,
            Device::Mouse => Some(self.preset_target(r.active?)?.active),
            _ => return None,
        };
        let target = LightingTarget { unit: unit.id.0.clone(), address: r.address.clone(), active };
        (self.page == Page::Configure
            && unit.identified
            && s.device_ready()
            && r.mouse
            && !r.bluetooth
            && (self.live.is_none() || (r.serial_confirmed && target.supported())))
        .then_some(target)
    }

    fn can_read_brightness(&self, target: &LightingTarget) -> bool {
        !self.is_saving()
            && !self.inventory_pending()
            && self.brightness_target().as_ref() == Some(target)
            && !self
                .session
                .native_profiles()
                .is_some_and(|p| p.slots.iter().any(|slot| matches!(slot.state, razer::Load::Pending(_))))
    }

    pub(super) fn brightness_button(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let target = self.brightness_target()?;
        let t = self.theme;
        Some(
            button("mouse-lighting", "Éclairage · Lecture et aperçu local", cx, move |s, w, cx| {
                if s.modal.is_none() && !s.is_saving() && s.brightness_target().as_ref() == Some(&target) {
                    s.open_op(Op::Brightness(target.clone(), State::Unread), w, cx);
                }
            })
            .w_full()
            .h(px(34.))
            .px(px(8.))
            .gap(px(8.))
            .hover(move |d| d.bg(rgb(t.raised)))
            .child(icon("sun", 15., t.sub))
            .child(bold("Éclairage", 13., t.text))
            .child(gap())
            .child(text("Lecture et aperçu", 12., t.sub))
            .child(icon("chevron-right", 14., t.dim)),
        )
    }

    fn color_read_available(&self, target: &LightingTarget) -> bool {
        target.allows(LightingRead::StaticColors)
            || (self.live.is_none()
                && self
                    .session
                    .units
                    .get(self.session.slot)
                    .is_some_and(|u| u.kind.is_mouse() && target.address == u.kind.id()))
    }

    fn import_allowed(&self, target: &LightingTarget, original: &State) -> bool {
        self.can_read_brightness(target)
            && self.color_read_available(target)
            && matches!(&self.modal, Some(Op::Brightness(shown, state)) if shown == target && state == original)
    }

    fn read_lighting(&mut self, target: &LightingTarget, kind: LightingRead, cx: &mut Context<Self>) {
        if !self.can_read_brightness(target)
            || (kind == LightingRead::StaticColors && !self.color_read_available(target))
        {
            return;
        }
        let Some(Op::Brightness(shown, state)) = &mut self.modal else { return };
        if shown != target || matches!(state, State::Loading(_) | State::Import(_)) {
            return;
        }
        let Some(live) = &mut self.live else {
            let plate = self.session.unit().reading.as_ref().and_then(|r| r.naga_plate_buttons);
            *state = State::Ready(if kind == LightingRead::StaticColors && target.active.is_none() {
                MouseLighting::NagaColors {
                    wheel: Effect::Spectrum,
                    logo: Effect::Static([0x54, 0x8b, 0xff]),
                    plate12: (plate == Some(12)).then_some(Effect::Static([0xfa, 0x68, 0xc4])),
                }
            } else if kind == LightingRead::StaticColors {
                MouseLighting::BasiliskColors {
                    wheel: Effect::Static([0x27, 0xc3, 0x98]),
                    logo: Effect::Static([0xff, 0x86, 0x0b]),
                    underglow: Effect::Other,
                }
            } else if target.active.is_some() {
                MouseLighting::Basilisk { wheel: 102, logo: 96, underglow: 84 }
            } else {
                MouseLighting::Naga { wheel: 85, logo: 64, plate12: (plate == Some(12)).then_some(128) }
            });
            return;
        };
        live.preview_token += 1;
        let token = live.preview_token;
        *state = State::Loading(token);
        if cfg!(test) {
            return;
        }
        let Some(reader) = live.reader.clone() else {
            *state = State::Failed("Le moteur est indisponible.".into());
            return;
        };
        let request = target.clone();
        let task = cx.background_spawn(async move { reader.mouse_lighting(request, kind) });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |studio, cx| studio.finish_brightness(token, result, cx));
        })
        .detach();
    }

    pub(super) fn finish_brightness(
        &mut self,
        token: u64,
        result: Result<MouseLighting, String>,
        cx: &mut Context<Self>,
    ) {
        let Some(Op::Brightness(target, State::Loading(request))) = &self.modal else { return };
        if *request != token {
            return;
        }
        if !self.can_read_brightness(target) || self.live.as_ref().is_none_or(|l| l.preview_token != token) {
            self.modal = Some(Op::Error("La lecture a été interrompue. Rouvre les réglages de la souris.".into()));
        } else {
            self.modal = Some(Op::Brightness(target.clone(), result.map_or_else(State::Failed, State::Ready)));
        }
        cx.notify();
    }

    pub(super) fn brightness_panel(&self, target: &LightingTarget, state: &State, cx: &Context<Self>) -> Div {
        let t = self.theme;
        if !self.can_read_brightness(target) {
            return text("Ferme cette fenêtre et actualise la souris avec ⌘R.", 13., t.sub);
        }
        let demo = self.live.is_none();
        let colors = self.color_read_available(target);
        let context = match (target.active, demo) {
            (Some(n), _) if matches!(state, State::Ready(_) | State::Import(_)) => {
                let mode = if demo { "Simulation" } else { "Lecture seule" };
                format!("Profil {n} · actif lors de la lecture · {mode}")
            }
            (Some(n), true) => format!("Profil actif {n} · Lecture simulée"),
            (Some(n), false) => format!("Profil actif {n} · Lecture seule"),
            (None, true) => "Démo · Lecture simulée".into(),
            (None, false) if colors => {
                "Lecture expérimentale des effets · Les couleurs lues peuvent différer de l’éclairage actuel.".into()
            }
            (None, false) => "Récepteur HyperSpeed · Lecture seule".into(),
        };
        let mut panel = col()
            .gap(px(14.))
            .child(bold(self.session.unit().name.clone(), 14., t.text).truncate())
            .child(text(context.clone(), 13., t.sub).id("brightness-context").test_support().aria_label(context));
        match state {
            State::Unread => {
                panel = panel.child(text(
                    if colors && target.active.is_none() {
                        "Lis la luminosité ou les effets de la molette et du logo. La lecture inclut la plaque à 12 boutons si elle est détectée."
                    } else if colors {
                        "Lis la luminosité enregistrée ou les effets de la molette, du logo et du contour du socle. Le profil en aperçu ne change pas la lecture."
                    } else if target.active.is_some() {
                        "Lis la luminosité enregistrée pour la molette, le logo et le contour du socle. Le profil en aperçu ne change pas cette lecture."
                    } else {
                        "Lis la luminosité de la molette et du logo. La lecture inclut aussi la plaque latérale à 12 boutons si elle est détectée."
                    },
                    13., t.text,
                ));
            }
            State::Loading(_) => return panel.child(text("Lecture de l’éclairage…", 13., t.sub)),
            State::Failed(message) => {
                panel = panel.child(text(message.clone(), 13., t.text));
            }
            State::Ready(data) | State::Import(data) => {
                panel = lighting_result(panel.child(line(t)), *data, t);
                if let Some(effects) = zone_effects(*data) {
                    let fixed = effects.map(|effect| match effect {
                        Some(Effect::Static([r, g, b])) => Some(u32::from_be_bytes([0, r, g, b])),
                        _ => None,
                    });
                    if fixed.iter().any(Option::is_some) {
                        let confirming = matches!(state, State::Import(_));
                        let action = |id, label: &'static str, apply| {
                            let target = target.clone();
                            let original = state.clone();
                            button_with_click(id, label, cx, move |s, e, w, cx| {
                                if e.click_count() != 1 || !s.import_allowed(&target, &original) {
                                    return;
                                }
                                match original {
                                    State::Ready(data) => {
                                        s.open_op(Op::Brightness(target.clone(), State::Import(data)), w, cx)
                                    }
                                    State::Import(data) if apply => s.import_fixed(&target, data, fixed, w, cx),
                                    State::Import(data) => {
                                        s.open_op(Op::Brightness(target.clone(), State::Ready(data)), w, cx)
                                    }
                                    _ => {}
                                }
                            })
                            .h(px(34.))
                            .px(px(13.))
                            .bg(rgb(if apply { t.text } else { t.raised }))
                            .child(bold(label, 13., if apply { t.bg } else { t.text }))
                        };
                        if confirming {
                            let names =
                                ["Molette", "Logo", if target.active.is_none() { "Plaque 12" } else { "Socle" }];
                            let zones = names
                                .into_iter()
                                .zip(fixed)
                                .filter_map(|(name, color)| color.map(|_| name))
                                .collect::<Vec<_>>()
                                .join(" · ");
                            return panel.child(line(t))
                                .child(bold(zones, 13., t.text))
                                .child(text("Remplacer la couleur et l’effet de ces zones dans le brouillon ? La luminosité et l’état allumé ou éteint seront conservés.", 13., t.sub))
                                .child(row().justify_end().gap(px(8.))
                                    .child(action("cancel-import", "Annuler", false))
                                    .child(action("confirm-import", "Importer dans l’aperçu", true)));
                        }
                        panel = panel.child(action("import-colors", "Reprendre les couleurs fixes…", false).w_full());
                    }
                }
            }
        };
        panel.child(self.lighting_actions(target, state, cx))
    }

    fn lighting_actions(&self, target: &LightingTarget, state: &State, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let read = |id: &'static str, label: &'static str, kind| {
            let original = target.clone();
            button_with_click(id, label, cx, move |s, event, _, cx| {
                if event.click_count() == 1 {
                    s.read_lighting(&original, kind, cx);
                }
            })
            .h(px(35.))
            .px(px(14.))
        };
        let buttons = if self.color_read_available(target) {
            let mut buttons = row().gap(px(8.));
            let (brightness, colors) = match state {
                _ if self.live.is_none() => ("Simuler la luminosité", "Simuler les effets"),
                State::Ready(MouseLighting::BasiliskColors { .. } | MouseLighting::NagaColors { .. }) => {
                    ("Lire la luminosité", "Relire les effets")
                }
                State::Ready(_) => ("Relire la luminosité", "Lire les effets"),
                _ => ("Lire la luminosité", "Lire les effets"),
            };
            for (id, label, kind) in [
                ("read-brightness", brightness, LightingRead::Brightness),
                ("read-colors", colors, LightingRead::StaticColors),
            ] {
                buttons = buttons.child(
                    read(id, label, kind)
                        .flex_1()
                        .bg(rgb(t.raised))
                        .hover(move |d| d.bg(rgb(t.hover)))
                        .child(bold(label, 13., t.text)),
                );
            }
            buttons
        } else {
            let action = match state {
                State::Ready(_) => "Relire",
                State::Failed(_) => "Réessayer",
                _ if self.live.is_none() => "Simuler la lecture",
                _ => "Lire la luminosité",
            };
            row().justify_end().child(
                read("read-brightness", action, LightingRead::Brightness)
                    .bg(rgb(t.text))
                    .child(bold(action, 13., t.bg)),
            )
        };
        col().gap(px(14.)).child(line(t)).child(buttons)
    }
}

fn zone_effects(data: MouseLighting) -> Option<[Option<Effect>; 3]> {
    match data {
        MouseLighting::BasiliskColors { wheel, logo, underglow } => Some([Some(wheel), Some(logo), Some(underglow)]),
        MouseLighting::NagaColors { wheel, logo, plate12 } => Some([Some(wheel), Some(logo), plate12]),
        _ => None,
    }
}

fn effect_label(effect: Option<Effect>) -> String {
    match effect {
        Some(Effect::Static([r, g, b])) => format!("#{r:02X}{g:02X}{b:02X}"),
        Some(Effect::Off) => "Éteint".into(),
        Some(Effect::Breathing) => "Respiration".into(),
        Some(Effect::Spectrum) => "Spectre".into(),
        Some(Effect::Wave) => "Vague".into(),
        Some(Effect::Reactive) => "Réactif".into(),
        Some(Effect::Other) => "Autre effet".into(),
        None => "Non lue".into(),
    }
}

fn lighting_result(mut panel: Div, data: MouseLighting, t: Palette) -> Div {
    let (wheel, logo, extra) = match data {
        MouseLighting::Naga { wheel, logo, plate12 } => {
            (wheel, logo, ("brightness-plate", "Plaque latérale · 12 boutons", plate12))
        }
        MouseLighting::Basilisk { wheel, logo, underglow } => {
            (wheel, logo, ("brightness-base", "Contour du socle", Some(underglow)))
        }
        MouseLighting::BasiliskColors { .. } | MouseLighting::NagaColors { .. } => {
            let last = if matches!(data, MouseLighting::NagaColors { .. }) {
                ("color-plate", "Plaque latérale · 12 boutons")
            } else {
                ("color-base", "Contour du socle")
            };
            panel = panel.child(section("Effets et couleurs fixes", t));
            let labels = [("color-wheel", "Molette"), ("color-logo", "Logo"), last];
            for ((id, label), effect) in labels.into_iter().zip(zone_effects(data).unwrap()) {
                let mut entry = row().gap(px(8.)).child(text(label, 13., t.text)).child(gap());
                let value = effect_label(effect);
                if let Some(Effect::Static([r, g, b])) = effect {
                    entry = entry.child(
                        div()
                            .size(px(16.))
                            .rounded(px(4.))
                            .border_1()
                            .border_color(rgb(t.dim))
                            .bg(rgb(u32::from_be_bytes([0, r, g, b]))),
                    );
                }
                panel = panel.child(
                    entry.id(id).test_support().aria_label(format!("{label} · {value}")).child(bold(value, 13., t.sub)),
                );
            }
            return panel;
        }
    };
    let title = if matches!(data, MouseLighting::Basilisk { .. }) {
        "Luminosité enregistrée · Octets bruts"
    } else {
        "Luminosité · Octets bruts"
    };
    panel = panel.child(section(title, t));
    for (id, label, byte) in
        [("brightness-wheel", "Molette", Some(wheel)), ("brightness-logo", "Logo", Some(logo)), extra]
    {
        let value = byte.map_or_else(|| "Non lue".into(), |b| format!("{b} · 0x{b:02X}"));
        panel = panel.child(
            row()
                .id(id)
                .test_support()
                .aria_label(format!("{label} · {value}"))
                .child(text(label, 13., t.text))
                .child(gap())
                .child(bold(value, 13., t.sub)),
        );
    }
    panel
}
