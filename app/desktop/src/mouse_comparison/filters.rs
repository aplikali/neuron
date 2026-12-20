//! Filters only change the view. A pick is always a physical button and layer,
//! even when its row is hidden or the source records arrive in a different order.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Category {
    All,
    Standard,
    Hypershift,
    Dpi,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Filters {
    pub(super) all: bool,
    category: Category,
    area: Area,
}

impl Default for Filters {
    fn default() -> Self {
        Self { all: false, category: Category::All, area: Area::All }
    }
}

impl Filters {
    pub(super) fn scoped(self) -> bool {
        self.category != Category::All || self.area != Area::All
    }

    pub(super) fn includes(self, row: &Entry) -> bool {
        let category = match row.at {
            None => Category::Dpi,
            Some((0, _)) => Category::Standard,
            Some(_) => Category::Hypershift,
        };
        (self.all || row.different || row.incomplete)
            && (self.category == Category::All || self.category == category)
            && (self.area == Area::All || self.area == row.area)
    }

    fn choices(
        self,
        id: &'static str,
        options: impl IntoIterator<Item = (Self, String)>,
        t: Palette,
        cx: &Context<Studio>,
    ) -> Div {
        let mut group = segments(t);
        for (i, (next, label)) in options.into_iter().enumerate() {
            let on = next == self;
            group = group.child(
                segment(t, on, (id, i), label.clone(), cx, move |s, _, _| {
                    if let Some(Op::CompareMouse(d)) = &mut s.modal
                        && d.filters == self
                        && !on
                    {
                        d.filters = next;
                        s.dialog_scroll = ScrollHandle::new();
                    }
                })
                .h(px(28.))
                .px(px(9.))
                .child(bold(label, 12., t.segment_ink(on))),
            );
        }
        group
    }

    pub(super) fn differences(self, t: Palette, cx: &Context<Studio>) -> Div {
        let options = [(false, "Différences"), (true, "Tout")].map(|(all, label)| (Self { all, ..self }, label.into()));
        self.choices("compare-filter", options, t, cx)
    }

    pub(super) fn categories(self, naga: bool, t: Palette, cx: &Context<Studio>) -> Div {
        use Category::*;
        let options = [(All, "Ensemble"), (Standard, "Standard"), (Hypershift, "Hypershift"), (Dpi, "DPI")].map(
            |(category, label)| {
                let area = if category == Dpi { Area::All } else { self.area };
                (Self { category, area, ..self }, label.into())
            },
        );
        let mut bar = row().child(self.choices("compare-category", options, t, cx));
        if naga && self.category != Dpi {
            let areas = [Area::All, Area::Top, Area::Plate(2), Area::Plate(6), Area::Plate(12)]
                .map(|area| (Self { area, ..self }, area.label()));
            bar = bar.child(gap()).child(self.choices("compare-area", areas, t, cx));
        }
        bar
    }
}

impl Studio {
    pub(super) fn can_select_buttons(&self) -> bool {
        self.session.native && !self.is_saving() && !self.session.native_conflicts()
    }

    pub(super) fn check_buttons(&mut self, expected: &Comparison, buttons: &[native::Location], checked: bool) {
        let Some(Ok(pair)) = &expected.result else { return };
        if !self.can_select_buttons() || !self.comparison_current(&expected.targets, expected.snapshot.is_some()) {
            return;
        }
        let Some(Op::CompareMouse(current)) = &mut self.modal else { return };
        if current.as_ref() != expected
            || buttons.iter().any(|&at| self.session.can_copy_mouse_button(pair, at).is_err())
        {
            return;
        }
        for &at in buttons {
            if checked {
                current.selected.insert(at);
            } else {
                current.selected.remove(&at);
            }
        }
    }

    pub(super) fn comparison_actions(
        &self,
        expected: &Rc<Comparison>,
        visible: &[native::Location],
        summary: String,
        cx: &Context<Self>,
    ) -> Div {
        let t = self.theme;
        let summary = bold(summary.clone(), 13., t.text).id("comparison-summary").test_support().aria_label(summary);
        let mut actions = row().gap(px(8.)).h(px(30.)).child(summary).child(gap());
        if !visible.is_empty() {
            for (id, label, check) in
                [("check-visible", "Cocher les visibles", true), ("uncheck-visible", "Décocher les visibles", false)]
            {
                let expected = expected.clone();
                let buttons = visible.to_vec();
                actions = actions.child(
                    button(id, label, cx, move |s, _, _| s.check_buttons(&expected, &buttons, check))
                        .h(px(30.))
                        .px(px(10.))
                        .bg(rgb(t.raised))
                        .hover(move |d| d.bg(rgb(t.hover)))
                        .child(bold(label, 12., t.text)),
                );
            }
        }
        actions
    }

    pub(super) fn selection_count(&self, expected: &Rc<Comparison>, hidden: usize, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let n = expected.selected.len();
        let mut label = if n == 1 { "1 coché".into() } else { format!("{n} cochés") };
        if hidden > 0 {
            label.push_str(&format!(" (dont {hidden} masqué{})", if hidden > 1 { "s" } else { "" }));
        }
        let mut status = row()
            .gap(px(8.))
            .child(bold(label.clone(), 13., t.text).id("comparison-count").test_support().aria_label(label));
        if hidden > 0 {
            let expected = expected.clone();
            status = status.child(
                button("clear-comparison", "Tout décocher", cx, move |s, _, _| {
                    if let Some(Op::CompareMouse(d)) = &mut s.modal
                        && d.as_ref() == expected.as_ref()
                    {
                        d.selected.clear();
                    }
                })
                .h(px(30.))
                .px(px(8.))
                .hover(move |d| d.bg(rgb(t.hover)))
                .child(bold("Tout décocher", 12., t.sub)),
            );
        }
        status
    }
}

#[cfg(all(test, feature = "snapshots"))]
mod tests {
    use super::{Action, Op, Saved, demo, interactions, native, snapshots};
    use gpui_kit::{AppContext, TestAppContext, px, test::TestWindowExt};

    #[gpui_kit::test]
    fn naga_batches_follow_the_layer_and_physical_plate_at_minimum_size(cx: &mut TestAppContext) {
        let (window, view) = interactions::mount(cx, 980., 620.);
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |studio, cx| {
                let mut inv = snapshots::reading(&["1532:00e8"]);
                let d = &mut inv.devices[0];
                d.naga_plate_buttons = Some(6);
                d.id = "razer:X2222".into();
                d.serial = Some("X2222".into());
                d.location = Some(42);
                studio.prepare_live();
                studio.live.as_mut().unwrap().update(&mut studio.session, inv);
                studio.session.native = true;
                studio.compare_mouse(2, w, cx);
                let token = studio.live.as_ref().unwrap().preview_token;
                let buttons = &studio.session.native_profiles().unwrap().shown().mappings;
                let mut pair = [1, 2].map(|n| Saved { buttons: buttons.clone(), dpi: demo::presets(n) });
                let source = &mut pair[1].buttons;
                source.reverse();
                let action = Action::Media { media: neuron_core::MediaKey::NextTrack };
                for id in [3, 4, 57, 64, 80, 81] {
                    source.iter_mut().find(|b| b.button == id).unwrap().normal = action.clone();
                }
                source.iter_mut().find(|b| b.button == 80).unwrap().hypershift = action;
                source.iter_mut().find(|b| b.button == 82).unwrap().normal = Action::Dpi { step: 3 };
                source.iter_mut().find(|b| b.button == 83).unwrap().normal = Action::Unknown { kind: 42, data: vec![] };
                source.push(source.iter().find(|b| b.button == 84).unwrap().clone());
                source.retain(|b| b.button != 85);
                studio.finish_mouse_comparison(token, Ok(pair));
                cx.notify();
            });
            w.render_frame(cx);
            let area = |i: usize| ("compare-area", i);
            let category = |i: usize| ("compare-category", i);
            assert!(w.find(area(4)).bounds().right() <= w.find(("compare-filter", 1usize)).bounds().right());
            assert!(w.find(category(3)).bounds().right() < w.find(area(0)).bounds().left());
            assert!(w.find(("compare-filter", 0usize)).bounds().top() >= px(0.));
            w.click(category(1), cx);
            w.click(area(3), cx);
            assert_eq!(w.find("comparison-summary").label(), Some("3 différences · 3 à vérifier"));
            w.click("check-visible", cx);
            assert_eq!(w.find("comparison-count").label(), Some("2 cochés"));
            w.click(("compare-filter", 1usize), cx);
            w.click("check-visible", cx);
            assert_eq!(w.find("comparison-count").label(), Some("2 cochés"));
            w.click(category(2), cx);
            assert_eq!(w.find("comparison-summary").label(), Some("1 différence · 2 à vérifier"));
            assert_eq!(w.find("comparison-count").label(), Some("2 cochés (dont 2 masqués)"));
            w.click("check-visible", cx);
            assert_eq!(w.find("comparison-count").label(), Some("3 cochés (dont 2 masqués)"));
            w.click(category(1), cx);
            w.click("uncheck-visible", cx);
            assert_eq!(w.find("comparison-count").label(), Some("1 coché (dont 1 masqué)"));
            for index in [1, 2, 4] {
                w.click(area(index), cx);
                w.click("check-visible", cx);
            }
            assert_eq!(w.find("comparison-count").label(), Some("4 cochés (dont 3 masqués)"));
            assert!(w.find("stage-comparison").bounds().bottom() <= px(620.));
            assert!(w.find("clear-comparison").bounds().right() < w.find("stage-comparison").bounds().left());
            w.click("stage-comparison", cx);
            view.update(cx, |studio, _| {
                let s = &mut studio.session;
                let changes = s.draft().unwrap().changes().map(|(at, _, _)| at).collect::<Vec<_>>();
                assert_eq!(changes, [(0, 3), (0, 4), (0, 64), (1, 80)]);
                s.undo_native(false);
                assert!(!s.native_dirty());
                assert!(studio.live.as_ref().unwrap().test_command.is_none());
            });
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn filtered_batch_skips_drafts_and_rejects_stale_clicks(cx: &mut TestAppContext) {
        let (window, view) = interactions::mount(cx, 980., 620.);
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |studio, cx| {
                studio.session.native = false;
                studio.compare_mouse(2, w, cx);
            });
            w.render_frame(cx);
            w.click(("compare-category", 1usize), cx);
            assert!(w.try_find("check-visible").is_none());
            assert_eq!(w.find(("comparison-row", 8usize)).checked(), None);
            view.update(cx, |studio, cx| {
                studio.close_op(w, cx);
                studio.session.native = true;
                studio.select_native_profile(1, cx);
                let s = &mut studio.session;
                s.selected = s.controls().iter().position(|c| c.position == 5).unwrap();
                s.stage(native::Value::Button(Action::Disabled));
                studio.compare_mouse(1, w, cx);
            });
            w.render_frame(cx);
            assert!(w.try_find(("compare-area", 0usize)).is_none());
            w.click(("compare-category", 1usize), cx);
            let Some(Op::CompareMouse(old)) = &view.read(cx).modal else { panic!() };
            let old = old.clone();
            w.click(("compare-category", 2usize), cx);
            view.update(cx, |studio, _| {
                studio.check_buttons(&old, &[(0, 3)], true);
                let Some(Op::CompareMouse(data)) = &studio.modal else { panic!() };
                assert!(data.selected.is_empty());
            });
            w.click("check-visible", cx);
            assert_eq!(w.find("comparison-count").label(), Some("1 coché"));
            w.click(("compare-category", 1usize), cx);
            assert!(w.try_find(("comparison-row", 20usize)).is_none());
            assert_eq!(w.find(("comparison-row", 10usize)).checked(), None);
            w.click("check-visible", cx);
            assert_eq!(w.find("comparison-count").label(), Some("2 cochés (dont 1 masqué)"));
            w.click(("compare-category", 3usize), cx);
            assert_eq!(w.find("comparison-summary").label(), Some("Aucune différence confirmée pour ces filtres"));
            assert!(w.try_find("check-visible").is_none());
            assert!(w.try_find(("comparison-row", 8usize)).is_none());
            assert_eq!(w.find("comparison-count").label(), Some("2 cochés (dont 2 masqués)"));
            w.click(("compare-filter", 1usize), cx);
            assert!(w.find(("comparison-row", 0usize)).visible());
            assert!(w.try_find("uncheck-visible").is_none());
            w.click("clear-comparison", cx);
            assert!(w.try_find("stage-comparison").is_none());
            assert_eq!(view.read(cx).session.native_count(), 1);
        })
        .unwrap();
    }
}
