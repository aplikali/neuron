//! Browsing replaces only the contents of the modal. Keep its original fields
//! until the user explicitly chooses a compatible set of axes.
use super::*;
use neuron_io::PresetBackup;

#[derive(Clone, PartialEq, Eq)]
pub(super) enum History {
    Loading(u64),
    Unavailable,
    TooManyFiles,
    Ready(Rc<[PresetBackup]>),
}

impl Draft {
    // Parsed axes alone miss invalid input, whitespace, linking changes and hidden rows.
    fn pristine(&self, cx: &App) -> bool {
        self.review.is_none()
            && self.count == self.before.axes().len()
            && self.fields.len() == self.count
            && self.fields.iter().zip(self.before.axes()).all(|(f, (x, y))| {
                f.x.read(cx).value().as_str() == x.to_string()
                    && match &f.y {
                        Some(field) => x != y && field.read(cx).value().as_str() == y.to_string(),
                        None => x == y && f.restorable_y(cx).is_none(),
                    }
            })
    }
}

fn demo_history(before: &Presets) -> Vec<PresetBackup> {
    [
        ("2026-12-18 · 16:22:05 UTC", vec![(400, 450), (800, 800), (1800, 1600), (3200, 3200)]),
        ("2026-12-12 · 09:14:30 UTC", vec![(600, 600), (1200, 1350)]),
    ]
    .into_iter()
    .filter(|(_, axes)| before.edit(axes).is_some())
    .map(|(date, axes)| PresetBackup { timestamp: date.into(), axes })
    .collect()
}

impl Studio {
    fn can_load(&self, d: &Draft, cx: &App) -> bool {
        !self.is_saving() && !self.inventory_pending() && self.current_presets(d) && d.pristine(cx)
    }

    fn browse_presets(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Op::Presets(d)) = &self.modal else { return };
        if d.history.is_some() || !self.can_load(d, cx) {
            return;
        }
        let Some(Op::Presets(d)) = &mut self.modal else { return };
        w.focus(&self.focus, cx);
        let Some(live) = &mut self.live else {
            d.history = Some(History::Ready(demo_history(&d.before).into()));
            return;
        };
        let Some(reader) = live.reader.clone() else {
            d.history = Some(History::Unavailable);
            return;
        };
        live.preview_token += 1;
        let token = live.preview_token;
        d.history = Some(History::Loading(token));
        let (target, before) = (d.target.clone(), d.before.clone());
        let task = cx.background_spawn(async move { reader.preset_backups(&target, &before) });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |studio, cx| {
                studio.finish_history(token, result, cx);
            });
        })
        .detach();
    }

    fn finish_history(&mut self, token: u64, result: std::io::Result<Vec<PresetBackup>>, cx: &mut Context<Self>) {
        let Some(Op::Presets(d)) = &self.modal else { return };
        if d.history != Some(History::Loading(token)) {
            return;
        }
        let ready = self.can_load(d, cx);
        if let Some(Op::Presets(d)) = &mut self.modal {
            d.history = ready.then(|| match result {
                Ok(rows) => History::Ready(rows.into()),
                Err(e) if e.kind() == std::io::ErrorKind::FileTooLarge => History::TooManyFiles,
                Err(_) => History::Unavailable,
            });
            cx.notify();
        }
    }

    fn load_preset_backup(&mut self, i: usize, preview: &Rc<[PresetBackup]>, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Op::Presets(d)) = &self.modal else { return };
        let Some(History::Ready(backups)) = &d.history else { return };
        let Some(backup) = preview.get(i) else { return };
        if !self.can_load(d, cx) || !Rc::ptr_eq(preview, backups) || d.before.edit(&backup.axes).is_none() {
            return;
        }
        if let Some(Op::Presets(d)) = &mut self.modal {
            d.load_axes(&backup.axes, w, cx);
            w.focus(&self.focus, cx);
        }
    }

    pub(super) fn history_button(&self, d: &Draft, cx: &Context<Self>) -> impl IntoElement + use<> {
        let enabled = self.can_load(d, cx);
        let hint = if self.inventory_pending() {
            "Actualisation en attente. Rouvre les paliers après l’actualisation pour consulter les sauvegardes."
        } else if d.fields.iter().take(d.count).any(|field| field.restorable_y(cx).is_some()) {
            "Une saisie Y est conservée. Sépare les axes pour la retrouver ou rouvre les paliers pour l’abandonner."
        } else {
            "Les sauvegardes sont accessibles avant toute modification des paliers."
        };
        button("dpi-history", "Sauvegardes", cx, Self::browse_presets)
            .h(px(35.))
            .px(px(12.))
            .bg(rgb(self.theme.raised))
            .when(!enabled, |b| b.opacity(0.45).cursor_default().tooltip(move |w, cx| Tooltip::new(hint).build(w, cx)))
            .child(bold("Sauvegardes", 13., self.theme.text))
    }

    pub(super) fn history_panel(&self, history: &History, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let title = if self.live.is_none() { "Sauvegardes simulées" } else { "Sauvegardes compatibles" };
        let mut panel = col().gap(px(10.)).child(bold(title, 15., t.text))
            .child(text("Seuls les paliers X × Y sont chargés dans l’éditeur. Le palier enregistré reste sélectionné ou, s’il disparaît, le dernier le remplace.", 13., t.sub));
        let message = match history {
            _ if self.inventory_pending() => "Actualisation en attente. Ferme cette fenêtre, puis rouvre les paliers.",
            History::TooManyFiles => {
                "Le dossier de sauvegardes contient plus de 4 096 éléments. Déplace les anciennes copies avant de réessayer."
            }
            History::Loading(_) => "Recherche des sauvegardes…",
            History::Unavailable => "Impossible de consulter les sauvegardes.",
            History::Ready(rows) if rows.is_empty() => "Aucune sauvegarde compatible avec des valeurs différentes.",
            History::Ready(rows) => {
                let mut list = col().id("dpi-backups").max_h(px(260.)).overflow_y_scroll().gap(px(5.));
                for (i, backup) in rows.iter().enumerate() {
                    let preview = rows.clone();
                    let axes: Vec<_> = backup.axes.iter().map(|(x, y)| format!("{x} × {y}")).collect();
                    let name = format!("Charger · {} · {}", backup.timestamp, axes.join(" · "));
                    list = list.child(
                        button_with_click(("load-preset", i), name, cx, move |s, e, w, cx| {
                            if e.click_count() == 1 {
                                s.load_preset_backup(i, &preview, w, cx);
                            }
                        })
                        .flex_col()
                        .items_start()
                        .bg(rgb(t.bg))
                        .hover(move |b| b.bg(rgb(t.hover)))
                        .p(px(10.))
                        .child(
                            row()
                                .w_full()
                                .child(bold(backup.timestamp.clone(), 13., t.text))
                                .child(gap())
                                .child(bold("Charger", 13., t.text)),
                        )
                        .child(row().w_full().children(axes.into_iter().map(|a| text(a, 12., t.sub).flex_1()))),
                    );
                }
                panel = panel.child(list);
                "Le chargement ne modifie pas la souris. Vérifie ensuite les paliers."
            }
        };
        panel.child(text(message, 13., t.sub)).child(line(t)).child(
            row().justify_end().child(
                button("back-presets", "Retour", cx, |s, _, _| {
                    if let Some(Op::Presets(d)) = &mut s.modal {
                        d.history = None;
                    }
                })
                .h(px(35.))
                .px(px(13.))
                .bg(rgb(t.raised))
                .child(bold("Retour", 13., t.text)),
            ),
        )
    }
}

#[cfg(all(test, feature = "snapshots"))]
mod tests {
    use super::{Cmd, History, Op, demo, demo_history, interactions, snapshots};
    use gpui_kit::{AppContext, TestAppContext, test::TestWindowExt};

    #[gpui_kit::test]
    fn saved_dpi_history_previews_then_loads_only_the_editor(cx: &mut TestAppContext) {
        let (window, view) = interactions::mount(cx, 1060., 680.);
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click("device-settings", cx);
            w.click("dpi-presets", cx);
            w.click("dpi-history", cx);
            assert!(w.try_find("confirm-op").is_none());
            assert_eq!(
                w.find(("load-preset", 1usize)).label(),
                Some("Charger · 2026-12-12 · 09:14:30 UTC · 600 × 600 · 1200 × 1350")
            );
            w.click("back-presets", cx);
            w.click("dpi-history", cx);
            w.click(("load-preset", 1usize), cx);
            assert!(w.find("confirm-op").visible());
            assert!(w.try_find("write-presets").is_none());
            let Some(Op::Presets(d)) = &view.read(cx).modal else { panic!() };
            assert_eq!(d.count, 2);
            assert_eq!(d.fields[1].values(cx), Some((1200, 1350)));
            assert_eq!(d.before, demo::presets(1));
            w.click("dpi-history", cx);
            assert!(w.try_find(("load-preset", 0usize)).is_none());
            w.double_click("confirm-op", cx);
            w.press("enter", cx);
            assert!(w.find("dpi-proposed").label().unwrap().ends_with("Palier 2 · 1200 × 1350 DPI"));
            assert!(w.find("dpi-live").label().unwrap().ends_with("Palier 3 · 1600 DPI"));
            assert!(view.read(cx).session.native_profiles().unwrap().slots[0].demo_presets.is_none());
            w.click("cancel-op", cx);
            w.click("confirm-op", cx);
            w.click("write-presets", cx);
            let session = &view.read(cx).session;
            let stored = session.native_profiles().unwrap().slots[0].demo_presets.as_ref().unwrap();
            assert_eq!(stored.selected(), 2);
            assert_eq!(stored.axes().collect::<Vec<_>>(), [(600, 600), (1200, 1350)]);
            let r = session.unit().reading.as_ref().unwrap();
            assert_eq!((r.active, r.dpi, r.stage), (Some(1), Some(1600), Some(3)));
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn saved_dpi_history_preserves_a_recoverable_y_draft(cx: &mut TestAppContext) {
        let (window, view) = interactions::mount(cx, 980., 620.);
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click("device-settings", cx);
            w.click("dpi-presets", cx);
            w.click(("preset-axes", 0usize), cx);
            w.click(("preset-axes", 0usize), cx);
            w.click("dpi-history", cx);
            w.click("back-presets", cx);
            w.click(("preset-axes", 0usize), cx);
            w.input("0450", cx);
            w.click(("preset-axes", 0usize), cx);
            w.click("dpi-history", cx);
            assert!(w.try_find("back-presets").is_none());
            w.click(("preset-axes", 0usize), cx);
            let Some(Op::Presets(d)) = &view.read(cx).modal else { panic!() };
            assert_eq!(d.fields[0].y.as_ref().unwrap().read(cx).value().as_str(), "0450");
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn saved_dpi_history_protects_raw_text_links_counts_and_late_edits(cx: &mut TestAppContext) {
        let (window, view) = interactions::mount(cx, 1060., 680.);
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click("device-settings", cx);
            w.click("dpi-presets", cx);
            view.update(cx, |studio, cx| {
                let Some(Op::Presets(d)) = &studio.modal else { panic!() };
                let x = d.fields[0].x.clone();
                for draft in ["0400", "400 ", "", "invalid", "450"] {
                    x.update(cx, |f, cx| f.set_value(draft, w, cx));
                    studio.browse_presets(w, cx);
                    let Some(Op::Presets(d)) = &studio.modal else { panic!() };
                    assert!(d.history.is_none());
                    assert_eq!(d.fields[0].x.read(cx).value().as_str(), draft);
                }
                x.update(cx, |f, cx| f.set_value("400", w, cx));
                studio.browse_presets(w, cx);
                let Some(Op::Presets(d)) = &studio.modal else { panic!() };
                let Some(History::Ready(preview)) = d.history.clone() else { panic!() };
                x.update(cx, |f, cx| f.set_value("123", w, cx));
                studio.load_preset_backup(0, &preview, w, cx);
                let Some(Op::Presets(d)) = &studio.modal else { panic!() };
                assert_eq!(d.fields[0].x.read(cx).value().as_str(), "123");
                x.update(cx, |f, cx| f.set_value("400", w, cx));
            });
            w.render_frame(cx);
            w.click("back-presets", cx);
            w.click(("preset-axes", 0usize), cx);
            w.click("dpi-history", cx);
            assert!(w.find(("preset-axes", 0usize)).visible());
            w.click(("preset-axes", 0usize), cx);
            w.click(("dpi-count", 4usize), cx);
            w.click("dpi-history", cx);
            assert!(w.find("confirm-op").visible());
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn saved_dpi_history_binds_late_results_and_review_to_the_current_preview(cx: &mut TestAppContext) {
        let (window, view) = interactions::mount(cx, 1060., 680.);
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |studio, cx| {
                let mut inv = snapshots::reading(&["razer:B2222"]);
                inv.devices[0].location = Some(42);
                studio.prepare_live();
                studio.live.as_mut().unwrap().update(&mut studio.session, inv);
                studio.session.native = true;
                studio.select_native_profile(2, cx);
                let target = studio.preset_editor_target(5).unwrap();
                let before = demo::presets(5);
                studio.show_presets(target.clone(), Ok(before.clone()), w, cx);
                let Some(Op::Presets(d)) = &mut studio.modal else { panic!() };
                d.history = Some(History::Loading(2));
                studio.finish_history(1, Ok(demo_history(&before)), cx);
                assert!(matches!(&studio.modal, Some(Op::Presets(d)) if d.history == Some(History::Loading(2))));
                studio.finish_history(2, Ok(demo_history(&before)), cx);
                let Some(Op::Presets(d)) = &studio.modal else { panic!() };
                let Some(History::Ready(preview)) = d.history.clone() else { panic!() };
                studio.select_native_profile(0, cx);
                assert_eq!(studio.preset_target(5), Some(target.clone()));
                assert!(studio.preset_editor_target(5).is_none());
                studio.load_preset_backup(0, &preview, w, cx);
                assert!(matches!(&studio.modal, Some(Op::Presets(d)) if d.pristine(cx)));
                studio.select_native_profile(2, cx);
                studio.inventory_changed(cx);
                studio.load_preset_backup(0, &preview, w, cx);
                assert!(matches!(&studio.modal, Some(Op::Presets(d)) if d.pristine(cx)));
                studio.show_presets(target.clone(), Ok(before.clone()), w, cx);
                assert!(matches!(studio.modal, Some(Op::Error(_))));
                studio.live.as_mut().unwrap().next_read = None;
                studio.show_presets(target, Ok(before.clone()), w, cx);
                let Some(Op::Presets(d)) = &mut studio.modal else { panic!() };
                d.history = Some(History::Loading(3));
                studio.finish_history(3, Ok(demo_history(&before)), cx);
                studio.load_preset_backup(0, &preview, w, cx);
                assert!(matches!(&studio.modal, Some(Op::Presets(d)) if d.pristine(cx)));
            });
            w.render_frame(cx);
            w.click(("load-preset", 0usize), cx);
            // An unrelated device notification must not strand the open editor.
            view.update(cx, |studio, cx| studio.inventory_changed(cx));
            w.render_frame(cx);
            assert!(w.find("dpi-saved").label().unwrap().starts_with("En mémoire · Profil 5"));
            w.click("confirm-op", cx);
            assert!(w.find("dpi-proposed").label().unwrap().ends_with("Palier 3 · 1800 × 1600 DPI"));
            assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
            w.click("cancel-op", cx);
            w.click("confirm-op", cx);
            assert!(w.find("dpi-proposed").label().unwrap().ends_with("Palier 3 · 1800 × 1600 DPI"));
            w.click("write-presets", cx);
            let Some(Cmd::SavePresets(target, edit)) = &view.read(cx).live.as_ref().unwrap().test_command else {
                panic!()
            };
            assert_eq!((target.profile, target.active, edit.before()), (5, 1, &demo::presets(5)));
            assert_eq!(edit.after().selected(), 3);
        })
        .unwrap();
    }
}
