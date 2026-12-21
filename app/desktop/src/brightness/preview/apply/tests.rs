use super::{App, Op, Window, fixed, interactions, snapshots};
use gpui_kit::{AppContext, TestAppContext, test::TestWindowExt};

fn open_review(w: &mut Window, cx: &mut App) {
    w.click("device-settings", cx);
    w.click("mouse-lighting", cx);
    assert!(w.find("light-save").visible());
}

#[gpui_kit::test]
fn live_lighting_demo_is_local_and_supports_all_or_selected_zones(cx: &mut TestAppContext) {
    let (window, view) = interactions::mount(cx, 980., 620.);
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |studio, cx| {
            studio.session.expand_demo();
            studio.session.select_slot(2);
            cx.notify();
        });
        w.render_frame(cx);
        open_review(w, cx);
        w.click(("light-zone", 2usize), cx);
        w.click(("light-motion", 1usize), cx);
        assert!(w.try_find("light-review").is_none());
        w.click(("light-motion", 0usize), cx);
        w.click("light-hex", cx);
        w.press("cmd-a", cx);
        w.input("#FF0080", cx);
        w.click("light-review", cx);
        assert!(w.try_find(("light-delta", 0usize)).is_none());
        assert!(w.find(("light-delta", 2usize)).label().unwrap().contains("#FF0080"));
        assert!(w.try_find(("light-mode", 2usize)).is_none());
        // The guard must also reject a stale level intent even with no control.
        let Some(Op::ReviewLighting(mut blocked)) = view.read(cx).modal.clone() else { panic!() };
        blocked.mode = super::Mode::Level;
        assert!(view.read(cx).lighting_edit(&blocked, cx).is_err());
        w.press("enter", cx);
        assert!(view.read(cx).lighting.2.is_empty());
        w.click("apply-light", cx);
        let last = view.read(cx).lighting.2.values().next().unwrap();
        assert_eq!(last.live[..2], last.stored[..2]);
        assert_eq!(last.live[2].level, 128);
        assert_eq!(last.live[2].effect, fixed([255, 0, 128]));
        w.click("adjust-lighting", cx);
        assert!(w.find(("light-zone", 2usize)).selected().unwrap());
        assert!(w.try_find("lighting-compare").is_none());
        w.click("light-copy", cx);
        w.click("light-review", cx);
        assert_eq!(w.find(("light-scope", 1usize)).selected(), Some(true));
        assert!(w.find("apply-light").bounds().bottom() <= w.viewport_size().height);
        assert!(w.find(("light-delta", 0usize)).visible());
        w.click("apply-light", cx);
        let last = view.read(cx).lighting.2.values().next().unwrap();
        assert!(last.live.iter().all(|v| v.effect == fixed([255, 0, 128])));
        assert!(last.live.iter().zip(&last.stored).all(|(a, b)| a.level == b.level));
        assert!(view.read(cx).lighting.0.values().next().unwrap().fields.iter().all(|f| f.saved.is_none()));
        w.click("close-lighting", cx);
        open_review(w, cx);
        w.click("light-review", cx);
        assert!(w.try_find("apply-light").is_none());
        w.click("light-back", cx);
        w.click("lighting-read", cx);
        w.click("read-colors", cx);
        assert!(w.find("color-wheel").label().unwrap().contains("#FF0080"));
    })
    .unwrap();
}

#[gpui_kit::test]
fn live_lighting_requires_fixed_color_and_rejects_stale_plate(cx: &mut TestAppContext) {
    let (window, view) = interactions::mount(cx, 980., 620.);
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |studio, cx| {
            studio.session.expand_demo();
            studio.session.select_slot(2);
            cx.notify();
        });
        w.render_frame(cx);
        open_review(w, cx);
        w.click(("light-motion", 2usize), cx);
        w.click("light-review", cx);
        w.click(("light-mode", 2usize), cx);
        assert!(w.find("apply-light").visible());
        w.click(("light-scope", 1usize), cx);
        assert!(w.try_find("apply-light").is_none());
        w.click(("light-mode", 1usize), cx);
        assert!(w.try_find("apply-light").is_none());
        w.click("light-back", cx);
        w.click(("light-motion", 0usize), cx);
        w.click("light-review", cx);
        w.click(("light-scope", 1usize), cx);
        view.update(cx, |s, cx| {
            let Some(Op::ReviewLighting(review)) = s.modal.clone() else { panic!() };
            let edit = s.lighting_edit(&review, cx).unwrap();
            assert!(edit.changes.iter().all(|v| v.color.is_some() && v.level.is_none()));
            s.session.units[2].reading.as_mut().unwrap().naga_plate_buttons = Some(6);
            s.confirm_lighting(&review, &edit, w, cx);
            assert!(s.lighting.2.is_empty());
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.try_find("apply-light").is_none());
        w.press("escape", cx);
        open_review(w, cx);
        assert!(w.find("light-context").label().unwrap().contains("Seule la plaque 12"));
        w.click("light-review", cx);
        w.click(("light-scope", 1usize), cx);
        assert!(w.try_find(("light-delta", 2usize)).is_none());
        w.click(("light-mode", 2usize), cx);
        w.click("apply-light", cx);
        let last = view.read(cx).lighting.2.values().next().unwrap();
        assert_eq!(last.live.len(), 2);
        assert!(last.live.iter().zip(&last.stored).all(|(a, b)| a.level == 204 && a.effect == b.effect));
    })
    .unwrap();
}

#[gpui_kit::test]
fn live_lighting_only_queues_the_reviewed_edit_with_current_identity(cx: &mut TestAppContext) {
    let (window, view) = interactions::mount(cx, 980., 620.);
    cx.update_window(window, |_, w, cx| {
        let inventory = || {
            let mut inv = snapshots::reading(&["razer:B2222"]);
            let d = &mut inv.devices[0];
            d.location = Some(42);
            d.vendor_id = 0x1532;
            d.product_id = 0xab;
            inv
        };
        view.update(cx, |studio, cx| {
            let inv = inventory();
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        open_review(w, cx);
        w.click("light-review", cx);
        let Some(Op::ReviewLighting(first)) = view.read(cx).modal.clone() else { panic!() };
        w.press("escape", cx);
        open_review(w, cx);
        w.click("light-review", cx);
        view.update(cx, |s, cx| {
            let Some(Op::ReviewLighting(current)) = s.modal.clone() else { panic!() };
            let frame = s.lighting.demo_frame(&current.target);
            s.finish_light_review(first.token, Ok(frame.clone()), cx);
            assert!(s.modal == Some(Op::ReviewLighting(current.clone())));
            s.finish_light_review(current.token, Ok(frame), cx);
        });
        w.render_frame(cx);
        w.click(("light-scope", 1usize), cx);
        w.press("enter", cx);
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
        assert!(w.find("apply-light").bounds().bottom() <= w.viewport_size().height);
        w.click("apply-light", cx);
        let live = view.read(cx).live.as_ref().unwrap();
        let Some(neuron_runtime::HardwareCommand::LiveLighting(edit)) = &live.test_command else { panic!() };
        assert_eq!(edit.before.target.mouse.unit, "razer:B2222");
        assert_eq!(edit.changes.len(), 3);
        assert!(edit.changes.iter().all(|v| v.color == Some([0x28, 0xd8, 0x91]) && v.level == Some(204)));
        view.update(cx, |s, cx| {
            let command = s.live.as_mut().unwrap().test_command.take().unwrap();
            s.complete_command("razer:B2222".into(), command, Ok(None), inventory(), cx);
        });
        w.render_frame(cx);
        w.click("adjust-lighting", cx);
        w.click("light-slider", cx);
        assert_eq!(w.find("light-review").label(), Some("Appliquer la luminosité…"));
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn live_lighting_basilisk_can_change_levels_without_replacing_effects(cx: &mut TestAppContext) {
    let (window, view) = interactions::mount(cx, 980., 620.);
    cx.update_window(window, |_, w, cx| {
        open_review(w, cx);
        w.click(("light-motion", 2usize), cx);
        w.click("light-review", cx);
        assert_eq!(w.find(("light-mode", 2usize)).selected(), Some(true));
        w.click(("light-mode", 0usize), cx);
        assert!(w.try_find("apply-light").is_none());
        w.click(("light-mode", 2usize), cx);
        w.click(("light-scope", 1usize), cx);
        w.click("apply-light", cx);
        let last = view.read(cx).lighting.2.values().next().unwrap();
        assert_eq!(last.live.len(), 3);
        assert!(last.live.iter().zip(&last.stored).all(|(a, b)| a.effect == b.effect && a.level == 204));
    })
    .unwrap();
}

#[gpui_kit::test]
fn live_lighting_slider_alone_preserves_the_existing_effect(cx: &mut TestAppContext) {
    let (window, view) = interactions::mount(cx, 980., 620.);
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.click("device-lighting", cx);
        w.click("lighting-read", cx);
        w.click("read-colors", cx);
        w.click("import-colors", cx);
        w.click("confirm-import", cx);
        w.click("light-slider", cx);
        w.click("light-save", cx);
        w.click("light-review", cx);
        w.press("escape", cx);
        w.click("device-lighting", cx);
        assert_eq!(w.find("light-review").label(), Some("Simuler la luminosité…"));
        w.click("light-review", cx);
        assert_eq!(w.find(("light-mode", 2usize)).selected(), Some(true));
        w.click("apply-light", cx);
        let frame = view.read(cx).lighting.2.values().next().unwrap();
        assert_ne!(frame.live[0].level, frame.stored[0].level);
        assert_eq!(frame.live[0].effect, frame.stored[0].effect);
        assert_eq!(frame.live[1..], frame.stored[1..]);
    })
    .unwrap();
}

#[gpui_kit::test]
fn live_lighting_plate_slider_never_proposes_a_color(cx: &mut TestAppContext) {
    let (window, view) = interactions::mount(cx, 980., 620.);
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |studio, cx| {
            studio.session.expand_demo();
            studio.session.select_slot(2);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("device-lighting", cx);
        w.click(("light-zone", 2usize), cx);
        w.click("light-slider", cx);
        assert!(w.try_find("light-review").is_none());
        w.press("escape", cx);
        w.click("device-lighting", cx);
        assert!(w.try_find("light-review").is_none());
        assert!(w.find("light-context").label().unwrap().contains("aperçu seul"));
        w.click(("light-swatch", 0usize), cx);
        w.click("light-review", cx);
        let s = view.read(cx);
        let Some(Op::ReviewLighting(review)) = &s.modal else { panic!() };
        let edit = s.lighting_edit(review, cx).unwrap();
        assert!(edit.changes[2].color.is_some() && edit.changes[2].level.is_none());
        assert!(s.lighting.2.is_empty());
    })
    .unwrap();
}

#[gpui_kit::test]
fn live_lighting_copy_includes_color_changes_to_other_zones(cx: &mut TestAppContext) {
    let (window, view) = interactions::mount(cx, 980., 620.);
    cx.update_window(window, |_, w, cx| {
        open_review(w, cx);
        w.click(("light-swatch", 1usize), cx);
        w.click("light-review", cx);
        w.click("apply-light", cx);
        w.click("adjust-lighting", cx);
        w.click("light-slider", cx);
        assert_eq!(w.find("light-review").label(), Some("Simuler la luminosité…"));
        w.click("light-copy", cx);
        w.click("light-review", cx);
        assert_eq!(w.find(("light-mode", 0usize)).selected(), Some(true));
        assert_eq!(w.find(("light-scope", 1usize)).selected(), Some(true));
        let s = view.read(cx);
        let Some(Op::ReviewLighting(review)) = &s.modal else { panic!() };
        let edit = s.lighting_edit(review, cx).unwrap();
        assert!(edit.changes.iter().all(|v| v.color == Some([255, 134, 59]) && v.level.is_some()));
    })
    .unwrap();
}

#[gpui_kit::test]
fn live_lighting_import_then_plate_copy_reviews_only_the_copied_colors(cx: &mut TestAppContext) {
    let (window, view) = interactions::mount(cx, 980., 620.);
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |studio, cx| {
            studio.session.expand_demo();
            studio.session.select_slot(2);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("device-lighting", cx);
        w.click("lighting-read", cx);
        w.click("read-colors", cx);
        w.click("import-colors", cx);
        w.click("confirm-import", cx);
        w.click(("light-zone", 2usize), cx);
        w.click("light-slider", cx);
        assert!(w.try_find("light-review").is_none());
        assert!(w.find("light-context").label().unwrap().contains("aperçu seul"));
        w.click("light-copy", cx);
        assert!(!w.find("light-context").label().unwrap().contains("aperçu seul"));
        w.click("light-review", cx);
        assert_eq!(w.find(("light-scope", 1usize)).selected(), Some(true));
        let s = view.read(cx);
        let Some(Op::ReviewLighting(review)) = &s.modal else { panic!() };
        let edit = s.lighting_edit(review, cx).unwrap();
        assert_eq!(edit.changes.len(), 3);
        assert!(edit.changes.iter().all(|v| v.color == Some([0xfa, 0x68, 0xc4]) && v.level.is_none()));
        assert!(s.lighting.2.is_empty());
    })
    .unwrap();
}
