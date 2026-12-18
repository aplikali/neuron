//! A frequency choice belongs to the connected mouse, even when previewing another slot.
use super::*;
use editor::Op;
use neuron_io::PollingTarget;
use neuron_runtime::HardwareCommand;

impl Studio {
    fn polling_target(&self) -> Option<PollingTarget> {
        let s = &self.session;
        let unit = s.units.get(s.slot)?;
        let r = unit.reading.as_ref()?;
        let target =
            PollingTarget { unit: unit.id.0.clone(), address: r.address.clone(), active: r.active?, hz: r.polling_hz? };
        (s.device_ready()
            && unit.identified
            && r.mouse
            && !r.bluetooth
            && r.razer.as_ref()?.slots.iter().any(|slot| slot.number == target.active)
            && (self.live.is_none() || (r.serial_confirmed && target.supported())))
        .then_some(target)
    }

    pub(super) fn polling_button(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let target = self.polling_target()?;
        let hz = target.hz;
        let t = self.theme;
        Some(
            button("mouse-rate", "Fréquence d’interrogation", cx, move |s, w, cx| {
                if s.polling_target().as_ref() == Some(&target) && !s.is_saving() {
                    s.open_op(Op::Polling(target.clone(), hz), w, cx);
                }
            })
            .w_full()
            .h(px(34.))
            .px(px(8.))
            .gap(px(8.))
            .hover(move |d| d.bg(rgb(t.raised)))
            .child(icon("activity", 15., t.sub))
            .child(bold("Fréquence", 13., t.text))
            .child(gap())
            .child(text(format!("{hz} Hz"), 12., t.sub))
            .child(icon("chevron-right", 14., t.dim)),
        )
    }

    #[cfg(feature = "snapshots")]
    pub(super) fn preview_polling(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.open_op(Op::Polling(self.polling_target().unwrap(), 500), w, cx);
    }

    pub(super) fn polling_panel(&self, target: &PollingTarget, hz: u16, cx: &Context<Self>) -> Div {
        let t = self.theme;
        if self.polling_target().as_ref() != Some(target) {
            return text("La souris ou ses réglages ont changé. Rouvre les réglages.", 13., t.sub);
        }
        let mut choices = row().gap(px(7.));
        for n in [125u16, 500, 1000] {
            let label = format!("{n} Hz");
            let active = n == hz;
            choices = choices.child(
                button(("rate", usize::from(n)), label.clone(), cx, move |s, _, _| {
                    if let Some(Op::Polling(_, selected)) = &mut s.modal {
                        *selected = n;
                    }
                })
                .flex_1()
                .h(px(38.))
                .bg(rgb(if active { t.green } else { t.raised }))
                .child(bold(label, 14., if active { t.bg } else { t.text })),
            );
        }
        let enabled = hz != target.hz && !self.is_saving();
        let demo = self.live.is_none();
        let hint = if demo {
            "Démo · Le changement est simulé."
        } else {
            "Neuron sauvegardera la fréquence actuelle, puis vérifiera la nouvelle valeur sur la souris."
        };
        let action = if demo { "Simuler" } else { "Appliquer" };
        let original = target.clone();
        col()
            .gap(px(15.))
            .child(
                row()
                    .gap(px(8.))
                    .child(bold(self.session.unit().name.clone(), 14., t.text).truncate())
                    .child(gap())
                    .child(text(format!("Actuelle · {} Hz", target.hz), 13., t.sub).flex_shrink_0()),
            )
            .child(choices)
            .child(text(hint, 13., t.sub))
            .child(line(t))
            .child(
                row()
                    .gap(px(8.))
                    .justify_end()
                    .child(
                        button("cancel-op", "Annuler", cx, Self::close_op)
                            .h(px(35.))
                            .px(px(13.))
                            .child(bold("Annuler", 13., t.sub)),
                    )
                    .child(
                        button_with_click("apply-rate", action, cx, move |s, event, w, cx| {
                            if !enabled
                                || event.click_count() != 1
                                || s.is_saving()
                                || !matches!(&s.modal, Some(Op::Polling(t,n)) if t==&original && *n==hz)
                            {
                                return;
                            }
                            if s.polling_target().as_ref() != Some(&original) {
                                return;
                            }
                            s.close_op(w, cx);
                            s.run(HardwareCommand::Polling(original.clone(), hz), cx);
                        })
                        .h(px(35.))
                        .px(px(14.))
                        .bg(rgb(t.text))
                        .when(!enabled, |b| b.opacity(0.4).cursor_default())
                        .child(bold(action, 13., t.bg)),
                    ),
            )
    }
}
