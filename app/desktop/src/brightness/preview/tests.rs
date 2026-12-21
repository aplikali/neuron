use super::{
    App, Change, Design, Entity, Field, Light, LightingTarget, Motion, MouseLighting, Op, SWATCHES, State, Studio,
    Window, interactions, key, parse_hex, snapshots,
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
                let light = Light { motion: Motion::Fixed, color, level, enabled };
                assert_eq!(Light::decode(light.encode()), Some(light));
                if !enabled || level == 0 {
                    assert_eq!(light.ink(0.), 0);
                } else if level == 100 {
                    assert_eq!(light.ink(0.), color);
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
    assert!(w.find("light-save").visible());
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
        w.click("lighting-read", cx);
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

#[test]
fn lighting_preview_animation_preserves_fixed_designs_and_scales_brightness() {
    let light = Light { level: 100, enabled: true, motion: Motion::Fixed, color: 0xff0080 };
    assert_eq!(Light::decode(0x1e4ff0080), Some(light));
    let pulse = Light { motion: Motion::Breathing, ..light };
    let spectrum = Light { motion: Motion::Spectrum, ..light };
    for l in [light, pulse, spectrum] {
        assert_eq!(Light::decode(l.encode()), Some(l));
        assert_eq!(l.ink(0.), l.ink(1.));
        assert_eq!(Light { enabled: false, ..l }.ink(0.25), 0);
        assert_eq!(Light { level: 0, ..l }.ink(0.25), 0);
    }
    assert_eq!(pulse.ink(0.), light.color);
    assert!(pulse.ink(0.25) < pulse.ink(0.));
    assert_eq!(spectrum.ink(0.), 0xff0000);
    assert_ne!(spectrum.ink(0.), spectrum.ink(0.5));
}

#[gpui_kit::test]
fn lighting_comparison_distinguishes_rgb_effect_type_and_unknown_values(cx: &mut TestAppContext) {
    let (window, view) = interactions::mount(cx, 980., 620.);
    cx.update_window(window, |_, w, cx| {
        w.click("device-settings", cx);
        w.click("mouse-lighting", cx);
        w.click("lighting-read", cx);
        assert!(w.try_find("lighting-compare").is_none());
        w.click("read-colors", cx);
        let prior = view.read(cx).modal.clone();
        w.click("lighting-compare", cx);
        assert_eq!(w.find(("comparison-light", 0usize)).label(), Some("Molette · #27C398 · #28D891 · RVB différent"));
        assert!(w.find(("comparison-light", 2usize)).label().unwrap().ends_with("Non comparable"));
        assert!(w.try_find("read-colors").is_none());
        w.click("lighting-read", cx);
        assert!(view.read(cx).modal == prior);
        w.click("import-colors", cx);
        assert!(w.try_find("lighting-compare").is_none());
        w.click("confirm-import", cx);
        w.click(("light-zone", 1usize), cx);
        w.click("light-hex", cx);
        w.press("cmd-a", cx);
        w.input("#AB", cx);
        w.click("lighting-compare", cx);
        assert!(w.find(("comparison-light", 0usize)).label().unwrap().ends_with("Même RVB"));
        assert!(w.find(("comparison-light", 1usize)).label().unwrap().ends_with("À corriger · Non comparable"));
        w.click("lighting-preview", cx);
        let d = design(&view, cx);
        assert_eq!(d.selected, 1);
        assert_eq!(d.fields[1].hex.read(cx).value().as_ref(), "#AB");
        assert!(d.fields.iter().all(|f| f.saved.is_none()));
        w.click("lighting-read", cx);
        w.click("read-brightness", cx);
        w.click("lighting-compare", cx);
        assert_eq!(
            w.find(("comparison-light", 1usize)).label(),
            Some("Logo · 96 / 255 · 204 / 255 · 80 % · Plus élevé dans l’éditeur")
        );
        assert!(w.find("comparison-light-context").label().unwrap().contains("Profil 1"));
        w.click(("edit-light-zone", 2usize), cx);
        assert_eq!(design(&view, cx).selected, 2);
        assert_eq!(design(&view, cx).fields[1].hex.read(cx).value().as_ref(), "#AB");
        w.click("light-presets", cx);
        assert_eq!(w.find("lighting-builtins").selected(), Some(true));
        w.click("light-library-back", cx);
        assert_eq!(design(&view, cx).selected, 2);
    })
    .unwrap();
}

#[gpui_kit::test]
fn lighting_comparison_uses_the_explicit_plate_and_does_not_infer_rgb(cx: &mut TestAppContext) {
    use neuron_devices::razer::brightness::Effect;
    let (window, view) = interactions::mount(cx, 980., 620.);
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |studio, cx| {
            studio.session.expand_demo();
            studio.session.select_slot(2);
            cx.notify();
        });
        w.render_frame(cx);
        open(w, cx);
        w.click(("light-motion", 1usize), cx);
        w.click(("light-zone", 1usize), cx);
        w.click("light-hex", cx);
        w.press("cmd-a", cx);
        w.input("#AB", cx);
        w.click("light-toggle", cx);
        assert!(design(&view, cx).fields[1].value(cx).is_none());
        w.click("lighting-read", cx);
        view.update(cx, |studio, cx| {
            let Some(Op::Brightness(_, state)) = &mut studio.modal else { panic!() };
            *state =
                State::Ready(MouseLighting::NagaColors { wheel: Effect::Breathing, logo: Effect::Off, plate12: None });
            cx.notify();
        });
        w.render_frame(cx);
        w.click("lighting-compare", cx);
        assert!(w.find("comparison-light-context").label().unwrap().contains("expérimentale"));
        assert_eq!(
            w.find(("comparison-light", 0usize)).label(),
            Some("Molette · Respiration · Respiration · #28D891 · Même type d’effet")
        );
        assert!(w.find(("comparison-light", 1usize)).label().unwrap().ends_with("Éteint des deux côtés"));
        assert!(w.try_find(("edit-light-zone", 2usize)).is_none());
        assert_eq!(
            w.find(("comparison-light", 2usize)).label(),
            Some("Plaque 12 · Non lue · Masquée · Non comparable")
        );
        w.click("lighting-read", cx);
        w.click("read-colors", cx);
        w.click("lighting-compare", cx);
        assert!(w.find(("comparison-light", 2usize)).label().unwrap().contains("#FA68C4"));
        assert!(w.find(("comparison-light", 2usize)).bounds().bottom() <= w.viewport_size().height);
        w.click("lighting-read", cx);
        w.click("read-brightness", cx);
        w.click("lighting-compare", cx);
        assert!(w.find("comparison-light-context").label().unwrap().contains("Récepteur HyperSpeed"));
        assert!(
            w.find(("comparison-light", 1usize))
                .label()
                .unwrap()
                .ends_with("0 / 255 · Éteint · Plus faible dans l’éditeur")
        );
        assert!(w.find(("comparison-light", 2usize)).label().unwrap().ends_with("Aperçu seul"));
    })
    .unwrap();
}

#[gpui_kit::test]
fn lighting_comparison_never_starts_an_io_request_or_reuses_a_stale_profile(cx: &mut TestAppContext) {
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
        w.click("device-settings", cx);
        w.click("mouse-lighting", cx);
        w.click("lighting-read", cx);
        w.click("read-brightness", cx);
        assert!(w.try_find("lighting-compare").is_none());
        let token = view.read(cx).live.as_ref().unwrap().preview_token;
        view.update(cx, |s, cx| {
            s.finish_brightness(token, Ok(MouseLighting::Basilisk { wheel: 0, logo: 128, underglow: 255 }), cx);
        });
        w.render_frame(cx);
        w.click("lighting-compare", cx);
        assert!(w.find(("comparison-light", 0usize)).label().unwrap().contains("0 / 255 · 204 / 255"));
        w.click("lighting-preview", cx);
        w.click("lighting-compare", cx);
        view.update(cx, |s, cx| {
            let live = s.live.as_ref().unwrap();
            assert_eq!(live.preview_token, token);
            assert_eq!(live.test_scans, 0);
            assert!(live.test_command.is_none());
            s.session.units[0].reading.as_mut().unwrap().active = Some(2);
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.try_find(("comparison-light", 0usize)).is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn lighting_preview_import_confirms_only_fixed_zones_and_preserves_a_hidden_plate(cx: &mut TestAppContext) {
    let (window, view) = interactions::mount(cx, 980., 620.);
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |studio, cx| {
            studio.session.expand_demo();
            studio.session.select_slot(2);
            cx.notify();
        });
        w.render_frame(cx);
        open(w, cx);
        w.click(("light-motion", 1usize), cx);
        w.click(("light-swatch", 2usize), cx);
        w.click("light-copy", cx);
        w.click(("light-zone", 1usize), cx);
        w.click("light-toggle", cx);
        w.click("light-slider", cx);
        let before = design(&view, cx).fields.each_ref().map(|f| f.value(cx).unwrap());
        w.click("lighting-read", cx);
        view.update(cx, |studio, cx| {
            studio.session.units[2].reading.as_mut().unwrap().naga_plate_buttons = Some(6);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("read-colors", cx);
        assert_eq!(w.find("color-wheel").label(), Some("Molette · Spectre"));
        assert_eq!(w.find("color-plate").label(), Some("Plaque latérale · 12 boutons · Non lue"));
        w.click("import-colors", cx);
        w.click("cancel-import", cx);
        assert_eq!(design(&view, cx).fields.each_ref().map(|f| f.value(cx).unwrap()), before);
        w.click("import-colors", cx);
        w.click("confirm-import", cx);
        assert!(w.try_find(("light-zone", 2usize)).is_none());
        let fields = &design(&view, cx).fields;
        assert_eq!(fields[0].value(cx), Some(before[0]));
        assert_eq!(fields[1].value(cx), Some(Light { motion: Motion::Fixed, color: 0x548bff, ..before[1] }));
        assert_eq!(fields[2].value(cx), Some(before[2]));
        assert!(fields.iter().all(|f| f.saved.is_none()));
        w.click("lighting-read", cx);
        assert_eq!(w.find("color-logo").label(), Some("Logo · #548BFF"));
        view.update(cx, |studio, cx| {
            use neuron_devices::razer::brightness::Effect;
            let Some(Op::Brightness(_, state)) = &mut studio.modal else { panic!() };
            *state = State::Ready(MouseLighting::NagaColors {
                wheel: Effect::Off,
                logo: Effect::Other,
                plate12: Some(Effect::Breathing),
            });
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(w.find("color-logo").label(), Some("Logo · Autre effet"));
        assert!(w.try_find("import-colors").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn lighting_preview_named_designs_copy_only_matching_zones_and_protect_drafts(cx: &mut TestAppContext) {
    let (window, view) = interactions::mount(cx, 980., 620.);
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |studio, cx| {
            studio.session.expand_demo();
            cx.notify();
        });
        w.render_frame(cx);
        open(w, cx);
        w.click(("light-motion", 2usize), cx);
        assert!(w.find("light-copy").bounds().right() <= w.find("light-review").bounds().right());
        w.click(("light-zone", 1usize), cx);
        w.click(("light-motion", 1usize), cx);
        w.click(("light-swatch", 0usize), cx);
        w.click(("light-zone", 2usize), cx);
        w.click(("light-swatch", 2usize), cx);
        let source = design(&view, cx).fields.each_ref().map(|f| f.value(cx));
        w.click("light-library", cx);
        w.click("light-library-name", cx);
        w.input("Crépuscule", cx);
        w.click("light-library-save", cx);
        assert_eq!(w.find(("light-library-load", 0usize)).label(), Some("Charger · Crépuscule"));
        w.click(("light-library-duplicate", 0usize), cx);
        assert_eq!(w.find(("light-library-load", 0usize)).label(), Some("Charger · Crépuscule (2)"));
        w.click(("light-library-delete", 0usize), cx);
        w.click("light-library-cancel", cx);
        assert!(w.find(("light-library-load", 1usize)).visible());
        w.click(("light-library-delete", 0usize), cx);
        w.click("light-library-confirm", cx);
        assert!(w.try_find(("light-library-load", 1usize)).is_none());
        w.press("escape", cx);
        assert!(w.find("light-library").visible());
        assert_eq!(design(&view, cx).fields.each_ref().map(|f| f.value(cx)), source);
        w.press("escape", cx);
        w.click(("unit", 2usize), cx);
        open(w, cx);
        w.click(("light-swatch", 3usize), cx);
        w.click(("light-zone", 2usize), cx);
        w.click(("light-swatch", 7usize), cx);
        let original = design(&view, cx).fields.each_ref().map(|f| f.value(cx));
        w.click("light-library", cx);
        w.click(("light-library-load", 0usize), cx);
        w.click("light-library-cancel", cx);
        assert_eq!(design(&view, cx).fields.each_ref().map(|f| f.value(cx)), original);
        w.click(("light-library-load", 0usize), cx);
        w.click("light-library-confirm", cx);
        assert_eq!(design(&view, cx).fields.each_ref().map(|f| f.value(cx)), [source[0], source[1], original[2]]);
        assert!(design(&view, cx).fields.iter().all(|f| f.saved.is_none()));
        w.click(("light-zone", 0usize), cx);
        assert_eq!(w.find(("light-motion", 2usize)).selected(), Some(true));
        w.click("light-save", cx);
        w.click(("light-motion", 0usize), cx);
        w.click("light-restore", cx);
        assert_eq!(w.find(("light-motion", 2usize)).selected(), Some(true));
    })
    .unwrap();
}

#[gpui_kit::test]
fn lighting_library_preserves_a_new_plate_and_rejects_stale_saves(cx: &mut TestAppContext) {
    let (window, view) = interactions::mount(cx, 980., 620.);
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |studio, cx| {
            studio.session.expand_demo();
            studio.session.select_slot(2);
            studio.session.units[2].reading.as_mut().unwrap().naga_plate_buttons = Some(6);
            cx.notify();
        });
        w.render_frame(cx);
        open(w, cx);
        w.click(("light-swatch", 2usize), cx);
        w.click("light-library", cx);
        w.click("light-library-name", cx);
        w.input("Deux zones", cx);
        w.click("light-library-save", cx);
        w.click("light-library-back", cx);
        w.click("light-restore", cx);
        w.press("escape", cx);
        view.update(cx, |studio, cx| {
            studio.session.units[2].reading.as_mut().unwrap().naga_plate_buttons = Some(12);
            cx.notify();
        });
        w.render_frame(cx);
        open(w, cx);
        w.click(("light-zone", 2usize), cx);
        w.click(("light-swatch", 3usize), cx);
        w.click("light-library", cx);
        w.click(("light-library-load", 0usize), cx);
        let fields = &design(&view, cx).fields;
        assert_eq!(fields[0].value(cx).unwrap().color, SWATCHES[2]);
        assert_eq!(fields[2].value(cx).unwrap().color, SWATCHES[3]);
        w.click("light-library", cx);
        view.update(cx, |studio, _| {
            let prefs = &mut studio.preferences;
            let stored = prefs.lighting_models().unwrap();
            assert!(prefs.save_lighting_models(&stored, String::new()));
        });
        w.click(("light-library-duplicate", 0usize), cx);
        assert!(w.find("light-library-error").visible());
        assert_eq!(view.read(cx).preferences.lighting_models().as_deref(), Some(""));
    })
    .unwrap();
}

#[gpui_kit::test]
fn lighting_library_renames_in_place_and_keeps_the_new_design_input(cx: &mut TestAppContext) {
    let (window, view) = interactions::mount(cx, 980., 620.);
    cx.update_window(window, |_, w, cx| {
        open(w, cx);
        w.click("light-library", cx);
        w.click("light-library-name", cx);
        w.input("Aube", cx);
        w.click("light-library-save", cx);
        w.click(("light-library-duplicate", 0usize), cx);
        w.click("light-library-name", cx);
        w.input("Crépuscule", cx);
        let before = view.read(cx).preferences.lighting_models().unwrap();
        w.click(("light-library-rename", 0usize), cx);
        w.input("AUBE", cx);
        w.click("light-library-confirm", cx);
        assert!(w.find("light-rename-field").visible());
        assert_eq!(view.read(cx).preferences.lighting_models().unwrap(), before);
        w.press("escape", cx);
        assert!(w.try_find("light-rename-field").is_none());
        w.click(("light-library-rename", 1usize), cx);
        w.input("AUBE", cx);
        w.press("enter", cx);
        assert_eq!(w.find(("light-library-load", 1usize)).label(), Some("Charger · AUBE"));
        assert_eq!(view.read(cx).preferences.lighting_models().unwrap(), before.replace("Aube\t", "AUBE\t"));
        w.click("light-library-save", cx);
        assert_eq!(w.find(("light-library-load", 0usize)).label(), Some("Charger · Crépuscule"));
    })
    .unwrap();
}

#[gpui_kit::test]
fn lighting_library_update_preserves_hidden_plate_and_rejects_stale_confirmation(cx: &mut TestAppContext) {
    let (window, view) = interactions::mount(cx, 980., 620.);
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |studio, cx| {
            studio.session.expand_demo();
            studio.session.select_slot(2);
            cx.notify();
        });
        w.render_frame(cx);
        open(w, cx);
        w.click(("light-zone", 2usize), cx);
        w.click(("light-swatch", 2usize), cx);
        w.click("light-library", cx);
        w.click("light-library-name", cx);
        w.input("Nuit", cx);
        w.click("light-library-save", cx);
        assert!(w.try_find(("light-library-update", 0usize)).is_none());
        let before = view.read(cx).preferences.lighting_models().unwrap();
        w.click("light-library-back", cx);
        w.click("light-restore", cx);
        w.press("escape", cx);
        view.update(cx, |studio, cx| {
            studio.session.units[2].reading.as_mut().unwrap().naga_plate_buttons = Some(6);
            cx.notify();
        });
        w.render_frame(cx);
        open(w, cx);
        w.click(("light-zone", 0usize), cx);
        w.click(("light-swatch", 3usize), cx);
        w.click(("light-motion", 1usize), cx);
        w.click("light-library", cx);
        w.click(("light-library-update", 0usize), cx);
        w.click("light-library-cancel", cx);
        assert_eq!(view.read(cx).preferences.lighting_models().unwrap(), before);
        w.click(("light-library-update", 0usize), cx);
        w.click("light-library-confirm", cx);
        let after = view.read(cx).preferences.lighting_models().unwrap();
        let fields = &design(&view, cx).fields;
        assert!(fields.iter().all(|f| f.saved.is_none()));
        assert_eq!(
            after,
            before.replacen(
                &Field::sample().encode().to_string(),
                &fields[0].value(cx).unwrap().encode().to_string(),
                1
            )
        );
        assert!(w.try_find(("light-library-update", 0usize)).is_none());
        w.click("light-library-back", cx);
        w.click("light-toggle", cx);
        w.click("light-library", cx);
        w.click(("light-library-update", 0usize), cx);
        view.update(cx, |studio, _| assert!(studio.preferences.save_lighting_models(&after, before.clone())));
        w.click("light-library-confirm", cx);
        assert!(w.find("light-library-error").visible());
        assert_eq!(view.read(cx).preferences.lighting_models().unwrap(), before);
    })
    .unwrap();
}

#[gpui_kit::test]
fn lighting_library_file_demo_previews_import_without_overwriting_or_loading(cx: &mut TestAppContext) {
    let (window, view) = interactions::mount(cx, 980., 620.);
    cx.update_window(window, |_, w, cx| {
        open(w, cx);
        w.click(("light-swatch", 3usize), cx);
        let before = design(&view, cx).fields.each_ref().map(|f| f.value(cx));
        w.click("light-library", cx);
        w.click("light-library-import", cx);
        assert!(w.find("light-import-accept").bounds().bottom() <= gpui_kit::px(620.));
        w.press("escape", cx);
        assert!(w.find("light-library-import").visible());
        assert_eq!(view.read(cx).preferences.lighting_models().as_deref(), Some(""));
        w.click("light-library-import", cx);
        w.click("light-import-accept", cx);
        assert_eq!(w.find(("light-library-load", 0usize)).label(), Some("Charger · Aurore"));
        let one = view.read(cx).preferences.lighting_models();
        w.click(("light-library-export", 0usize), cx);
        assert_eq!(view.read(cx).preferences.lighting_models(), one);
        w.click("light-library-import", cx);
        w.click("light-import-accept", cx);
        assert_eq!(w.find(("light-library-load", 0usize)).label(), Some("Charger · Aurore (2)"));
        assert_eq!(w.find(("light-library-load", 1usize)).label(), Some("Charger · Aurore"));
        w.click("light-library-back", cx);
        assert_eq!(design(&view, cx).fields.each_ref().map(|f| f.value(cx)), before);
    })
    .unwrap();
}

#[gpui_kit::test]
fn lighting_library_file_round_trip_rechecks_the_panel_after_each_prompt(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("model.json");
    let stale = dir.path().join("stale.json");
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
        open(w, cx);
        w.click("light-library", cx);
        w.click("light-library-name", cx);
        w.input("Nuit", cx);
        w.click("light-library-save", cx);
        w.click(("light-library-export", 0usize), cx);
    })
    .unwrap();
    cx.simulate_new_path_selection(|_| Some(path.clone()));
    cx.run_until_parked();
    assert!(!std::fs::read_to_string(&path).unwrap().contains("B2222"));
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.click("light-library-import", cx);
    })
    .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![path.clone()]));
    cx.run_until_parked();
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.press("enter", cx);
        assert_eq!(w.find(("light-library-load", 0usize)).label(), Some("Charger · Nuit (2)"));
        w.click(("light-library-export", 0usize), cx);
        w.click("light-library-back", cx);
        w.click("light-library", cx);
    })
    .unwrap();
    cx.simulate_new_path_selection(|_| Some(stale.clone()));
    cx.run_until_parked();
    assert!(!stale.exists());
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.click("light-library-import", cx);
        view.update(cx, |studio, _| {
            let models = studio.preferences.lighting_models().unwrap();
            assert!(studio.preferences.save_lighting_models(&models, String::new()));
        });
    })
    .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![path]));
    cx.run_until_parked();
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("light-library-error").visible());
        assert!(w.try_find("light-import-accept").is_none());
        let live = view.read(cx).live.as_ref().unwrap();
        assert!(live.test_command.is_none());
        assert_eq!(live.test_scans, 0);
    })
    .unwrap();
}

#[gpui_kit::test]
fn lighting_presets_preview_and_cancel_preserve_incomplete_edits_and_saved_models(cx: &mut TestAppContext) {
    let (window, view) = interactions::mount(cx, 980., 620.);
    cx.update_window(window, |_, w, cx| {
        open(w, cx);
        w.click("light-hex", cx);
        w.press("cmd-a", cx);
        w.input("#ABC", cx);
        w.click("light-library", cx);
        w.click("light-library-name", cx);
        w.input("Nuit", cx);
        w.click("lighting-builtins", cx);
        assert!(w.find(("light-preset", 5usize)).bounds().bottom() <= w.viewport_size().height);
        w.click(("light-preset", 1usize), cx);
        w.click("preset-full", cx);
        assert!(w.find("preset-use").bounds().bottom() <= w.viewport_size().height);
        w.press("escape", cx);
        assert_eq!(design(&view, cx).fields[0].hex.read(cx).value().as_ref(), "#ABC");
        w.click("lighting-saved", cx);
        assert!(w.find("light-library-name").visible());
        w.click("lighting-builtins", cx);
        w.click(("light-preset", 1usize), cx);
        w.click("preset-full", cx);
        w.click("preset-use", cx);
        let fields = &design(&view, cx).fields;
        assert!(
            fields
                .iter()
                .all(|f| f.saved.is_none() && f.motion == Motion::Breathing && f.percent(cx) == 90 && f.enabled)
        );
        assert_eq!(fields[2].value(cx).unwrap().color, 0xe43450);
        assert_eq!(view.read(cx).preferences.lighting_models().as_deref(), Some(""));
    })
    .unwrap();
}

#[gpui_kit::test]
fn lighting_presets_palette_keeps_effects_brightness_power_and_reading(cx: &mut TestAppContext) {
    let (window, view) = interactions::mount(cx, 980., 620.);
    cx.update_window(window, |_, w, cx| {
        w.click("device-settings", cx);
        w.click("mouse-lighting", cx);
        w.click("lighting-read", cx);
        w.click("read-colors", cx);
        let original = view.read(cx).modal.clone();
        w.click("lighting-preview", cx);
        w.click(("light-motion", 2usize), cx);
        w.click(("light-zone", 1usize), cx);
        w.click("light-toggle", cx);
        w.click("light-slider", cx);
        w.click("light-save", cx);
        let before = design(&view, cx).fields.each_ref().map(|f| f.saved.unwrap());
        w.click("light-library", cx);
        w.click("lighting-builtins", cx);
        w.click(("light-preset", 0usize), cx);
        assert_eq!(w.find("preset-full").selected(), Some(true));
        w.click("preset-colors", cx);
        assert_eq!(w.find("preset-colors").selected(), Some(true));
        w.click("preset-use", cx);
        for (i, color) in [0x93f6ff, 0x548bff, 0xb9acff].into_iter().enumerate() {
            let f = &design(&view, cx).fields[i];
            assert_eq!(f.saved, Some(before[i]));
            assert_eq!(f.value(cx), Some(Light { color, ..before[i] }));
        }
        w.click("lighting-read", cx);
        assert!(view.read(cx).modal == original);
    })
    .unwrap();
}

#[gpui_kit::test]
fn lighting_presets_recheck_visibility_and_leave_hidden_plate_intact(cx: &mut TestAppContext) {
    let (window, view) = interactions::mount(cx, 980., 620.);
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |studio, cx| {
            studio.session.expand_demo();
            studio.session.select_slot(2);
            cx.notify();
        });
        w.render_frame(cx);
        open(w, cx);
        w.click(("light-zone", 2usize), cx);
        w.click(("light-swatch", 2usize), cx);
        let side = design(&view, cx).fields[2].value(cx);
        w.click("light-library", cx);
        w.click("lighting-builtins", cx);
        w.click(("light-preset", 2usize), cx);
        w.click("preset-full", cx);
        view.update(cx, |studio, cx| {
            studio.session.units[2].reading.as_mut().unwrap().naga_plate_buttons = Some(6);
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.try_find("preset-use").is_none());
        w.click("lighting-saved", cx);
        assert!(w.find("light-library-name").visible());
        w.click("lighting-builtins", cx);
        w.click(("light-preset", 2usize), cx);
        w.click("preset-full", cx);
        w.click("preset-use", cx);
        assert_eq!(design(&view, cx).fields[2].value(cx), side);
        assert_eq!(design(&view, cx).fields[1].value(cx).unwrap().color, 0x1ad9bf);
    })
    .unwrap();
}

#[gpui_kit::test]
fn lighting_picker_edits_only_the_active_draft_and_rechecks_copy_scope(cx: &mut TestAppContext) {
    let (window, view) = interactions::mount(cx, 980., 620.);
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        open(w, cx);
        assert!(w.find("light-review").bounds().bottom() <= w.viewport_size().height);
        assert!(w.find("light-review").bounds().left() >= w.find("light-save").bounds().right());
        let before = design(&view, cx).fields[1].value(cx);
        w.drag_to("light-shade", "light-slider", cx);
        assert_eq!(design(&view, cx).fields[0].value(cx).unwrap().color, 0);
        w.click("light-shade", cx);
        w.click("light-hue", cx);
        let picked = design(&view, cx).fields[0].value(cx).unwrap();
        let [_, r, g, b] = picked.color.to_be_bytes();
        assert!(r.abs_diff(64) <= 2 && g.abs_diff(128) <= 2 && b.abs_diff(128) <= 2);
        assert_eq!(picked.level, 80);
        assert_eq!(design(&view, cx).fields[1].value(cx), before);
        w.click("light-copy", cx);
        assert_eq!(design(&view, cx).fields[1].value(cx), Some(picked));
        w.click(("light-swatch", 1usize), cx);
        w.click("light-review", cx);
        assert_eq!(w.find(("light-scope", 0usize)).selected(), Some(true));
        assert!(w.try_find(("light-delta", 1usize)).is_none());
        assert!(design(&view, cx).fields.iter().all(|f| f.saved.is_none()));
        assert!(view.read(cx).lighting.2.is_empty());
    })
    .unwrap();
}
