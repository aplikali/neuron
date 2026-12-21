//! Only a deliberate trip to this review reads the device. The per-key design
//! is never sent as a matrix, nor is its local brightness applied.
use super::*;
use neuron_devices::razer::tartarus::lighting::Effect as Global;
use neuron_io::{PadEdit, PadFrame, PadLight, PadTarget};

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PadReview {
    target: PadTarget,
    token: u64,
    frame: Option<Result<PadFrame, String>>,
    selected: usize,
    color: Option<Global>,
    choice: Option<Global>,
}

fn label(effect: Global) -> String {
    match effect {
        Global::Spectrum => "Spectre".into(),
        Global::Fixed([r, g, b]) => format!("#{r:02X}{g:02X}{b:02X}"),
    }
}

impl Studio {
    fn pad_target(&self) -> Option<PadTarget> {
        let unit = self.pad_light_id()?.to_owned();
        let r = self.session.unit().reading.as_ref()?;
        // Same serial-confirmed USB 1.02 and four-slot checks as the stick editor.
        if !r.supports_stick_edit {
            return None;
        }
        Some(PadTarget { unit, address: r.address.clone(), profile: r.active?, keymap: r.keymaps.as_ref()?.active })
    }

    fn pad_current(&self, target: &PadTarget) -> bool {
        target.profile == 1
            && !self.inventory_pending()
            && !self.is_saving()
            && self.pad_target().as_ref() == Some(target)
    }

    pub(super) fn pad_backlight_entry(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let Some(target) = self.pad_target() else { return div() };
        if target.profile != 1 {
            return text("Éclairage global disponible sur le profil 1", 13., t.sub);
        }
        if !self.pad_current(&target) {
            return text("Ferme et actualise avec ⌘R", 13., t.sub);
        }
        let title = if self.live.is_none() { "Simuler sur le pavé…" } else { "Éclairage global…" };
        row().child(
            button_with_click("pad-read-light", title, cx, move |s, event, w, cx| {
                if event.click_count() == 1 {
                    s.read_pad_light(&target, w, cx)
                }
            })
            .px(px(12.))
            .h(px(32.))
            .bg(rgb(t.text))
            .child(bold(title, 13., t.bg)),
        )
    }

    fn read_pad_light(&mut self, target: &PadTarget, w: &mut Window, cx: &mut Context<Self>) {
        if !matches!(&self.modal, Some(Op::PadLighting(id)) if id == &target.unit) || !self.pad_current(target) {
            return;
        }
        let Some(pad) = self.lighting.3.get(&target.unit) else { return };
        let selected = pad.selected;
        let field = &pad.fields[selected];
        field.drag.set(None);
        let color = field.value(cx).filter(|l| l.enabled && l.motion == Motion::Fixed).map(|l| {
            let [_, r, g, b] = l.color.to_be_bytes();
            Global::Fixed([r, g, b])
        });
        let choice = if field.enabled && field.motion == Motion::Spectrum { Some(Global::Spectrum) } else { color };
        let mut review = PadReview { target: target.clone(), token: 0, frame: None, selected, color, choice };
        let reader = if let Some(live) = &mut self.live {
            live.preview_token += 1;
            review.token = live.preview_token;
            live.reader.clone()
        } else {
            let stored = PadLight { level: 255, effect: Global::Spectrum };
            review.frame = Some(Ok(PadFrame { target: target.clone(), live: pad.simulated.unwrap_or(stored), stored }));
            None
        };
        let token = review.token;
        self.open_op(Op::PadBacklight(Box::new(review)), w, cx);
        let Some(reader) = reader else { return };
        let target = target.clone();
        let task = cx.background_spawn(async move { reader.inspect_pad_light(target) });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |s, cx| s.finish_pad_light(token, result, cx));
        })
        .detach();
    }

    fn finish_pad_light(&mut self, token: u64, result: Result<PadFrame, String>, cx: &mut Context<Self>) {
        let Some(Op::PadBacklight(r)) = &self.modal else { return };
        if r.token != token || r.frame.is_some() {
            return;
        }
        let result = if self.pad_current(&r.target) && !result.as_ref().is_ok_and(|f| f.target != r.target) {
            result
        } else {
            Err("Pavé ou profil modifié. Actualise avec ⌘R.".into())
        };
        if let Some(Op::PadBacklight(r)) = &mut self.modal {
            r.frame = Some(result);
        }
        cx.notify();
    }

    fn pad_edit(&self, review: &PadReview) -> Option<PadEdit> {
        let before = review.frame.as_ref()?.as_ref().ok()?;
        let effect = review.choice?;
        (self.pad_current(&review.target)
            && before.target == review.target
            && effect != before.live.effect
            && (effect == Global::Spectrum || Some(effect) == review.color))
            .then(|| PadEdit { before: before.clone(), effect })
    }

    fn confirm_pad_light(&mut self, review: &PadReview, edit: &PadEdit, w: &mut Window, cx: &mut Context<Self>) {
        if !matches!(&self.modal, Some(Op::PadBacklight(r)) if **r == *review)
            || self.pad_edit(review).as_ref() != Some(edit)
        {
            return;
        }
        self.close_op(w, cx);
        if self.live.is_some() {
            self.run(neuron_runtime::HardwareCommand::PadLighting(Box::new(edit.clone())), cx);
        } else if let Some(pad) = self.lighting.3.get_mut(&review.target.unit) {
            pad.simulated = Some(PadLight { effect: edit.effect, ..edit.before.live });
            self.open_op(Op::PadApplied(edit.clone()), w, cx);
        }
    }

    pub(crate) fn pad_review_panel(&self, review: &PadReview, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let target = &review.target;
        let demo = self.live.is_none();
        let original = review.clone();
        let back = button("pad-back", "Retour à l’aperçu", cx, move |s, w, cx| {
            if matches!(&s.modal, Some(Op::PadBacklight(r)) if **r == original) {
                s.open_op(Op::PadLighting(original.target.unit.clone()), w, cx);
            }
        })
        .h(px(34.))
        .px(px(10.))
        .child(bold("Retour à l’aperçu", 13., t.sub));
        let header = format!(
            "{} · Profil {} · Disposition {}",
            if demo { "Simulation" } else { "Tartarus V2 Pro" },
            target.profile,
            target.keymap
        );
        let mut panel = col().gap(px(14.)).child(bold(header, 14., t.text));
        let frame = match &review.frame {
            _ if !self.pad_current(target) => {
                return panel.child(text("Ferme cette fenêtre et actualise le pavé avec ⌘R.", 13., t.sub)).child(back);
            }
            Some(Ok(frame)) => frame,
            Some(Err(e)) => return panel.child(text(e.clone(), 13., t.sub)).child(back),
            None => return panel.child(text("Lecture du pavé et du profil enregistré…", 13., t.sub)).child(back),
        };
        let mut values = col().gap(px(10.)).bg(rgb(t.raised)).rounded(px(10.)).p(px(14.));
        for (name, l) in [("En direct", frame.live), ("Profil enregistré", frame.stored)] {
            values = values.child(
                row()
                    .child(text(name, 13., t.sub).flex_1())
                    .child(bold(label(l.effect), 14., t.text).w(px(115.)))
                    .child(text(format!("Luminosité  {}/255", l.level), 13., t.sub)),
            );
        }
        let mut choices = segments(t);
        for (i, effect) in [review.color, Some(Global::Spectrum)].into_iter().enumerate() {
            let Some(effect) = effect else { continue };
            let title =
                if i == 0 { format!("Touche {} · {}", review.selected + 1, label(effect)) } else { label(effect) };
            let selected = review.choice == Some(effect);
            let original = review.clone();
            choices = choices.child(
                segment_with_click(t, selected, true, ("pad-global", i), title.clone(), cx, move |s, event, _, cx| {
                    if event.click_count() == 1
                        && let Some(Op::PadBacklight(r)) = &mut s.modal
                        && **r == original
                    {
                        r.choice = Some(effect);
                        cx.notify();
                    }
                })
                .px(px(14.))
                .when_some(review.color.filter(|_| i == 0), |d, e| {
                    let Global::Fixed([r, g, b]) = e else { return d };
                    d.child(div().size(px(14.)).rounded_full().bg(rgb(u32::from_be_bytes([0, r, g, b]))))
                })
                .child(bold(title, 13., t.segment_ink(selected))),
            );
        }
        panel =
            panel.child(values).child(bold("Un seul effet pour tout le pavé", 15., t.text)).child(row().child(choices));
        if review.color.is_none() {
            panel = panel.child(text(
                "Pour choisir une couleur, reviens à l’aperçu et allume une touche en mode Fixe.",
                13.,
                t.sub,
            ));
        }
        let note = if frame.live.level == 0 {
            "La luminosité est à zéro. L’effet restera invisible."
        } else {
            "La luminosité et le profil enregistré restent inchangés."
        };
        panel = panel.child(text(note, 13., t.sub)).child(line(t));
        let mut actions = row().child(back).child(gap());
        if let Some(edit) = self.pad_edit(review) {
            let original = review.clone();
            let title = if demo { "Simuler sur tout le pavé" } else { "Appliquer sur tout le pavé" };
            actions = actions.child(
                button_with_click("pad-apply", title, cx, move |s, event, w, cx| {
                    if event.click_count() == 1 {
                        s.confirm_pad_light(&original, &edit, w, cx)
                    }
                })
                .px(px(14.))
                .h(px(35.))
                .bg(rgb(t.text))
                .child(bold(title, 13., t.bg)),
            );
        } else if review.choice == Some(frame.live.effect) {
            actions = actions.child(text("Effet déjà actif", 13., t.sub));
        }
        panel.child(actions)
    }

    pub(crate) fn pad_applied_panel(&self, edit: &PadEdit, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let verb = if self.live.is_none() { "Simulation" } else { "Effet vérifié sur le pavé" };
        col()
            .gap(px(14.))
            .child(bold(format!("{verb} · {}", label(edit.effect)), 15., t.text))
            .child(text("Luminosité et profil enregistré inchangés.", 13., t.sub))
            .child(
                row().child(gap()).child(
                    button("pad-done", "Terminer", cx, Self::close_op)
                        .h(px(34.))
                        .px(px(14.))
                        .bg(rgb(t.text))
                        .child(bold("Terminer", 13., t.bg)),
                ),
            )
    }
}

#[cfg(all(test, feature = "snapshots"))]
mod tests {
    use super::{App, Global, Op, PadFrame, PadLight, demo, interactions, snapshots};
    use gpui_kit::{AppContext, TestAppContext, test::TestWindowExt};

    #[gpui_kit::test]
    fn pad_light_demo_round_trip_is_separate_from_the_pattern(cx: &mut TestAppContext) {
        let (window, view) = interactions::mount(cx, 980., 620.);
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |s, cx| {
                s.session.units.push(demo::tartarus());
                s.session.select_slot(2);
                cx.notify();
            });
            w.render_frame(cx);
            w.click("device-lighting", cx);
            w.click("light-hex", cx);
            w.press("cmd-a", cx);
            w.input("#FF0080", cx);
            let id = "razer:DEMOPAD";
            let before = view.read(cx).lighting.3[id].pattern(cx).unwrap();
            w.click("pad-read-light", cx);
            assert!(w.find("pad-apply").bounds().bottom() <= w.viewport_size().height);
            w.press("enter", cx);
            assert!(view.read(cx).lighting.3[id].simulated.is_none());
            w.click(("pad-global", 1usize), cx);
            assert!(w.try_find("pad-apply").is_none());
            w.click("pad-back", cx);
            w.click("pad-read-light", cx);
            w.click("pad-apply", cx);
            let pad = &view.read(cx).lighting.3[id];
            assert_eq!(pad.simulated, Some(PadLight { effect: Global::Fixed([255, 0, 128]), level: 255 }));
            assert_eq!(pad.pattern(cx).unwrap(), before);
            assert!(pad.saved.is_none());
            w.click("pad-done", cx);
            w.click("device-lighting", cx);
            w.click(("light-motion", 1usize), cx);
            w.click("pad-read-light", cx);
            assert!(w.try_find(("pad-global", 0usize)).is_none());
            assert!(w.try_find("pad-apply").is_none());
            w.click(("pad-global", 1usize), cx);
            w.click("pad-apply", cx);
            assert_eq!(view.read(cx).lighting.3[id].simulated.unwrap().effect, Global::Spectrum);
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn pad_light_review_requires_current_target_fresh_token_and_click(cx: &mut TestAppContext) {
        let (window, view) = interactions::mount(cx, 980., 620.);
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |s, cx| {
                let mut inv = snapshots::reading(&["1532:02eb"]);
                snapshots::identify_pad(&mut inv.devices[0]);
                s.prepare_live();
                s.live.as_mut().unwrap().update(&mut s.session, inv);
                cx.notify();
            });
            w.render_frame(cx);
            let token = |cx: &App| view.read(cx).live.as_ref().unwrap().preview_token;
            let initial = token(cx);
            w.click("device-lighting", cx);
            view.update(cx, |s, cx| {
                s.session.units[0].reading.as_mut().unwrap().active = Some(2);
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find("pad-read-light").is_none());
            view.update(cx, |s, cx| {
                s.session.units[0].reading.as_mut().unwrap().active = Some(1);
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(token(cx), initial);
            w.click("pad-read-light", cx);
            let first = token(cx);
            assert!(first > initial);
            w.click("pad-back", cx);
            w.click("pad-read-light", cx);
            let second = token(cx);
            let target = view.read(cx).pad_target().unwrap();
            let live = PadLight { level: 42, effect: Global::Spectrum };
            let frame = PadFrame { target, live, stored: live };
            view.update(cx, |s, cx| s.finish_pad_light(first, Ok(frame.clone()), cx));
            w.render_frame(cx);
            assert!(w.try_find("pad-apply").is_none());
            view.update(cx, |s, cx| s.finish_pad_light(second, Ok(frame.clone()), cx));
            w.render_frame(cx);
            w.press("enter", cx);
            let Some(Op::PadBacklight(review)) = view.read(cx).modal.clone() else { panic!() };
            let edit = view.read(cx).pad_edit(&review).unwrap();
            w.click(("pad-global", 1usize), cx);
            view.update(cx, |s, cx| s.confirm_pad_light(&review, &edit, w, cx));
            assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
            w.click(("pad-global", 0usize), cx);
            view.update(cx, |s, cx| {
                let r = s.session.units[0].reading.as_mut().unwrap();
                r.active = Some(4);
                s.confirm_pad_light(&review, &edit, w, cx);
                assert!(s.live.as_ref().unwrap().test_command.is_none());
                s.session.units[0].reading.as_mut().unwrap().active = Some(frame.target.profile);
                cx.notify();
            });
            w.render_frame(cx);
            w.click("pad-apply", cx);
            let Some(neuron_runtime::HardwareCommand::PadLighting(actual)) =
                &view.read(cx).live.as_ref().unwrap().test_command
            else {
                panic!()
            };
            assert_eq!(actual.before, frame);
            assert_eq!(**actual, edit);
            assert_eq!(view.read(cx).live.as_ref().unwrap().test_scans, 0);
        })
        .unwrap();
    }
}
