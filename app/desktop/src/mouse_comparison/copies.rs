//! Dated copies of the saved mappings and axes, independently of any drafts.
use super::*;
use neuron_io::MouseSnapshot;

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Copies {
    target: PresetTarget,
    token: u64,
    state: State,
}

#[derive(Clone, PartialEq, Eq)]
enum State {
    Reading,
    Saving,
    SavedAfterChange,
    Failed(String),
    Ready(Rc<History>),
}

#[derive(PartialEq, Eq)]
struct History {
    current: Saved,
    copies: Vec<MouseSnapshot>,
    saved: bool,
}

impl History {
    fn load(reader: neuron_runtime::Reader, target: PresetTarget, save: Option<Saved>) -> Result<Self, String> {
        let saved = save.is_some();
        let current = if let Some(slot) = save {
            // Save exactly the reading that the user chose. No new device traffic.
            reader.save_mouse_snapshot(&target, &slot.buttons, &slot.dpi).map_err(|e| match e.kind() {
                std::io::ErrorKind::FileTooLarge => "Le dossier des sauvegardes ou la copie dépasse la limite.",
                _ => "Impossible d’enregistrer la copie locale.",
            })?;
            slot
        } else {
            // Confirm the same receiver, profile and table on both sides of the button read.
            let before = reader.dpi_presets(target.clone()).map_err(
                |_| "Impossible de vérifier le profil. Vérifie la connexion de la souris et actualise avec ⌘R.",
            )?;
            let slot = Saved::read(&reader, &target)?;
            if slot.buttons.is_empty() || slot.dpi != before {
                return Err(STALE.into());
            }
            slot
        };
        let copies = reader.mouse_snapshots(&target, &current.buttons).map_err(|e| {
            if saved {
                "Copie enregistrée. Impossible de relire la liste."
            } else if e.kind() == std::io::ErrorKind::FileTooLarge {
                "Trop de fichiers dans le dossier des sauvegardes."
            } else {
                "Impossible de consulter les copies locales."
            }
        })?;
        Ok(Self { current, copies, saved })
    }
}

impl Studio {
    fn copies_target(&self) -> Option<PresetTarget> {
        if (!cfg!(unix) && self.live.is_some())
            || self.page != Page::Configure
            || !self.session.native
            || self.is_saving()
            || self.inventory_pending()
        {
            return None;
        }
        self.preset_target(self.session.native_number()?)
    }

    fn demo_history(&mut self, target: &PresetTarget, save: Option<Saved>) -> History {
        let saved = save.is_some();
        let current = if let Some(slot) = save {
            let item = MouseSnapshot {
                timestamp: format!("Démo · Copie {}", self.demo_copies.len() + 1),
                buttons: slot.buttons.clone(),
                dpi: slot.dpi.clone(),
            };
            self.demo_copies.push((target.clone(), item));
            slot
        } else {
            let slot = self.session.native_profiles().unwrap().shown();
            Saved {
                buttons: slot.mappings.clone(),
                dpi: slot.demo_presets.clone().unwrap_or_else(|| demo::presets(slot.number)),
            }
        };
        let ids = |buttons: &[ButtonActions]| buttons.iter().map(|b| b.button).collect::<BTreeSet<_>>();
        let expected = ids(&current.buttons);
        let copies = self
            .demo_copies
            .iter()
            .rev()
            .filter(|(t, item)| t.unit == target.unit && t.profile == target.profile && ids(&item.buttons) == expected)
            .take(32)
            .map(|(_, item)| item.clone())
            .collect();
        History { current, copies, saved }
    }

    pub(crate) fn mouse_copies_button(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let t = self.theme;
        let target = self.copies_target()?;
        let n = target.profile;
        Some(
            button("mouse-copies", format!("Copies locales du profil {n}"), cx, move |s, w, cx| {
                if s.modal.is_none() || s.modal == Some(Op::ManageNative) {
                    s.load_copies(&target, None, w, cx);
                }
            })
            .w_full()
            .h(px(34.))
            .px(px(8.))
            .gap(px(8.))
            .hover(move |d| d.bg(rgb(t.raised)))
            .child(icon("copy", 15., t.sub))
            .child(bold("Copies locales", 13., t.text))
            .child(gap())
            .child(text(format!("Profil {n}"), 12., t.sub))
            .child(icon("chevron-right", 14., t.dim)),
        )
    }

    fn load_copies(&mut self, target: &PresetTarget, save: Option<Saved>, w: &mut Window, cx: &mut Context<Self>) {
        if self.copies_target().as_ref() != Some(target) {
            return;
        }
        self.dialog_scroll = ScrollHandle::new();
        let Some(live) = &mut self.live else {
            let history = self.demo_history(target, save);
            let data = Copies { target: target.clone(), token: 0, state: State::Ready(Rc::new(history)) };
            return self.open_op(Op::MouseCopies(Box::new(data)), w, cx);
        };
        live.preview_token += 1;
        let token = live.preview_token;
        let reader = live.reader.clone();
        let state = if save.is_some() { State::Saving } else { State::Reading };
        let data = Copies { target: target.clone(), token, state };
        self.open_op(Op::MouseCopies(Box::new(data)), w, cx);
        if cfg!(test) {
            return;
        }
        let Some(reader) = reader else { return self.open_op(Op::Error("Le moteur est indisponible.".into()), w, cx) };
        let request = target.clone();
        let task = cx.background_spawn(async move { History::load(reader, request, save) });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |studio, cx| {
                studio.finish_copies(token, result);
                cx.notify();
            });
        })
        .detach();
    }

    fn finish_copies(&mut self, token: u64, result: Result<History, String>) {
        let current = self.copies_target();
        let Some(Op::MouseCopies(data)) = &mut self.modal else { return };
        if data.token != token || !matches!(data.state, State::Reading | State::Saving) {
            return;
        }
        data.state =
            if current.as_ref() != Some(&data.target) || self.live.as_ref().is_none_or(|l| l.preview_token != token) {
                if data.state == State::Saving && result.is_ok() {
                    State::SavedAfterChange
                } else {
                    State::Failed(STALE.into())
                }
            } else {
                result.map_or_else(State::Failed, |h| State::Ready(Rc::new(h)))
            };
    }

    fn choose_copy(&mut self, expected: &Rc<History>, index: Option<usize>, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Op::MouseCopies(data)) = &self.modal else { return };
        let State::Ready(history) = &data.state else { return };
        if !Rc::ptr_eq(expected, history) || self.copies_target().as_ref() != Some(&data.target) {
            return;
        }
        let target = data.target.clone();
        let Some(index) = index else {
            if !history.saved {
                self.load_copies(&target, Some(history.current.clone()), w, cx);
            }
            return;
        };
        let Some(copy) = history.copies.get(index) else { return };
        if copy.dpi.profile() != target.profile || history.current.dpi.profile() != target.profile {
            return;
        }
        let local = Saved { buttons: copy.buttons.clone(), dpi: copy.dpi.clone() };
        let comparison = Comparison {
            targets: [target.clone(), target],
            token: data.token,
            result: Some(Ok([history.current.clone(), local])),
            filters: Filters::default(),
            snapshot: Some(copy.timestamp.clone()),
            selected: BTreeSet::new(),
        };
        self.dialog_scroll = ScrollHandle::new();
        self.open_op(Op::CompareMouse(Box::new(comparison)), w, cx);
    }

    pub(crate) fn mouse_copies_panel(&self, data: &Copies, cx: &Context<Self>) -> Div {
        let t = self.theme;
        const SAVED: &str = "Copie enregistrée. Ferme cette fenêtre et actualise avec ⌘R.";
        if self.copies_target().as_ref() != Some(&data.target) {
            let saved = data.state == State::SavedAfterChange || matches!(&data.state, State::Ready(h) if h.saved);
            let message = if saved { SAVED } else { STALE };
            return text(message, 13., t.sub);
        }
        let title = format!("Profil {} · {}", data.target.profile, self.session.unit().name);
        let mut panel = col().gap(px(12.)).child(bold(title, 14., t.text).truncate());
        let h = match &data.state {
            State::Reading => return panel.child(text("Lecture du profil et des copies locales…", 13., t.sub)),
            State::Saving => return panel.child(text("Enregistrement sur ce Mac…", 13., t.sub)),
            State::SavedAfterChange => return text(SAVED, 13., t.sub),
            State::Failed(message) => return panel.child(text(message.clone(), 13., t.sub)),
            State::Ready(h) => h,
        };
        let demo = self.live.is_none();
        let summary = if demo {
            "Démo · Les copies restent en mémoire pendant la session."
        } else {
            "La copie conserve sur ce Mac les boutons Standard et Hypershift et les paliers DPI lus à l’ouverture. Les brouillons et les réglages temporaires sont exclus."
        };
        panel = panel.child(text(summary, 13., t.sub));
        let current = &h.current;
        let stages = current.dpi.axes().len();
        let count =
            format!("{} boutons · {stages} palier{} DPI", current.buttons.len(), if stages == 1 { "" } else { "s" });
        let mut actions = row().child(text(count, 13., t.sub)).child(gap());
        if h.saved {
            actions = actions.child(bold("Copie créée", 13., t.green).id("copy-saved").test_support());
        } else {
            let expected = h.clone();
            let label = if demo { "Simuler une copie" } else { "Créer une copie locale" };
            actions = actions.child(
                button_with_click("save-copy", label, cx, move |s, e, w, cx| {
                    if e.click_count() == 1 {
                        s.choose_copy(&expected, None, w, cx);
                    }
                })
                .h(px(34.))
                .px(px(12.))
                .bg(rgb(t.text))
                .child(bold(label, 13., t.bg)),
            );
        }
        panel = panel.child(actions).child(line(t)).child(section("Copies disponibles", t));
        if h.copies.is_empty() {
            return panel.child(text("Aucune copie compatible pour cette souris et ce profil.", 13., t.sub));
        }
        let mut list =
            col().id("mouse-history").max_h(px(240.)).overflow_y_scroll().track_scroll(&self.dialog_scroll).gap(px(4.));
        for (i, copy) in h.copies.iter().enumerate() {
            let expected = h.clone();
            let axes = copy.dpi.axes().map(presets::label).collect::<Vec<_>>().join(" · ");
            let name = format!("Comparer avec la copie · {} · {axes} DPI", copy.timestamp);
            list = list.child(
                button_with_click(("compare-copy", i), name, cx, move |s, e, w, cx| {
                    if e.click_count() == 1 {
                        s.choose_copy(&expected, Some(i), w, cx);
                    }
                })
                .h(px(54.))
                .flex_shrink_0()
                .px(px(10.))
                .gap(px(8.))
                .bg(rgb(t.raised))
                .hover(move |d| d.bg(rgb(t.hover)))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(bold(copy.timestamp.clone(), 13., t.text))
                        .child(text(axes, 12., t.sub).truncate()),
                )
                .child(bold("Comparer", 13., t.text))
                .child(icon("chevron-right", 14., t.dim)),
            );
        }
        panel.child(list)
    }
}

#[cfg(all(test, feature = "snapshots"))]
mod tests {
    use super::{Action, Context, History, Op, Saved, State, Studio, Window, demo, interactions, native, snapshots};
    use gpui_kit::{AppContext, TestAppContext, test::TestWindowExt};

    #[gpui_kit::test]
    fn mouse_copies_keep_the_saved_slot_apart_from_drafts_and_stage_only_selected_rows(cx: &mut TestAppContext) {
        let (window, view) = interactions::mount(cx, 980., 620.);
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |studio, cx| {
                studio.session.native = true;
                studio.select_native_profile(1, cx);
                let s = &mut studio.session;
                s.selected = s.controls().iter().position(|c| c.position == 5).unwrap();
                s.stage(native::Value::Button(Action::Disabled));
                cx.notify();
            });
            w.render_frame(cx);
            w.click("native-profiles", cx);
            w.click("mouse-copies", cx);
            assert!(view.read(cx).demo_copies.is_empty());
            assert!(w.try_find(("compare-copy", 0usize)).is_none());
            w.double_click("save-copy", cx);
            assert!(w.find("copy-saved").visible());
            assert!(w.try_find("save-copy").is_none());
            w.press("escape", cx);
            view.update(cx, |studio, cx| {
                assert_eq!(studio.demo_copies.len(), 1);
                let (t, saved) = &studio.demo_copies[0];
                assert_eq!(t.profile, 2);
                let s = &mut studio.session;
                let slot = &mut s.units[s.slot].reading.as_mut().unwrap().razer.as_mut().unwrap().slots[1];
                assert_eq!(saved.buttons, slot.mappings);
                slot.mappings.iter_mut().find(|b| b.button == 3).unwrap().normal = Action::Disabled;
                let edit = saved.dpi.edit(&[(400, 450), (800, 800), (1600, 1600), (3200, 3200), (6400, 6400)]).unwrap();
                slot.demo_presets = Some(edit.after().clone());
                cx.notify();
            });
            w.render_frame(cx);
            w.click("native-profiles", cx);
            w.click("mouse-copies", cx);
            w.click(("compare-copy", 0usize), cx);
            assert!(w.try_find(("compare-slot", 1usize)).is_none());
            assert_eq!(w.find("copy-dpi").label(), Some("Reprendre les paliers · Copie locale → Profil 2"));
            w.click(("compare-category", 1usize), cx);
            assert!(w.try_find("copy-dpi").is_none());
            w.click("check-visible", cx);
            assert_eq!(w.find(("comparison-row", 8usize)).checked(), Some(true));
            w.click(("compare-category", 3usize), cx);
            assert_eq!(w.find("comparison-count").label(), Some("1 coché (dont 1 masqué)"));
            let add = w.find("stage-comparison").bounds();
            assert!(w.find("clear-comparison").bounds().right() < add.left());
            assert!(add.right() <= gpui_kit::px(980.) && add.bottom() <= gpui_kit::px(620.));
            assert!(w.try_find("copy-dpi").is_none());
            assert!(w.try_find("check-visible").is_none());
            w.click("clear-comparison", cx);
            assert!(w.find("copy-dpi").visible());
            w.click(("compare-category", 0usize), cx);
            w.click("check-visible", cx);
            w.click("stage-comparison", cx);
            view.update(cx, |studio, cx| {
                let s = &mut studio.session;
                assert_eq!((s.native_number(), s.native_count()), (Some(2), 2));
                assert_eq!(s.native_profiles().unwrap().active, 1);
                s.undo_native(false);
                assert_eq!(s.native_count(), 1);
                studio.select_native_profile(0, cx);
                cx.notify();
            });
            w.render_frame(cx);
            w.click("native-profiles", cx);
            w.click("mouse-copies", cx);
            assert!(w.try_find(("compare-copy", 0usize)).is_none());
            assert!(view.read(cx).live.is_none());
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn mouse_copies_ignore_late_lists_and_stale_clicks(cx: &mut TestAppContext) {
        let (window, view) = interactions::mount(cx, 980., 620.);
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |studio, cx| {
                let mut inv = snapshots::reading(&["razer:B2222"]);
                inv.devices[0].location = Some(42);
                studio.prepare_live();
                studio.live.as_mut().unwrap().update(&mut studio.session, inv);
                studio.session.native = true;
                let target = studio.copies_target().unwrap();
                let open = |studio: &mut Studio, w: &mut Window, cx: &mut Context<Studio>| {
                    studio.load_copies(&target, None, w, cx);
                    studio.live.as_ref().unwrap().preview_token
                };
                let original = open(studio, w, cx);
                studio.close_op(w, cx);
                let token = open(studio, w, cx);
                studio.finish_copies(original, Err("late".into()));
                let history = || History {
                    current: Saved { buttons: snapshots::razer_buttons(1), dpi: demo::presets(1) },
                    copies: vec![],
                    saved: false,
                };
                studio.finish_copies(token, Ok(history()));
                let Some(Op::MouseCopies(data)) = &studio.modal else { panic!() };
                let State::Ready(first) = &data.state else { panic!() };
                let first = first.clone();
                let next = open(studio, w, cx);
                studio.finish_copies(next, Ok(history()));
                studio.choose_copy(&first, None, w, cx);
                assert_eq!(studio.live.as_ref().unwrap().preview_token, next);
                let last = open(studio, w, cx);
                studio.inventory_changed(cx);
                studio.finish_copies(last, Ok(history()));
                let Some(Op::MouseCopies(data)) = &studio.modal else { panic!() };
                assert!(matches!(data.state, State::Failed(_)));
                let Some(Op::MouseCopies(data)) = &mut studio.modal else { panic!() };
                data.state = State::Saving;
                studio.finish_copies(last, Ok(History { saved: true, ..history() }));
                let Some(Op::MouseCopies(data)) = &studio.modal else { panic!() };
                assert!(matches!(data.state, State::SavedAfterChange));
                assert!(studio.live.as_ref().unwrap().test_command.is_none());
            });
        })
        .unwrap();
    }
}
