//! Lighting is a temporary inspection of the selected mouse, independent of slot previews.
use super::*;
use editor::Op;
use gpui_kit::base::TestSupportExt;
use neuron_io::{BrightnessTarget, MouseBrightness};

#[derive(Clone, PartialEq, Eq)]
pub enum State {
    Unread,
    Loading(u64),
    Ready(MouseBrightness),
    Failed(String),
}

impl Studio {
    pub(super) fn brightness_target(&self) -> Option<BrightnessTarget> {
        let s = &self.session;
        let unit = s.units.get(s.slot)?;
        let r = unit.reading.as_ref()?;
        let active = match unit.kind {
            Device::Naga => None,
            Device::Mouse => Some(self.preset_target(r.active?)?.active),
            _ => return None,
        };
        let target = BrightnessTarget { unit: unit.id.0.clone(), address: r.address.clone(), active };
        (self.page == Page::Configure
            && unit.identified
            && s.device_ready()
            && r.mouse
            && !r.bluetooth
            && (self.live.is_none() || (r.serial_confirmed && target.supported())))
        .then_some(target)
    }

    fn can_read_brightness(&self, target: &BrightnessTarget) -> bool {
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
            button("mouse-lighting", "Éclairage · Lecture seule", cx, move |s, w, cx| {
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
            .child(text("Lecture seule", 12., t.sub))
            .child(icon("chevron-right", 14., t.dim)),
        )
    }

    fn read_brightness(&mut self, target: &BrightnessTarget, cx: &mut Context<Self>) {
        if !self.can_read_brightness(target) {
            return;
        }
        let Some(Op::Brightness(shown, state)) = &mut self.modal else { return };
        if shown != target || matches!(state, State::Loading(_)) {
            return;
        }
        let Some(live) = &mut self.live else {
            *state = State::Ready(if target.active.is_some() {
                MouseBrightness::Basilisk { wheel: 102, logo: 96, underglow: 84 }
            } else {
                let plate = self.session.unit().reading.as_ref().and_then(|r| r.naga_plate_buttons);
                MouseBrightness::Naga { wheel: 85, logo: 64, plate12: (plate == Some(12)).then_some(128) }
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
        let task = cx.background_spawn(async move { reader.mouse_brightness(request) });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |studio, cx| studio.finish_brightness(token, result, cx));
        })
        .detach();
    }

    pub(super) fn finish_brightness(
        &mut self,
        token: u64,
        result: Result<MouseBrightness, String>,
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

    pub(super) fn brightness_panel(&self, target: &BrightnessTarget, state: &State, cx: &Context<Self>) -> Div {
        let t = self.theme;
        if !self.can_read_brightness(target) {
            return text("Ferme cette fenêtre et actualise la souris avec ⌘R.", 13., t.sub);
        }
        let demo = self.live.is_none();
        let context = match (target.active, demo) {
            (Some(n), true) => format!("Profil actif {n} · Lecture simulée"),
            (Some(n), false) => format!("Profil actif {n} · Lecture seule"),
            (None, true) => "Démo · Lecture simulée".into(),
            (None, false) => "Récepteur HyperSpeed · Lecture seule".into(),
        };
        let mut panel = col()
            .gap(px(14.))
            .child(bold(self.session.unit().name.clone(), 14., t.text).truncate())
            .child(text(context.clone(), 13., t.sub).id("brightness-context").test_support().aria_label(context));
        let action = match state {
            State::Unread => {
                panel = panel.child(text(
                    if target.active.is_some() {
                        "Lis la luminosité enregistrée pour la molette, le logo et le contour du socle. Le profil en aperçu ne change pas cette lecture."
                    } else {
                        "Lis la luminosité de la molette et du logo. La lecture inclut aussi la plaque latérale à 12 boutons si elle est détectée."
                    },
                    13., t.text,
                ));
                if demo { "Simuler la lecture" } else { "Lire la luminosité" }
            }
            State::Loading(_) => return panel.child(text("Lecture de la luminosité…", 13., t.sub)),
            State::Failed(message) => {
                panel = panel.child(text(message.clone(), 13., t.text));
                "Réessayer"
            }
            State::Ready(data) => {
                panel = panel.child(line(t)).child(section("Luminosité · Octets bruts", t));
                let (wheel, logo, extra) = match *data {
                    MouseBrightness::Naga { wheel, logo, plate12 } => {
                        (wheel, logo, ("brightness-plate", "Plaque latérale · 12 boutons", plate12))
                    }
                    MouseBrightness::Basilisk { wheel, logo, underglow } => {
                        (wheel, logo, ("brightness-base", "Contour du socle", Some(underglow)))
                    }
                };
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
                "Relire"
            }
        };
        let original = target.clone();
        panel.child(line(t)).child(
            row().justify_end().child(
                button_with_click("read-brightness", action, cx, move |s, event, _, cx| {
                    if event.click_count() == 1 {
                        s.read_brightness(&original, cx);
                    }
                })
                .h(px(35.))
                .px(px(14.))
                .bg(rgb(t.text))
                .child(bold(action, 13., t.bg)),
            ),
        )
    }
}
