//! Local designs only become hardware edits after a fresh inspection and
//! a separate click on the exact set of changes shown in this dialog.
use super::*;
use neuron_devices::razer::brightness::{decode_effect, fixed};
use neuron_io::{LightingEdit, LightingFrame, LiveTarget, ZoneEdit, ZoneLight};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Both,
    Color,
    Level,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct LightReview {
    token: u64,
    target: LiveTarget,
    previous: State,
    selected: usize,
    all: bool,
    mode: Mode,
    frame: Option<LightingFrame>,
}

fn zone_name(naga: bool, index: usize) -> &'static str {
    ["Molette", "Logo", if naga { "Plaque 12" } else { "Contour du socle" }][index]
}

fn percent(raw: u8) -> u8 {
    ((u16::from(raw) * 100 + 127) / 255) as u8
}
fn raw(level: u8) -> u8 {
    ((u16::from(level) * 255 + 50) / 100) as u8
}

fn adjusted(mut value: ZoneLight, edit: ZoneEdit) -> ZoneLight {
    if let Some(color) = edit.color {
        value.effect = fixed(color);
    }
    if let Some(level) = edit.level {
        value.level = level;
    }
    value
}

fn label(value: ZoneLight) -> String {
    format!("{} · {} % ({})", effect_label(decode_effect(value.effect)), percent(value.level), value.level)
}

impl Designs {
    fn demo_frame(&self, target: &LiveTarget) -> LightingFrame {
        if let Some(last) = self.2.get(&key(&target.mouse))
            && &last.target == target
        {
            return last.clone();
        }
        let naga = target.mouse.active.is_none();
        let levels = if naga { [85, 64, 128] } else { [102, 96, 84] };
        let effects = if naga {
            [[3, 0, 0, 0, 0, 0, 0, 0, 0, 0], fixed([0x54, 0x8b, 0xff]), fixed([0xfa, 0x68, 0xc4])]
        } else {
            [fixed([0x27, 0xc3, 0x98]), fixed([0xff, 0x86, 0x0b]), [0xff; 10]]
        };
        let count = if naga && target.plate != Some(12) { 2 } else { 3 };
        let live: Vec<_> = (0..count).map(|i| ZoneLight { level: levels[i], effect: effects[i] }).collect();
        LightingFrame { target: target.clone(), stored: live.clone(), live }
    }

    pub(in crate::brightness) fn demo_reading(
        &self,
        t: &LightingTarget,
        plate: Option<u8>,
        kind: LightingRead,
        profile: u8,
    ) -> MouseLighting {
        let data = self.demo_frame(&LiveTarget { mouse: t.clone(), profile, plate });
        let z = &data.live;
        let effect = |z: &ZoneLight| decode_effect(z.effect).unwrap_or(Effect::Other);
        match (kind, t.active) {
            (LightingRead::StaticColors, None) => {
                MouseLighting::NagaColors { wheel: effect(&z[0]), logo: effect(&z[1]), plate12: z.get(2).map(effect) }
            }
            (LightingRead::StaticColors, Some(_)) => {
                MouseLighting::BasiliskColors { wheel: effect(&z[0]), logo: effect(&z[1]), underglow: effect(&z[2]) }
            }
            (LightingRead::Brightness, None) => {
                MouseLighting::Naga { wheel: z[0].level, logo: z[1].level, plate12: z.get(2).map(|v| v.level) }
            }
            (LightingRead::Brightness, Some(_)) => MouseLighting::Basilisk {
                wheel: data.stored[0].level,
                logo: data.stored[1].level,
                underglow: data.stored[2].level,
            },
        }
    }
}

impl Studio {
    fn live_light_target(&self, mouse: &LightingTarget) -> Option<LiveTarget> {
        if !self.can_read_brightness(mouse) || self.lighting.1.is_open() {
            return None;
        }
        let r = self.session.unit().reading.as_ref()?;
        let profile = r.active?;
        let plate = if mouse.active.is_none() { Some(r.naga_plate_buttons?) } else { None };
        let target = LiveTarget { mouse: mouse.clone(), profile, plate };
        (target.supported() || self.live.is_none()).then_some(target)
    }

    pub(super) fn review_lighting_button(
        &self,
        mouse: &LightingTarget,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let target = self.live_light_target(mouse)?;
        let t = self.theme;
        let title = if self.live.is_none() { "Simuler…" } else { "Appliquer sur la souris…" };
        let original = self.modal.clone();
        Some(
            button_with_click("light-review", title, cx, move |s, event, w, cx| {
                if event.click_count() == 1
                    && s.modal == original
                    && s.live_light_target(&target.mouse).as_ref() == Some(&target)
                {
                    s.start_light_review(target.clone(), w, cx);
                }
            })
            .h(px(34.))
            .px(px(12.))
            .bg(rgb(t.raised))
            .hover(move |d| d.bg(rgb(t.hover)))
            .child(bold(title, 13., t.text)),
        )
    }

    fn start_light_review(&mut self, target: LiveTarget, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Op::LightingPreview(_, previous)) = &self.modal else { return };
        let count = self.zone_count();
        if (target.plate.is_none() || target.plate == Some(12)) != (count == 3) {
            self.open_op(Op::Error("La plaque a changé. Actualise avec ⌘R avant de reprendre l’aperçu.".into()), w, cx);
            return;
        }
        let Some(design) = self.lighting.0.get(&key(&target.mouse)) else { return };
        let selected = design.selected.min(count - 1);
        let field = &design.fields[selected];
        let mode = if target.plate.is_some() {
            Mode::Color
        } else if field.enabled && field.motion == Motion::Fixed {
            Mode::Both
        } else {
            Mode::Level
        };
        let mut review = LightReview {
            token: 0,
            target: target.clone(),
            previous: previous.clone(),
            selected,
            all: false,
            mode,
            frame: None,
        };
        if let Some(live) = &mut self.live {
            live.preview_token += 1;
            review.token = live.preview_token;
        } else {
            review.frame = Some(self.lighting.demo_frame(&target));
        }
        let token = review.token;
        self.open_op(Op::ReviewLighting(Box::new(review)), w, cx);
        let Some(live) = &self.live else { return };
        if cfg!(test) {
            return;
        }
        let Some(reader) = live.reader.clone() else {
            self.open_op(Op::Error("Le moteur est indisponible.".into()), w, cx);
            return;
        };
        let task = cx.background_spawn(async move { reader.inspect_lighting(target) });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |studio, cx| studio.finish_light_review(token, result, cx));
        })
        .detach();
    }

    fn finish_light_review(&mut self, token: u64, result: Result<LightingFrame, String>, cx: &mut Context<Self>) {
        let Some(Op::ReviewLighting(review)) = &self.modal else { return };
        if review.token != token || review.frame.is_some() {
            return;
        }
        let current = self.live_light_target(&review.target.mouse).as_ref() == Some(&review.target)
            && self.live.as_ref().is_some_and(|l| l.preview_token == token);
        match result {
            Ok(frame) if current && frame.target == review.target => {
                let mut next = review.clone();
                next.frame = Some(frame);
                self.modal = Some(Op::ReviewLighting(next));
            }
            Err(msg) => self.modal = Some(Op::Error(msg)),
            _ => self.modal = Some(Op::Error("La lecture a été interrompue. Actualise la souris avec ⌘R.".into())),
        }
        cx.notify();
    }

    fn lighting_edit(&self, review: &LightReview, cx: &App) -> Result<LightingEdit, &'static str> {
        let target = &review.target;
        let frame = review.frame.as_ref().ok_or("Lecture de l’éclairage…")?;
        let design = self.lighting.0.get(&key(&target.mouse)).ok_or("Aperçu indisponible.")?;
        let count = frame.live.len();
        if !(2..=3).contains(&count)
            || design.selected.min(count - 1) != review.selected
            || frame.target != *target
            || self.live_light_target(&target.mouse).as_ref() != Some(target)
        {
            return Err("La souris ou la plaque a changé. Actualise avec ⌘R.");
        }
        if target.plate.is_some() && review.mode != Mode::Color {
            return Err("La luminosité en direct de la Naga reste à vérifier. Seule la couleur fixe est disponible.");
        }
        let mut changes = vec![ZoneEdit::default(); count];
        for (i, edit) in changes.iter_mut().enumerate() {
            if !review.all && i != review.selected {
                continue;
            }
            let field = &design.fields[i];
            if review.mode != Mode::Level {
                if !field.enabled || field.motion != Motion::Fixed {
                    return Err(if target.plate.is_some() {
                        "Choisis « Fixe » et allume chaque zone à colorer dans l’aperçu de la Naga."
                    } else {
                        "Choisis « Fixe » et allume chaque zone à colorer, ou règle seulement la luminosité."
                    });
                }
                let light = field.value(cx).ok_or("Corrige la couleur dans l’aperçu local.")?;
                let [_, r, g, b] = light.color.to_be_bytes();
                edit.color = Some([r, g, b]);
            }
            if review.mode != Mode::Color {
                edit.level = Some(if field.enabled { raw(field.percent(cx)) } else { 0 });
            }
        }
        Ok(LightingEdit { before: frame.clone(), changes })
    }
}

impl Studio {
    fn choose_light_scope(&mut self, expected: &LightReview, all: bool, mode: Mode, cx: &mut Context<Self>) {
        if let Some(Op::ReviewLighting(review)) = &mut self.modal
            && **review == *expected
        {
            review.all = all;
            review.mode = mode;
            cx.notify();
        }
    }

    fn confirm_lighting(
        &mut self,
        expected: &LightReview,
        edit: &LightingEdit,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(&self.modal, Some(Op::ReviewLighting(r)) if **r == *expected)
            || self.lighting_edit(expected, cx).as_ref() != Ok(edit)
            || !has_changes(edit)
        {
            return;
        }
        self.close_op(w, cx);
        if self.live.is_none() {
            let mut frame = edit.before.clone();
            for (value, patch) in frame.live.iter_mut().zip(&edit.changes) {
                *value = adjusted(*value, *patch);
            }
            self.lighting.2.insert(key(&frame.target.mouse), frame);
            self.open_op(Op::LightingApplied, w, cx);
        } else {
            self.run(neuron_runtime::HardwareCommand::LiveLighting(Box::new(edit.clone())), cx);
        }
    }

    pub(crate) fn light_review_panel(&self, review: &LightReview, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let target = &review.target;
        let naga = target.mouse.active.is_none();
        let demo = self.live.is_none();
        if self.live_light_target(&target.mouse).as_ref() != Some(target) {
            return text("La souris ou la plaque a changé. Ferme cette fenêtre et actualise avec ⌘R.", 13., t.sub);
        }
        let Some(frame) = &review.frame else {
            return text("Lecture des zones et du profil enregistré…", 14., t.sub);
        };
        let title = if demo { "Simulation" } else { "En direct" };
        let mut panel = col().gap(px(12.)).child(
            row()
                .gap(px(10.))
                .child(bold(self.session.unit().name.clone(), 15., t.text).truncate())
                .child(gap())
                .child(text(format!("{title} · Profil actif {}", target.profile), 13., t.sub)),
        );
        let mut scope = segments(t);
        for (i, (name, all)) in
            [(zone_name(naga, review.selected), false), ("Toutes les zones", true)].into_iter().enumerate()
        {
            let original = review.clone();
            let selected = review.all == all;
            scope = scope.child(
                segment_with_click(t, selected, true, ("light-scope", i), name, cx, move |s, event, _, cx| {
                    if event.click_count() == 1 {
                        s.choose_light_scope(&original, all, original.mode, cx)
                    }
                })
                .px(px(12.))
                .child(bold(name, 13., t.segment_ink(selected))),
            );
        }
        let mut options = segments(t);
        for (i, (name, mode)) in
            [("Couleur et luminosité", Mode::Both), ("Couleur", Mode::Color), ("Luminosité", Mode::Level)]
                .into_iter()
                .enumerate()
        {
            let original = review.clone();
            let selected = review.mode == mode;
            options = options.child(
                segment_with_click(t, selected, true, ("light-mode", i), name, cx, move |s, event, _, cx| {
                    if event.click_count() == 1 {
                        s.choose_light_scope(&original, original.all, mode, cx)
                    }
                })
                .px(px(12.))
                .child(bold(name, 13., t.segment_ink(selected))),
            );
        }
        panel = panel
            .child(row().child(bold("Zones", 13., t.text)).child(gap()).child(scope))
            .child(row().child(bold("Réglage", 13., t.text)).child(gap()).map(|r| {
                if naga {
                    r.child(text("Couleur fixe uniquement · Luminosité inchangée", 13., t.sub))
                } else {
                    r.child(options)
                }
            }))
            .child(line(t));
        let result = self.lighting_edit(review, cx);
        let mut rows = col().gap(px(5.));
        if let Ok(edit) = &result {
            rows = rows.child(
                row()
                    .px(px(8.))
                    .child(text("Zone", 12., t.sub).w(px(150.)))
                    .child(text("Actuel · % (0–255)", 12., t.sub).w(px(222.)))
                    .child(text("Après application", 12., t.sub)),
            );
            for (i, (&value, &change)) in frame.live.iter().zip(&edit.changes).enumerate() {
                if !review.all && i != review.selected {
                    continue;
                }
                let name = zone_name(naga, i);
                let next = adjusted(value, change);
                let old = label(value);
                let new = if value == next { "Inchangée".into() } else { label(next) };
                rows = rows.child(
                    row()
                        .id(("light-delta", i))
                        .test_support()
                        .aria_label(format!("{name} · {old} → {new}"))
                        .rounded(px(7.))
                        .h(px(36.))
                        .px(px(8.))
                        .bg(rgb(t.raised))
                        .child(bold(name, 13., t.text).w(px(150.)))
                        .child(text(old, 13., t.sub).w(px(222.)))
                        .child(bold(new, 13., t.text)),
                );
            }
        }
        let note = match &result {
            Err(msg) => *msg,
            Ok(edit) if !has_changes(edit) => "Ces réglages sont déjà appliqués.",
            Ok(_) if demo => "Simulation dans Neuron. Aucun appareil ne sera modifié.",
            _ => "Neuron sauvegarde l’état initial sans restauration automatique. Chaque changement est vérifié.",
        };
        let warning = if naga {
            "Un changement de plaque ou de profil peut réinitialiser l’éclairage. Actualise avec ⌘R avant de le réappliquer."
        } else {
            "Le profil enregistré reste intact. L’éclairage peut changer à la reconnexion ou au changement de profil."
        };
        panel = panel
            .child(rows)
            .child(text(note, 13., t.text).id("light-review-note").test_support().aria_label(note))
            .child(text(warning, 13., t.sub))
            .child(line(t));
        let original = review.clone();
        let mut footer = row()
            .gap(px(10.))
            .child(
                button("light-back", "Retour à l’aperçu", cx, move |s, w, cx| {
                    if matches!(&s.modal, Some(Op::ReviewLighting(r)) if **r == original) {
                        s.open_op(Op::LightingPreview(original.target.mouse.clone(), original.previous.clone()), w, cx);
                    }
                })
                .h(px(35.))
                .px(px(10.))
                .child(bold("Retour à l’aperçu", 13., t.sub)),
            )
            .child(gap());
        if let Ok(edit) = result
            && has_changes(&edit)
        {
            let original = review.clone();
            let action = if demo { "Simuler" } else { "Appliquer sur la souris" };
            footer = footer.child(
                button_with_click("apply-light", action, cx, move |s, event, w, cx| {
                    if event.click_count() == 1 {
                        s.confirm_lighting(&original, &edit, w, cx);
                    }
                })
                .h(px(35.))
                .px(px(14.))
                .bg(rgb(t.text))
                .child(bold(action, 13., t.bg)),
            );
        }
        panel.child(footer)
    }
}
fn has_changes(edit: &LightingEdit) -> bool {
    edit.before.live.iter().zip(&edit.changes).any(|(&a, &b)| adjusted(a, b) != a)
}

#[cfg(test)]
mod tests;
