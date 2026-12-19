//! Saved DPI stages are always read on demand from the chosen slot. The live
//! sensitivity controls and their table never supply values for a write.
mod history;
use super::*;
use editor::Op;
use gpui_kit::component::input::Input;
use hardware::DpiAxes;
use history::History;
use neuron_devices::razer::presets::{PresetEdit, Presets};
use neuron_io::PresetTarget;
use neuron_runtime::HardwareCommand as Cmd;

#[derive(Clone, PartialEq, Eq)]
pub struct Draft {
    target: PresetTarget,
    before: Presets,
    pub fields: Vec<DpiAxes>,
    count: usize,
    review: Option<PresetEdit>,
    history: Option<History>,
    shown: u8,
}

pub(super) fn label((x, y): (u16, u16)) -> String {
    if x == y { x.to_string() } else { format!("{x} × {y}") }
}

// Group stages with the same invalid axes, in order of first appearance.
fn invalid_stages(errors: &[(usize, &str)]) -> String {
    let mut groups: Vec<(&str, Vec<String>)> = Vec::new();
    for &(number, axes) in errors {
        if let Some((_, stages)) = groups.iter_mut().find(|(key, _)| *key == axes) {
            stages.push(number.to_string());
        } else {
            groups.push((axes, vec![number.to_string()]));
        }
    }
    groups
        .into_iter()
        .map(|(axes, stages)| {
            let label = if stages.len() == 1 { "Palier" } else { "Paliers" };
            format!("{label} {} ({axes})", stages.join(", "))
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

impl Draft {
    pub(super) fn load_axes(&mut self, axes: &[(u16, u16)], w: &mut Window, cx: &mut Context<Studio>) {
        self.fields = axes.iter().map(|&a| DpiAxes::new(a, w, cx)).collect();
        self.count = self.fields.len();
        self.history = None;
        cx.notify();
    }

    fn edit(&self, cx: &App) -> Option<PresetEdit> {
        let values = self.fields.iter().take(self.count).map(|f| f.values(cx)).collect::<Option<Vec<_>>>()?;
        self.before.edit(&values)
    }
}

impl Studio {
    pub(super) fn preset_target(&self, profile: u8) -> Option<PresetTarget> {
        let s = &self.session;
        let r = s.units.get(s.slot)?.reading.as_ref()?;
        let active = r.active?;
        let target = PresetTarget { unit: s.unit().id.0.clone(), address: r.address.clone(), active, profile };
        let profiles = r.razer.as_ref()?;
        let slots = &profiles.slots;
        (profiles.active == active
            && s.device_ready()
            && s.unit().identified
            && r.mouse
            && !r.bluetooth
            && [profile, active].iter().all(|n| slots.iter().any(|p| p.number == *n))
            && (self.live.is_none() || (r.serial_confirmed && target.supported())))
        .then_some(target)
    }

    // A read-only comparison can inspect any occupied slot. Editing is
    // limited to the active slot or the one previewed in the native editor.
    fn preset_editor_target(&self, profile: u8) -> Option<PresetTarget> {
        let target = self.preset_target(profile)?;
        let profiles = self.session.native_profiles()?;
        let shown = profiles.slots.get(profiles.selected)?.number;
        (profile == target.active || profile == shown).then_some(target)
    }

    pub(super) fn preset_button(&self, profile: Option<u8>, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let profile = profile?;
        let target = self.preset_editor_target(profile)?;
        let t = self.theme;
        Some(
            button("dpi-presets", "Paliers DPI enregistrés", cx, move |s, w, cx| {
                s.read_presets(target.clone(), w, cx)
            })
            .w_full()
            .h(px(34.))
            .px(px(8.))
            .gap(px(8.))
            .hover(move |d| d.bg(rgb(t.raised)))
            .child(icon("sliders-horizontal", 15., t.sub))
            .child(bold("Paliers DPI", 13., t.text))
            .child(gap())
            .child(text(
                if self.inventory_pending() { "Actualisation…".into() } else { format!("Profil {profile}") },
                12.,
                t.sub,
            ))
            .child(icon("chevron-right", 14., t.dim)),
        )
    }

    fn read_presets(&mut self, target: PresetTarget, w: &mut Window, cx: &mut Context<Self>) {
        let shown = self.session.native_number();
        let displayed = if self.modal == Some(Op::ManageNative) { shown } else { Some(target.active) };
        if self.is_saving()
            || self.inventory_pending()
            || displayed != Some(target.profile)
            || self.preset_editor_target(target.profile).as_ref() != Some(&target)
        {
            return;
        }
        let Some(live) = &mut self.live else {
            let slot =
                self.session.native_profiles().unwrap().slots.iter().find(|p| p.number == target.profile).unwrap();
            let table = slot.demo_presets.clone().unwrap_or_else(|| demo::presets(target.profile));
            return self.show_presets(target, Ok(table), w, cx);
        };
        live.preview_token += 1;
        let token = live.preview_token;
        let reader = live.reader.clone();
        self.open_op(Op::ReadingPresets(token), w, cx);
        if cfg!(test) {
            return;
        }
        let Some(reader) = reader else { return self.open_op(Op::Error("Le moteur est indisponible.".into()), w, cx) };
        let request = target.clone();
        let task = cx.background_spawn(async move { reader.dpi_presets(request) });
        cx.spawn_in(w, async move |view, cx| {
            let result = task.await;
            let _ = view.update_in(cx, |studio, w, cx| {
                if studio.modal == Some(Op::ReadingPresets(token)) {
                    if studio.session.native_number() == shown {
                        studio.show_presets(target, result, w, cx);
                    } else {
                        studio.open_op(Op::Error("Le profil affiché a changé. Rouvre les paliers.".into()), w, cx);
                    }
                }
            });
        })
        .detach();
    }

    pub(super) fn show_presets(
        &mut self,
        target: PresetTarget,
        result: Result<Presets, String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = match result {
            Err(e) => return self.open_op(Op::Error(e), w, cx),
            Ok(table)
                if !self.is_saving()
                    && !self.inventory_pending()
                    && table.profile() == target.profile
                    && self.preset_editor_target(target.profile).as_ref() == Some(&target) =>
            {
                table
            }
            _ => return self.open_op(Op::Error("La cible a changé. Actualise la souris avec ⌘R.".into()), w, cx),
        };
        let fields: Vec<_> = before.axes().map(|a| DpiAxes::new(a, w, cx)).collect();
        let shown = self.session.native_number().expect("checked mouse profile");
        let draft = Draft { target, count: fields.len(), before, fields, review: None, history: None, shown };
        self.open_op(Op::Presets(Box::new(draft)), w, cx);
    }

    // A queued refresh waits until the modal closes. Keep an existing edit
    // usable: the device thread rechecks the identity and table before saving.
    fn current_presets(&self, d: &Draft) -> bool {
        self.preset_editor_target(d.target.profile).as_ref() == Some(&d.target)
            && self.session.native_number() == Some(d.shown)
    }

    pub(super) fn confirm_presets(&mut self, reviewing: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Op::Presets(d)) = &self.modal else { return };
        if reviewing != d.review.is_some() || self.is_saving() || d.history.is_some() || !self.current_presets(d) {
            return;
        }
        let Some(edit) = d.edit(cx) else {
            return;
        };
        if let Some(review) = &d.review {
            if *review != edit {
                return;
            }
            let command = Cmd::SavePresets(d.target.clone(), edit);
            self.close_op(w, cx);
            self.run(command, cx);
        } else if let Some(Op::Presets(d)) = &mut self.modal {
            d.review = Some(edit);
            w.focus(&self.focus, cx);
            cx.notify();
        }
    }

    fn preset_summary(&self, d: &Draft, reading: &live::Reading) -> Div {
        let t = self.theme;
        let entry = |id: &'static str, source: String, stage: Option<u8>, value: String| {
            let stage = stage.map_or_else(|| "Palier inconnu".into(), |n| format!("Palier {n}"));
            row()
                .id(id)
                .test_support()
                .aria_label(format!("{source} · {stage} · {value}"))
                .child(text(source, 13., t.sub).w(px(215.)))
                .child(bold(stage, 13., t.text))
                .child(gap())
                .child(bold(value, 13., t.text))
        };
        let saved = |id, source: &str, table: &Presets| {
            let n = table.selected();
            let axes = table.axes().nth(usize::from(n - 1)).expect("validated saved stage");
            entry(id, format!("{source} · Profil {}", table.profile()), Some(n), format!("{} DPI", label(axes)))
        };
        let mut summary = col().bg(rgb(t.bg)).rounded(px(9.)).p(px(12.)).gap(px(6.)).child(saved(
            "dpi-saved",
            "En mémoire",
            &d.before,
        ));
        if let Some(edit) = &d.review {
            summary = summary.child(saved("dpi-proposed", "Après écriture", edit.after()));
        }
        // The scan may fall back to a stored table. Only a confirmed live
        // selector is meaningful here. The sensitivity can also be temporary.
        let stage = reading.editable_dpi().map(|(_, stage, _)| stage);
        let value = match (reading.dpi, reading.live_dpi_y) {
            (Some(x), Some(_)) => reading.dpi_label(x),
            (Some(x), None) => format!("X {x} DPI"),
            _ => "DPI inconnus".into(),
        };
        summary.child(line(t)).child(entry(
            "dpi-live",
            format!("Profil {} actif · Dernière lecture", d.target.active),
            stage,
            value,
        ))
    }

    pub(super) fn preset_panel(&self, d: &Draft, cx: &Context<Self>) -> Div {
        let t = self.theme;
        if !self.current_presets(d) {
            return text(
                "La souris ou le profil doit être vérifié. Ferme cette fenêtre, puis rouvre les paliers.",
                13.,
                t.sub,
            );
        }
        let profile = d.target.profile;
        let state = if profile == d.target.active { "actif" } else { "inactif" };
        let target = format!("Profil {profile} ({state}) · {}", self.session.unit().name);
        let reading = self.session.unit().reading.as_ref().unwrap();
        let mut panel =
            col().gap(px(12.)).child(bold(target, 14., t.text).truncate()).child(self.preset_summary(d, reading));
        if let Some(history) = &d.history {
            return panel.child(self.history_panel(history, cx));
        }
        let review = d.review.is_some();
        let mut list = col().gap(px(4.));
        let mut invalid = Vec::new();
        if let Some(edit) = &d.review {
            panel = panel.child(bold("Vérifier les modifications", 15., t.text));
            let (before, after) = (edit.before(), edit.after());
            for i in 0..before.axes().len().max(after.axes().len()) {
                let (old, new) = (before.axes().nth(i), after.axes().nth(i));
                if old == new {
                    continue;
                }
                let show = |v: Option<(u16, u16)>| v.map_or("—".into(), label);
                list = list.child(
                    row()
                        .gap(px(12.))
                        .h(px(30.))
                        .child(text(format!("Palier {}", i + 1), 13., t.sub))
                        .child(gap())
                        .child(text(show(old), 14., t.sub))
                        .child(icon("arrow-right", 15., t.dim))
                        .child(bold(show(new), 14., t.text)),
                );
            }
        } else {
            let count = d.count;
            let mut controls = segments(t);
            for n in 1..=5usize {
                controls = controls.child(
                    segment_with_click(
                        t,
                        count == n,
                        true,
                        ("dpi-count", n),
                        format!("{n} paliers"),
                        cx,
                        move |s, event, w, cx| {
                            if event.click_count() == 1
                                && let Some(Op::Presets(d)) = &mut s.modal
                                && d.review.is_none()
                                && d.history.is_none()
                            {
                                while d.fields.len() < n {
                                    d.fields.push(DpiAxes::new((1600, 1600), w, cx));
                                }
                                d.count = n;
                                w.focus(&s.focus, cx);
                                cx.notify();
                            }
                        },
                    )
                    .size(px(31.))
                    .child(bold(n.to_string(), 13., t.segment_ink(count == n))),
                );
            }
            panel = panel
                .child(row().child(bold("Nombre de paliers", 13., t.sub)).child(gap()).child(controls))
                .child(line(t));
            for (i, f) in d.fields.iter().take(count).enumerate() {
                let old = d.before.axes().nth(i);
                if let Some(axes) = f.invalid_axes(old, cx) {
                    invalid.push((i + 1, axes));
                }
                let changed = old != f.values(cx) || old.is_none();
                let axes = if f.y.is_some() { "X" } else { "X et Y" };
                let mut row = row()
                    .h(px(40.))
                    .gap(px(8.))
                    .child(bold(format!("Palier {}", i + 1), 13., if changed { t.text } else { t.sub }).w(px(58.)))
                    .child(text(old.map_or("Ajout".into(), label), 12., t.sub).w(px(93.)))
                    .child(text(axes, 12., t.sub))
                    .child(div().w(px(77.)).child(Input::new(&f.x).aria_label(format!("Palier {} DPI {axes}", i + 1))));
                if let Some(y) = &f.y {
                    row = row
                        .child(text("Y", 12., t.sub))
                        .child(div().w(px(77.)).child(Input::new(y).aria_label(format!("Palier {} DPI Y", i + 1))));
                }
                let action = if f.y.is_some() { "Lier Y à X" } else { "Séparer X et Y" };
                list = list.child(
                    row.child(gap()).child(
                        button_with_click(("preset-axes", i), action, cx, move |s, event, w, cx| {
                            if event.click_count() == 1
                                && let Some(Op::Presets(d)) = &mut s.modal
                                && d.review.is_none()
                                && d.history.is_none()
                                && let Some(field) = d.fields.get_mut(i)
                            {
                                field.toggle(w, cx);
                                cx.notify();
                            }
                        })
                        .h(px(30.))
                        .px(px(9.))
                        .bg(rgb(t.raised))
                        .child(bold(action, 12., t.text)),
                    ),
                );
            }
        }
        let valid = d.edit(cx).is_some();
        let hint = if review && self.live.is_none() {
            text("Démo · Modifications simulées uniquement.", 13., t.sub)
        } else if review {
            text(
                "Neuron sauvegardera les paliers avant l’écriture et les relira ensuite. Le profil actif ne changera pas.",
                13.,
                t.sub,
            )
        } else {
            hardware::dpi_hint(
                t,
                &invalid_stages(&invalid),
                "Chaque axe peut conserver sa valeur enregistrée, même hors de cette plage.",
            )
        };
        let cancel = if review { "Retour" } else { "Annuler" };
        let apply = if !review {
            "Vérifier"
        } else if self.live.is_none() {
            "Simuler"
        } else {
            "Écrire sur la souris"
        };
        panel.child(list).child(hint).child(line(t)).child(
            row()
                .justify_end()
                .gap(px(8.))
                .when(!review, |row| row.child(self.history_button(d, cx)).child(gap()))
                .child(
                    button("cancel-op", cancel, cx, move |s, w, cx| {
                        if review && let Some(Op::Presets(d)) = &mut s.modal {
                            d.review = None;
                            cx.notify();
                        } else {
                            s.close_op(w, cx);
                        }
                    })
                    .h(px(35.))
                    .px(px(13.))
                    .child(bold(cancel, 13., t.sub)),
                )
                .child(
                    button_with_click(
                        if review { "write-presets" } else { "confirm-op" },
                        apply,
                        cx,
                        move |s, event, w, cx| {
                            // A shorter review can put the write button under the first click.
                            if event.click_count() == 1 {
                                s.confirm_presets(review, w, cx);
                            }
                        },
                    )
                    .h(px(35.))
                    .px(px(13.))
                    .bg(rgb(t.text))
                    .when(!valid, |b| b.opacity(0.4).cursor_default())
                    .child(bold(apply, 13., t.bg)),
                ),
        )
    }
}
