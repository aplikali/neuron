use super::{
    App, Change, Design, Entity, Field, Light, LightingTarget, MouseLighting, Op, SWATCHES, State, Studio, Window,
    interactions, key, parse_hex, snapshots,
};
use gpui_kit::{AppContext, TestAppContext, test::TestWindowExt};

#[test]
fn lighting_preview_values_are_strict_and_round_trip() {
    assert_eq!(parse_hex(" #001aFf "), Some(0x001aff));
    assert_eq!(parse_hex("000000"), Some(0));
    assert_eq!(parse_hex("ffffff"), Some(0xffffff));
    for input in ["", "#123", "00000000", "+FF012", "#XYZ123", "ééé", "##000000"] {
        assert_eq!(parse_hex(input), None);
    }
    for color in [0, 0x123456, 0xffffff] {
        for level in 0..=100 {
            for enabled in [false, true] {
                let light = Light { color, level, enabled };
                assert_eq!(Light::decode(light.encode()), Some(light));
                if !enabled || level == 0 {
                    assert_eq!(light.ink(), 0);
                } else if level == 100 {
                    assert_eq!(light.ink(), color);
                }
            }
        }
    }
    for invalid in [0, -1, 2 << 32, (1 << 32) | (101 << 24)] {
        assert_eq!(Light::decode(invalid), None);
    }
    let mut target =
        LightingTarget { unit: "razer:B2222".into(), address: "1532:00ab@0000002a".into(), active: Some(1) };
    let original = key(&target);
    target.active = Some(3);
    target.address = "1532:00aa@0000002b".into();
    assert_eq!(key(&target), original);
    target.unit = "razer:B2223".into();
    assert_ne!(key(&target), original);
}

fn open(w: &mut Window, cx: &mut App) {
    w.click("device-settings", cx);
    w.click("mouse-lighting", cx);
    w.click("lighting-preview", cx);
}

fn design<'a>(view: &'a Entity<Studio>, cx: &'a App) -> &'a Design {
    let studio = view.read(cx);
    &studio.lighting.0[&key(&studio.brightness_target().unwrap())]
}

#[gpui_kit::test]
fn lighting_preview_validates_saves_and_restores_without_changing_the_reading(cx: &mut TestAppContext) {
    let (window, view) = interactions::mount(cx, 980., 620.);
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.click("device-settings", cx);
        w.click("mouse-lighting", cx);
        w.click("read-colors", cx);
        w.click("lighting-preview", cx);
        assert_eq!(w.find("light-context").label(), Some("Simulation · La souris reste inchangée"));
        assert!(w.find("light-save").bounds().bottom() <= w.viewport_size().height);
        assert!(w.try_find("read-colors").is_none());
        w.click(("light-hit", 1usize), cx);
        assert_eq!(w.find(("light-zone", 1usize)).selected(), Some(true));
        w.click("light-hex", cx);
        w.press("cmd-a", cx);
        w.input("#0123", cx);
        w.click(("light-zone", 0usize), cx);
        assert!(w.find("light-status").label().unwrap().starts_with("Logo · Saisis"));
        w.click("light-save", cx);
        assert!(design(&view, cx).fields.iter().all(|f| f.saved.is_none()));
        w.click(("light-zone", 1usize), cx);
        w.click("light-hex", cx);
        w.press("cmd-a", cx);
        w.input("#0123ab", cx);
        w.click("light-slider", cx);
        w.click("light-toggle", cx);
        let light = design(&view, cx).fields[1].value(cx).unwrap();
        assert_eq!(light.color, 0x0123ab);
        assert!((48..=52).contains(&light.level), "{light:?}");
        assert!(!light.enabled);
        w.click("light-copy", cx);
        w.click("light-save", cx);
        assert!(design(&view, cx).fields.iter().all(|f| f.saved == Some(light)));
        w.click("light-toggle", cx);
        w.click(("light-swatch", 2usize), cx);
        w.click("lighting-read", cx);
        assert_eq!(w.find("color-logo").label(), Some("Logo · #FF860B"));
        w.press("escape", cx);
        open(w, cx);
        assert_eq!(w.find(("light-swatch", 2usize)).selected(), Some(true));
        w.click("light-restore", cx);
        assert!(design(&view, cx).fields.iter().all(|f| f.value(cx) == Some(light)));
        assert_eq!(view.read(cx).session.native_count(), 0);
    })
    .unwrap();
}

#[gpui_kit::test]
fn lighting_preview_keeps_hidden_naga_plate_and_other_mice_separate(cx: &mut TestAppContext) {
    let (window, view) = interactions::mount(cx, 980., 620.);
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |studio, cx| {
            studio.session.expand_demo();
            studio.session.select_slot(2);
            cx.notify();
        });
        w.render_frame(cx);
        open(w, cx);
        w.click(("light-hit", 2usize), cx);
        w.click(("light-swatch", 2usize), cx);
        w.click("light-save", cx);
        w.click(("light-swatch", 5usize), cx);
        for plate in [None, Some(2), Some(6), Some(12)] {
            view.update(cx, |studio, cx| {
                studio.session.units[2].reading.as_mut().unwrap().naga_plate_buttons = plate;
                cx.notify();
            });
            w.render_frame(cx);
            let visible = plate == Some(12);
            assert_eq!(w.try_find(("light-zone", 2usize)).is_some(), visible);
            assert_eq!(w.try_find(("light-hit", 2usize)).is_some(), visible);
            if !visible {
                w.click(("light-swatch", 0usize), cx);
                w.click("light-copy", cx);
                w.click("light-save", cx);
                w.click(("light-swatch", 1usize), cx);
                w.click("light-restore", cx);
            }
            let side = &design(&view, cx).fields[2];
            assert_eq!(side.saved.unwrap().color, SWATCHES[2]);
            assert_eq!(side.value(cx).unwrap().color, SWATCHES[5]);
        }
        for (inventory, plate12) in [(12, None), (6, Some(127))] {
            w.click("lighting-read", cx);
            view.update(cx, |studio, cx| {
                studio.session.units[2].reading.as_mut().unwrap().naga_plate_buttons = Some(inventory);
                let Some(Op::Brightness(_, state)) = &mut studio.modal else { panic!() };
                *state = State::Ready(MouseLighting::Naga { wheel: 42, logo: 43, plate12 });
                cx.notify();
            });
            w.render_frame(cx);
            w.click("lighting-preview", cx);
            assert_eq!(w.try_find(("light-zone", 2usize)).is_some(), plate12.is_some());
            assert_eq!(design(&view, cx).fields[2].value(cx).unwrap().color, SWATCHES[5]);
        }
        w.press("escape", cx);
        w.click(("unit", 0usize), cx);
        open(w, cx);
        assert!(design(&view, cx).fields.iter().all(|f| f.saved.is_none() && f.value(cx) == Some(Field::sample())));
        assert_eq!(view.read(cx).lighting.0.len(), 2);
    })
    .unwrap();
}

#[gpui_kit::test]
fn lighting_preview_never_queues_commands_or_accepts_a_stale_target(cx: &mut TestAppContext) {
    let (window, view) = interactions::mount(cx, 980., 620.);
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |studio, cx| {
            let mut inv = snapshots::reading(&["razer:B2222"]);
            let d = &mut inv.devices[0];
            d.location = Some(42);
            d.vendor_id = 0x1532;
            d.product_id = 0x00ab;
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        let before = view.read(cx).live.as_ref().unwrap().preview_token;
        open(w, cx);
        assert_eq!(w.find("light-context").label(), Some("Aperçu local · La souris reste inchangée"));
        w.click(("light-swatch", 7usize), cx);
        w.click("light-save", cx);
        w.press("enter", cx);
        view.update(cx, |studio, cx| {
            let target = studio.brightness_target().unwrap();
            studio.session.units[0].reading.as_mut().unwrap().active = Some(2);
            studio.edit_lighting(&target, 3, 0, Change::Toggle, w, cx);
            let first = &studio.lighting.0[&key(&target)].fields[0];
            assert!(first.enabled);
            assert_eq!(first.saved.unwrap().color, SWATCHES[7]);
            let live = studio.live.as_ref().unwrap();
            assert!(live.test_command.is_none());
            assert_eq!((live.test_scans, live.preview_token), (0, before));
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.try_find("light-save").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn lighting_preview_reloads_only_valid_zones_from_an_isolated_domain(cx: &mut TestAppContext) {
    use crate::preferences::Preferences;
    use objc2::AnyThread;
    use objc2_foundation::{NSString, NSUserDefaults};

    let suite = NSString::from_str(&format!("com.aplikali.neuron.test.lighting.{}", std::process::id()));
    let load = || NSUserDefaults::initWithSuiteName(NSUserDefaults::alloc(), Some(&suite)).unwrap();
    let defaults = load();
    defaults.removePersistentDomainForName(&suite);
    let (window, view) = interactions::mount(cx, 980., 620.);
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |studio, cx| {
            let mut inv = snapshots::reading(&["razer:B2222"]);
            let d = &mut inv.devices[0];
            d.location = Some(42);
            d.vendor_id = 0x1532;
            d.product_id = 0x00ab;
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            studio.preferences = Preferences::load(load());
            cx.notify();
        });
        w.render_frame(cx);
        open(w, cx);
        w.click(("light-swatch", 6usize), cx);
        w.click("light-save", cx);
        w.press("escape", cx);
        let expected = Light { color: SWATCHES[6], ..Field::sample() };
        assert_eq!(
            defaults.integerForKey(&NSString::from_str("LightingPreview.Basilisk.razer:B2222.0")),
            expected.encode()
        );
        defaults.removeObjectForKey(&NSString::from_str("LightingPreview.Basilisk.razer:B2222.1"));
        defaults.setInteger_forKey(-1, &NSString::from_str("LightingPreview.Basilisk.razer:B2222.2"));
        view.update(cx, |studio, cx| {
            studio.lighting = Default::default();
            studio.preferences = Preferences::load(load());
            cx.notify();
        });
        w.render_frame(cx);
        open(w, cx);
        let fields = &design(&view, cx).fields;
        assert_eq!(fields[0].saved, Some(expected));
        assert_eq!(fields[0].value(cx), Some(expected));
        assert!(fields[1..].iter().all(|f| f.saved.is_none() && f.value(cx) == Some(Field::sample())));
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    })
    .unwrap();
    defaults.removePersistentDomainForName(&suite);
}
