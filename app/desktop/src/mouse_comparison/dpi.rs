//! Open the existing saved-stage editor with the displayed slot as its baseline.
//! The other slot supplies only the count and axes, never its raw table.
use super::*;

impl Studio {
    fn can_take_stages(&self, data: &Comparison) -> bool {
        self.session.native
            && !self.session.native_conflicts()
            && data.selected.is_empty()
            && !self.is_saving()
            && self.comparison_current(&data.targets)
    }

    fn take_stages(&mut self, expected: &Comparison, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Op::CompareMouse(current)) = &self.modal else { return };
        if current.as_ref() != expected || !self.can_take_stages(current) {
            return;
        }
        let Some(Ok([destination, source])) = &current.result else { return };
        let [left, right] = &current.targets;
        let axes: Vec<_> = source.dpi.axes().collect();
        if destination.dpi.profile() != left.profile
            || source.dpi.profile() != right.profile
            || destination.dpi.edit(&axes).is_none()
        {
            return;
        }
        self.show_presets(left.clone(), Ok(destination.dpi.clone()), w, cx);
        if let Some(Op::Presets(d)) = &mut self.modal {
            d.load_axes(&axes, w, cx);
        }
    }

    pub(super) fn stage_heading(&self, data: &Comparison, pair: &[Saved; 2], cx: &Context<Self>) -> Div {
        let t = self.theme;
        let [destination, source] = pair;
        let heading = row().h(px(34.)).flex_shrink_0().child(section("Sensibilité", t)).child(gap());
        if !self.session.native
            || self.session.native_conflicts()
            || self.is_saving()
            || destination.dpi.axes().eq(source.dpi.axes())
        {
            return heading;
        }
        if destination.dpi.edit(&source.dpi.axes().collect::<Vec<_>>()).is_none() {
            return heading.child(text("Paliers incompatibles avec les limites de saisie.", 12., t.sub));
        }
        if !data.selected.is_empty() {
            return heading.child(text("Décoche les boutons pour reprendre les paliers.", 12., t.sub));
        }
        let expected = data.clone();
        let label =
            format!("Reprendre les paliers · Profil {} → Profil {}", source.dpi.profile(), destination.dpi.profile());
        heading.child(
            button_with_click("copy-dpi", label.clone(), cx, move |s, event, w, cx| {
                if event.click_count() == 1 {
                    s.take_stages(&expected, w, cx);
                }
            })
            .h(px(29.))
            .px(px(10.))
            .gap(px(6.))
            .bg(rgb(t.raised))
            .hover(move |d| d.bg(rgb(t.hover)))
            .child(bold(label, 12., t.text))
            .child(icon("chevron-right", 13., t.sub)),
        )
    }
}

#[cfg(all(test, feature = "snapshots"))]
mod tests {
    use super::{Action, Op, Presets, Saved, demo, interactions, native::Value, snapshots};
    use gpui_kit::{AppContext, TestAppContext, px, test::TestWindowExt};

    fn source(n: u8) -> Presets {
        // Zero-based IDs, stage 1 selected, metadata specific to the source.
        Presets::parse(n, &[n, 1, 2, 0, 1, 144, 1, 144, 7, 9, 1, 3, 32, 3, 82, 1, 8]).unwrap()
    }

    #[gpui_kit::test]
    fn dpi_comparison_loads_only_axes_into_the_preview_and_keeps_button_edits(cx: &mut TestAppContext) {
        let (window, view) = interactions::mount(cx, 980., 620.);
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |studio, cx| {
                studio.session.native = true;
                studio.select_native_profile(1, cx);
                let s = &mut studio.session;
                s.selected = s.controls().iter().position(|c| c.position == 5).unwrap();
                s.stage(Value::Button(Action::Disabled));
                s.units[s.slot].reading.as_mut().unwrap().razer.as_mut().unwrap().slots[0].demo_presets =
                    Some(source(1));
                studio.compare_mouse(1, w, cx);
            });
            w.render_frame(cx);
            assert_eq!(w.find("copy-dpi").label(), Some("Reprendre les paliers · Profil 1 → Profil 2"));
            let row = ("comparison-row", 8usize);
            w.click(row, cx);
            assert_eq!(w.find(row).checked(), Some(true));
            assert!(w.try_find("copy-dpi").is_none());
            w.click(row, cx);
            for save in [false, true] {
                if save {
                    w.click("native-profiles", cx);
                    w.click("compare-mouse", cx);
                }
                w.click("copy-dpi", cx);
                assert!(w.try_find("write-presets").is_none());
                assert!(w.find("dpi-saved").label().unwrap().contains("Profil 2 · Palier 3"));
                w.click("confirm-op", cx);
                assert!(w.find("dpi-proposed").label().unwrap().ends_with("Profil 2 · Palier 2 · 800 × 850 DPI"));
                assert!(w.find("write-presets").bounds().bottom() <= px(620.));
                assert!(view.read(cx).session.native_profiles().unwrap().slots[1].demo_presets.is_none());
                if save {
                    w.click("write-presets", cx);
                } else {
                    w.press("escape", cx);
                }
                let s = &view.read(cx).session;
                let p = s.native_profiles().unwrap();
                assert_eq!((p.active, s.native_number(), s.native_count()), (1, Some(2), 1));
                assert_eq!(p.slots[0].demo_presets, Some(source(1)));
                let expected = demo::presets(2).edit(&[(400, 400), (800, 850)]).unwrap();
                assert_eq!(p.slots[1].demo_presets.as_ref(), save.then_some(expected.after()));
            }
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn dpi_comparison_double_click_does_not_remove_the_fifth_stage(cx: &mut TestAppContext) {
        let (window, view) = interactions::mount(cx, 980., 620.);
        cx.update_window(window, |_, w, cx| {
            let open =
                |studio: &mut super::Studio, w: &mut gpui_kit::Window, cx: &mut gpui_kit::Context<super::Studio>| {
                    studio.session.native = true;
                    studio.select_native_profile(1, cx);
                    let s = &mut studio.session;
                    let values = [(400, 450), (800, 850), (1600, 1600), (3200, 3200), (6400, 6400)];
                    s.units[s.slot].reading.as_mut().unwrap().razer.as_mut().unwrap().slots[0].demo_presets =
                        Some(demo::presets(1).edit(&values).unwrap().after().clone());
                    studio.compare_mouse(1, w, cx);
                };
            view.update(cx, |studio, cx| open(studio, w, cx));
            w.render_frame(cx);
            let from = w.find("copy-dpi").bounds();
            w.click("copy-dpi", cx);
            // At minimum height the fourth count segment can appear under the first click.
            let to = w.find(("dpi-count", 4usize)).bounds();
            let position = if from.intersects(&to) { from.intersect(&to).center() } else { from.center() };
            w.press("escape", cx);
            view.update(cx, |studio, cx| open(studio, w, cx));
            let clicks = gpui_kit::test::ClickOptions::new().with_count(2).with_offset(position - from.origin);
            w.click_with_options("copy-dpi", clicks, cx);
            assert_eq!(w.find(("dpi-count", 5usize)).selected(), Some(true));
            w.click(("dpi-count", 4usize), cx);
            assert_eq!(w.find(("dpi-count", 4usize)).selected(), Some(true));
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn dpi_comparison_needs_separate_review_and_confirmation_on_the_destination(cx: &mut TestAppContext) {
        use neuron_runtime::HardwareCommand as Cmd;
        let (window, view) = interactions::mount(cx, 980., 620.);
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |studio, cx| {
                let mut inv = snapshots::reading(&["razer:B2222"]);
                inv.devices[0].location = Some(42);
                studio.prepare_live();
                studio.live.as_mut().unwrap().update(&mut studio.session, inv);
                studio.session.native = true;
                studio.compare_mouse(3, w, cx);
                let token = studio.live.as_ref().unwrap().preview_token;
                let pair = [demo::presets(1), source(3)]
                    .map(|dpi| Saved { buttons: snapshots::razer_buttons(dpi.profile()), dpi });
                studio.finish_mouse_comparison(token, Ok(pair));
                cx.notify();
            });
            w.render_frame(cx);
            w.double_click("copy-dpi", cx);
            assert!(matches!(view.read(cx).modal, Some(Op::Presets(_))));
            assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
            w.double_click("confirm-op", cx);
            assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
            w.click("write-presets", cx);
            let Some(Cmd::SavePresets(target, edit)) = &view.read(cx).live.as_ref().unwrap().test_command else {
                panic!("expected a saved-stage command");
            };
            assert_eq!((target.unit.as_str(), target.active, target.profile), ("razer:B2222", 1, 1));
            assert_eq!(edit, &demo::presets(1).edit(&[(400, 400), (800, 850)]).unwrap());
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn dpi_comparison_rejects_stale_saves_and_unsupported_stages(cx: &mut TestAppContext) {
        let (window, view) = interactions::mount(cx, 980., 620.);
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |studio, _| {
                let mut inv = snapshots::reading(&["razer:B2222"]);
                inv.devices[0].location = Some(42);
                studio.prepare_live();
                studio.live.as_mut().unwrap().update(&mut studio.session, inv);
                studio.session.native = true;
            });
            let mut last = None;
            let mut same = demo::presets(3).bytes().to_vec();
            same[1] = 1;
            let incompatible = Presets::parse(3, &[3, 1, 1, 1, 1, 169, 1, 144, 0, 0]).unwrap();
            for (right, visible) in
                [(source(3), true), (incompatible, false), (Presets::parse(3, &same).unwrap(), false)]
            {
                view.update(cx, |studio, cx| {
                    studio.compare_mouse(3, w, cx);
                    let token = studio.live.as_ref().unwrap().preview_token;
                    let pair = [demo::presets(1), right]
                        .map(|dpi| Saved { buttons: snapshots::razer_buttons(dpi.profile()), dpi });
                    studio.finish_mouse_comparison(token, Ok(pair));
                    let Some(Op::CompareMouse(data)) = &studio.modal else { panic!() };
                    let expected = data.clone();
                    if let Some(old) = &last {
                        studio.take_stages(old, w, cx);
                    }
                    if visible {
                        for saving in [true, false] {
                            let live = studio.live.as_mut().unwrap();
                            live.busy = !saving;
                            live.docs.saving = saving;
                            studio.take_stages(&expected, w, cx);
                        }
                        studio.live.as_mut().unwrap().busy = false;
                    } else {
                        studio.take_stages(&expected, w, cx);
                    }
                    assert!(matches!(studio.modal, Some(Op::CompareMouse(_))));
                    last = Some(*expected);
                    cx.notify();
                });
                w.render_frame(cx);
                assert_eq!(w.try_find("copy-dpi").is_some(), visible);
            }
            assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
        })
        .unwrap();
    }
}
