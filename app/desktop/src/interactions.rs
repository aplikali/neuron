use super::snapshots::reading;
use super::{Page, Studio};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, App, AppContext, Entity, TestAppContext, Window, px, size};

pub(super) fn mount(cx: &mut TestAppContext, width: f32, height: f32) -> (AnyWindowHandle, Entity<Studio>) {
    cx.update(super::init);
    let mut view = None;
    let handle = cx.open_window(size(px(width), px(height)), |w, cx| {
        let v = cx.new(|cx| Studio::new(w, cx));
        view = Some(v.clone());
        gpui_kit::base::Root::new(v, w, cx)
    });
    cx.run_until_parked();
    (handle.into(), view.unwrap())
}

fn with_studio(
    cx: &mut TestAppContext,
    width: f32,
    height: f32,
    check: impl FnOnce(Entity<Studio>, &mut Window, &mut App),
) {
    let (handle, view) = mount(cx, width, height);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        check(view, w, cx)
    })
    .unwrap();
}

#[gpui_kit::test]
fn simulated_activation_and_native_drafts_never_require_a_live_host(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.click("profiles", cx);
        w.click(("option", 0usize), cx);
        assert_eq!(view.read(cx).demo_active, 1);
        w.click("activate-profile", cx);
        assert_eq!(view.read(cx).demo_active, 0);
        w.click("native", cx);
        w.press("enter", cx);
        w.click("native-circle-slash", cx);
        w.click("apply", cx);
        assert!(view.read(cx).session.native_dirty());
        view.update(cx, |studio, cx| assert!(studio.allow_close(w, cx)));
    });
}

#[gpui_kit::test]
fn profile_bindings_without_devices_remove_only_the_confirmed_entry(cx: &mut TestAppContext) {
    use neuron_core::{Action, Key, Layer};
    with_studio(cx, 1060., 680., |view, w, cx| {
        let id = "razer:LEFT01234";
        let other = "razer:RIGHT11234";
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&[]);
            inv.units.met(id, "1532:00ab", None);
            inv.units.met(other, "1532:00ab", None);
            inv.profiles[0].1.layers = vec![
                Layer::new("base", "Base").bind(id, "button:4", Action::keys(&[Key::E])),
                Layer::new("media", "Média")
                    .bind(id, "back", Action::Disabled)
                    .bind(id, "button:4", Action::Disabled)
                    .bind(other, "button:4", Action::Disabled),
            ];
            inv.originals = inv.profiles.iter().cloned().collect();
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        let before = view.read(cx).session.profile().clone();
        w.press("cmd-p", cx);
        w.click("manage-profile", cx);
        w.click("profile-bindings", cx);
        for i in 0..4usize {
            assert!(w.find(("profile-binding", i)).visible());
        }
        w.input("left", cx);
        assert!(w.try_find(("profile-binding", 0usize)).is_none());
        w.press("cmd-a", cx);
        w.input("media 01234 bouton", cx);
        assert!(w.try_find(("profile-binding", 1usize)).is_none());
        assert!(w.find(("profile-binding", 2usize)).visible());
        assert!(w.try_find(("profile-binding", 3usize)).is_none());
        w.press("enter", cx);
        assert!(w.find("confirm-op").visible());
        w.press("escape", cx);
        assert!(!view.read(cx).dirty(0));
        w.click("profiles", cx);
        w.click("manage-profile", cx);
        w.click("profile-bindings", cx);
        w.input("basilisk media", cx);
        w.press("down", cx);
        w.press("enter", cx);
        w.click("confirm-op", cx);
        let mut edited = before.clone();
        edited.layers[1].devices.get_mut(&id.into()).unwrap().remove(&"button:4".into());
        assert_eq!(view.read(cx).session.profile(), &edited);
        assert!(view.read(cx).dirty(0));
        assert!(view.read(cx).session.units.is_empty());
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
        w.press("cmd-z", cx);
        assert_eq!(view.read(cx).session.profile(), &before);
        assert!(!view.read(cx).dirty(0));
        w.press("cmd-shift-z", cx);
        assert_eq!(view.read(cx).session.profile(), &edited);
    });
}

#[gpui_kit::test]
fn profile_bindings_recognize_old_receiver_and_port_ids(cx: &mut TestAppContext) {
    use neuron_core::{Action, Layer};
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&["razer:A1111", "razer:B2222"]);
            for d in &inv.devices {
                inv.units.met(&d.id, &d.connection, None);
            }
            inv.profiles[0].1.layers = vec![
                Layer::new("base", "Base")
                    .bind("1532:00ab", "button:4", Action::Disabled)
                    .bind("1532:0244@02144140", "key_20", Action::Disabled)
                    .bind("razer:Z123", "key:f17", Action::Disabled),
            ];
            inv.originals = inv.profiles.iter().cloned().collect();
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            studio.open_bindings(w, cx);
        });
        w.render_frame(cx);
        w.input("basilisk ancien identifiant", cx);
        assert!(w.find(("profile-binding", 0usize)).visible());
        w.press("cmd-a", cx);
        w.input("deconnecte", cx);
        assert!(w.try_find(("profile-binding", 0usize)).is_none());
        w.press("cmd-a", cx);
        w.input("tartarus touche 20 02144140", cx);
        assert!(w.find(("profile-binding", 1usize)).visible());
        w.press("cmd-a", cx);
        w.input("Z123", cx);
        assert!(w.try_find(("profile-binding", 2usize)).is_none());
        w.press("cmd-a", cx);
        w.input("f17", cx);
        assert!(w.find(("profile-binding", 2usize)).visible());
    });
}

#[gpui_kit::test]
fn profile_bindings_filter_and_remove_a_last_key_without_changing_device(cx: &mut TestAppContext) {
    use neuron_core::{Action, Layer};
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&["35ef:0012"]);
            let mut base = Layer::new("base", "Base");
            for n in 1..=16 {
                base = base.bind("35ef:0012", &format!("key:f{n}"), Action::Disabled);
            }
            inv.device_names.insert("razer:missing".into(), "Bureau".into());
            inv.profiles[0].1.layers = vec![base.bind("razer:missing", "key:0x6c", Action::Disabled)];
            inv.originals = inv.profiles.iter().cloned().collect();
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        let selected = view.read(cx).session.selected;
        w.click("profiles", cx);
        w.click("manage-profile", cx);
        w.click("profile-bindings", cx);
        w.press("up", cx);
        w.render_frame(cx);
        assert!(w.find(("profile-binding", 16usize)).visible());
        w.input("absent", cx);
        w.press("enter", cx);
        assert!(w.try_find("confirm-op").is_none());
        w.press("cmd-a", cx);
        w.input("bureau deconnecte desactive", cx);
        w.click(("profile-binding", 16usize), cx);
        w.press("enter", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.unit().id.0, "35ef:0012");
        assert_eq!(s.selected, selected);
        assert_eq!(s.profile().layers[0].devices.len(), 1);
        assert_eq!(s.profile().layers[0].devices[&"35ef:0012".into()].len(), 16);
        assert!(!s.native_dirty());
        w.press("cmd-z", cx);
        assert!(!view.read(cx).dirty(0));
    });
}

#[gpui_kit::test]
fn offboard_defy_bindings_follow_every_layer_and_native_draft(cx: &mut TestAppContext) {
    use neuron_core::{Action, Key};
    use neuron_devices::defy::KeymapKey;
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            let s = &mut studio.session;
            s.select_slot(1);
            let id = s.unit().id.clone();
            let layers = &mut s.profiles[s.profile].layers;
            layers[0].devices.entry(id.clone()).or_default().insert("key:f17".into(), Action::Disabled);
            layers[1].devices.entry(id).or_default().insert("key:f18".into(), Action::Disabled);
            assert_eq!(s.offboard_keys(), [Key::F17]);
            s.layer = 1;
            assert_eq!(s.offboard_keys(), [Key::F17, Key::F18]);
            s.native = true;
            assert!(s.offboard_keys().is_empty());
            s.preview_layer(2);
            s.stage(super::native::Value::Key(KeymapKey::Keys { keys: vec![Key::F17] }));
            s.preview_layer(0);
            s.native = false;
            assert_eq!(s.offboard_keys(), [Key::F18]);
            s.undo_native(false);
            assert_eq!(s.offboard_keys(), [Key::F17, Key::F18]);
            s.test_mode(true);
            assert!(s.offboard_keys().is_empty());
            s.test_mode(false);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("offboard", cx);
        let row = ("offboard-key", Key::F17.usage() as usize);
        assert_eq!(view.read(cx).offboard_key(), Some(Key::F17));
        w.press("down", cx);
        assert_eq!(view.read(cx).offboard_key(), Some(Key::F18));
        w.press("down", cx);
        assert_eq!(view.read(cx).offboard_key(), None);
        assert_eq!(view.read(cx).session.selected, 0);
        w.press("up", cx);
        w.press("up", cx);
        let anchor = w.find(row).bounds().center();
        w.press("enter", cx);
        let actual = view.read(cx).popup.unwrap();
        assert!((actual.y - anchor.y).abs() < px(2.));
        w.click("record", cx);
        w.press("shift-e", cx);
        w.click("apply", cx);
        let binding = |cx: &App| {
            let s = &view.read(cx).session;
            s.profile().lookup(1, &s.unit().id, &"key:f17".into()).map(|(i, a)| (i, a.clone()))
        };
        assert_eq!(binding(cx), Some((1, Action::keys(&[Key::LEFT_SHIFT, Key::E]))));
        w.click(row, cx);
        w.click("kind-rotate-ccw", cx);
        w.click("apply", cx);
        assert_eq!(binding(cx), Some((0, Action::Disabled)));
        w.press("cmd-z", cx);
        assert_eq!(binding(cx).unwrap().0, 1);
        assert_eq!(view.read(cx).offboard_key(), Some(Key::F17));
    });
}

#[gpui_kit::test]
fn offboard_defy_keeps_unobservable_bindings_editable(cx: &mut TestAppContext) {
    use neuron_core::{Action, Key, Layer, Signal};
    with_studio(cx, 1060., 680., |view, w, cx| {
        let f21 = Key::from_name("f21").unwrap();
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&["35ef:0012"]);
            let keyboard = &mut inv.devices[0];
            keyboard.layer_keys[1][0] = Some(Signal::Key(f21));
            keyboard.layer_codes[1][0] = f21.usage();
            inv.profiles[0].1.layers =
                vec![Layer::new("base", "Base").bind("35ef:0012", "key:f21", Action::Disabled).bind(
                    "35ef:0012",
                    "key:f17",
                    Action::Disabled,
                )];
            inv.originals = inv.profiles.iter().cloned().collect();
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            let s = &studio.session;
            assert_eq!(s.controls()[0].signal, Some(Signal::Key(f21)));
            assert_eq!(s.signal(0), None);
            assert_eq!(s.offboard_keys(), [Key::F17, f21]);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("offboard", cx);
        w.press("tab", cx);
        assert_eq!(view.read(cx).offboard_key(), Some(f21));
        w.press("enter", cx);
        w.click("kind-rotate-ccw", cx);
        w.click("apply", cx);
        assert_eq!(view.read(cx).session.offboard_keys(), [Key::F17]);
        assert_eq!(view.read(cx).offboard_key(), Some(Key::F17));
        w.press("cmd-z", cx);
        assert_eq!(view.read(cx).session.offboard_keys(), [Key::F17, f21]);
        assert!(!view.read(cx).dirty(0));
    });
}

#[gpui_kit::test]
fn offboard_defy_edits_keep_their_source_in_the_profile_draft(cx: &mut TestAppContext) {
    use neuron_core::{Action, DeviceCommand, Key, Layer};
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&["35ef:0012", "razer:A1111"]);
            inv.profiles[0].1.layers =
                vec![Layer::new("base", "Base").bind("35ef:0012", "key:f17", Action::Disabled).bind(
                    "35ef:0012",
                    "key:w",
                    Action::Disabled,
                )];
            inv.originals = inv.profiles.iter().cloned().collect();
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        let before = view.read(cx).session.profile().clone();
        assert_eq!(view.read(cx).session.offboard_keys(), [Key::F17]);
        w.click("offboard", cx);
        let row = ("offboard-key", Key::F17.usage() as usize);
        w.click(row, cx);
        w.click("kind-cpu", cx);
        w.click(("target", 0usize), cx);
        w.click("change-target", cx);
        w.input("basilisk", cx);
        w.press("enter", cx);
        w.click(("device-profile", 3usize), cx);
        w.click("apply", cx);
        let mut edited = before.clone();
        let bindings = edited.layers[0].devices.get_mut(&"35ef:0012".into()).unwrap();
        bindings.insert(
            "key:f17".into(),
            Action::Device { device: "razer:A1111".into(), command: DeviceCommand::Profile { profile: 3 } },
        );
        assert_eq!(view.read(cx).session.profile(), &edited);
        assert!(view.read(cx).dirty(0));
        w.click(row, cx);
        w.click("kind-rotate-ccw", cx);
        w.click("apply", cx);
        assert!(w.try_find(row).is_none());
        assert!(view.read(cx).control_selected(view.read(cx).session.selected));
        w.press("cmd-z", cx);
        assert_eq!(view.read(cx).session.profile(), &edited);
        w.press("cmd-z", cx);
        assert_eq!(view.read(cx).session.profile(), &before);
        assert!(!view.read(cx).dirty(0));
        w.press("cmd-shift-z", cx);
        assert_eq!(view.read(cx).session.profile(), &edited);
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn edit_cancel_undo_and_test_across_devices(cx: &mut TestAppContext) {
    with_studio(cx, 1260., 800., |view, w, cx| {
        w.press("enter", cx);
        w.click("kind-keyboard", cx);
        w.input("f13", cx);
        w.click(("choice", 104usize), cx);
        w.press("escape", cx);
        assert!(view.read(cx).picker.is_none());
        assert!(!view.read(cx).session.can_undo(false));
        w.press("enter", cx);
        w.click("record", cx);
        w.press("shift-e", cx);
        w.click("apply", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.display(s.selected, 0), "⇧ E");
        w.click("undo-2", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.display(s.selected, 0), "⇧ Q");
        w.click("activity", cx);
        let trigger = view.read(cx).session.controls().iter().position(|c| c.id.0 == "trigger").unwrap();
        w.click(("tag", trigger), cx);
        w.click("devices", cx);
        w.click(("option", 1usize), cx);
        w.press("w", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.trace.as_ref().unwrap()[3], "↑");
        w.click("done", cx);
        w.click("layers", cx);
        w.click(("option", 1usize), cx);
        w.press("enter", cx);
        w.click("kind-layers", cx);
        w.click(("action", 0usize), cx);
        w.click("apply", cx);
        w.click("activity", cx);
        w.press("w", cx);
        assert_eq!(view.read(cx).session.layer, 0);
        assert_eq!(view.read(cx).session.trace.as_ref().unwrap()[3], "→ Base");
    });
}

#[gpui_kit::test]
fn action_menu_filters_without_moving_or_editing_the_control(cx: &mut TestAppContext) {
    use super::inspector::Kind;
    with_studio(cx, 1060., 680., |view, w, cx| {
        let selected = view.read(cx).session.selected;
        w.press("enter", cx);
        assert!(w.find("kind-rotate-ccw").visible());
        w.input("media", cx);
        assert!(w.find("kind-music-2").visible());
        assert!(w.try_find("kind-keyboard").is_none());
        w.press("left", cx);
        w.press("right", cx);
        w.press("enter", cx);
        assert!(view.read(cx).picker.as_ref().unwrap().kind == Kind::Media);
        w.press("escape", cx);
        w.press("enter", cx);
        w.input("profil", cx);
        assert!(w.find("kind-arrow-left-right").visible());
        assert!(w.find("kind-cpu").visible());
        w.press("down", cx);
        w.press("enter", cx);
        assert!(view.read(cx).picker.as_ref().unwrap().kind == Kind::Device);
        assert!(view.read(cx).search.read(cx).value().is_empty());
        w.press("escape", cx);
        w.press("enter", cx);
        w.input("profil", cx);
        w.press("down", cx);
        w.input(" neuron", cx);
        w.press("enter", cx);
        assert!(view.read(cx).picker.as_ref().unwrap().kind == Kind::Profile);
        w.press("escape", cx);
        w.press("enter", cx);
        w.input("introuvable", cx);
        w.press("down", cx);
        w.press("enter", cx);
        assert!(view.read(cx).popup.is_some());
        assert!(view.read(cx).picker.is_none());
        w.press("escape", cx);
        assert_eq!(view.read(cx).session.selected, selected);
        assert!(!view.read(cx).session.can_undo(false));
        w.press("right", cx);
        assert_ne!(view.read(cx).session.selected, selected);
    });
}

#[gpui_kit::test]
fn action_menu_keeps_native_and_neuron_choices_separate(cx: &mut TestAppContext) {
    use super::inspector::Kind;
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.click("native", cx);
        w.press("enter", cx);
        w.input("DPI", cx);
        assert!(w.find("native-cpu").visible());
        assert!(w.try_find("kind-cpu").is_none());
        w.press("enter", cx);
        assert!(view.read(cx).picker.as_ref().unwrap().kind == Kind::Other);
        w.press("escape", cx);
        w.press("enter", cx);
        w.input("script", cx);
        w.press("enter", cx);
        assert!(view.read(cx).picker.is_none());
        w.press("escape", cx);
        w.click("neuron", cx);
        w.press("enter", cx);
        w.input("js", cx);
        w.press("enter", cx);
        assert!(view.read(cx).picker.as_ref().unwrap().kind == Kind::Script);
        w.press("escape", cx);
        w.press("enter", cx);
        w.input("capt", cx);
        w.press("enter", cx);
        assert!(view.read(cx).recording());
        w.press("escape", cx);
        assert!(!view.read(cx).recording());
        assert!(!view.read(cx).session.native_dirty());
        assert!(!view.read(cx).session.can_undo(false));
    });
}

fn hold_key(key: &'static str, w: &mut Window, cx: &mut App) {
    use gpui_kit::{InputEvent, KeyDownEvent, KeyUpEvent, Keystroke};
    let keystroke = Keystroke::parse(key).unwrap();
    for is_held in [false, true] {
        let event = KeyDownEvent { keystroke: keystroke.clone(), is_held, prefer_character_input: false };
        w.dispatch_event(event.to_platform_input(), cx);
        w.render_frame(cx);
    }
    w.dispatch_event(KeyUpEvent { keystroke }.to_platform_input(), cx);
    w.render_frame(cx);
}

#[gpui_kit::test]
fn action_menu_enter_repeat_does_not_type_or_record(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.press("enter", cx);
        w.input("capt", cx);
        hold_key("enter", w, cx);
        assert!(view.read(cx).recording());
        w.press("enter", cx);
        assert!(!view.read(cx).recording());
        w.press("escape", cx);
        w.press("enter", cx);
        w.input("texte", cx);
        hold_key("enter", w, cx);
        w.input("a", cx);
        w.press("enter", cx);
        w.input("b", cx);
        w.press("cmd-enter", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.visible_binding(s.selected), Some(&neuron_core::Action::Text { text: "a\nb".into() }));
    });
}

#[gpui_kit::test]
fn action_menu_undo_targets_draft_only_with_an_empty_filter(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.press("enter", cx);
        w.click("kind-circle-slash", cx);
        w.click("apply", cx);
        w.press("enter", cx);
        w.input("scrolling", cx);
        assert!(w.find("kind-mouse").visible());
        w.press("cmd-z", cx);
        assert!(view.read(cx).session.can_undo(false));
        assert!(view.read(cx).popup.is_some());
        w.press("escape", cx);
        w.press("enter", cx);
        w.press("cmd-z", cx);
        assert!(view.read(cx).popup.is_none());
        assert!(!view.read(cx).session.can_undo(false));
        w.press("enter", cx);
        w.press("cmd-shift-z", cx);
        assert!(view.read(cx).session.can_undo(false));
        w.click("native", cx);
        w.press("enter", cx);
        w.click("native-circle-slash", cx);
        w.click("apply", cx);
        assert!(view.read(cx).session.native_dirty());
        w.press("enter", cx);
        w.press("cmd-z", cx);
        assert!(!view.read(cx).session.native_dirty());
        assert!(view.read(cx).session.can_undo(false));
        w.press("enter", cx);
        w.input("l'appareil", cx);
        assert!(w.find("native-cpu").visible());
    });
}

#[gpui_kit::test]
fn action_menu_fits_inherited_binding_in_compact_window(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.click("layers", cx);
        w.click(("option", 1usize), cx);
        let s = &view.read(cx).session;
        let i = (0..s.controls().len()).find(|&i| s.resolve(i, s.layer).is_some_and(|(l, _)| l != s.layer)).unwrap();
        w.click(("tag", i), cx);
        w.press("up", cx);
        let last = w.find("kind-rotate-ccw").bounds();
        assert!(last.bottom() <= w.viewport_size().height - px(12.), "{last:?}");
    });
}

#[gpui_kit::test]
fn compact_layout_and_keyboard_navigation(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        assert!(view.read(cx).modules.name().is_empty());
        w.click("plus", cx);
        assert_eq!(view.read(cx).zoom, 110);
        w.click("list", cx);
        w.click(("input", 1usize), cx);
        let id = view.read(cx).session.control().id.clone();
        w.click("crosshair", cx);
        w.click("devices", cx);
        w.click(("option", 1usize), cx);
        for i in 0..70usize {
            assert!(w.find(("key", i)).visible());
        }
        w.click("devices", cx);
        w.click(("option", 0usize), cx);
        assert_eq!(view.read(cx).session.control().id, id);
        w.press("cmd-k", cx);
        w.input("f13", cx);
        w.press("enter", cx);
        assert!(view.read(cx).picker.is_some());
        w.press("enter", cx);
        assert!(view.read(cx).picker.is_none());
        assert!(view.read(cx).session.can_undo(false));
        w.press("cmd-z", cx);
        assert!(view.read(cx).session.can_undo(true));
        w.click("sun", cx);
        assert!(view.read(cx).preferences.light);
        w.press("cmd-3", cx);
        assert!(view.read(cx).modules.name() == "precision");
        w.press("cmd-1", cx);
        assert!(view.read(cx).page == Page::Configure);
    });
}

#[gpui_kit::test]
fn every_defy_key_selects_its_own_input(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.click("devices", cx);
        w.click(("option", 1usize), cx);
        for i in 0..70usize {
            w.click(("key", i), cx);
            assert_eq!(view.read(cx).session.selected, i);
            w.press("escape", cx);
        }
        // Check a key in the overlapping bounding boxes of the two thumb arcs at another scale.
        w.click("minus", cx);
        w.hover(("key", 59usize), cx);
        assert_eq!(view.read(cx).hovered, Some(59));
        w.click(("key", 59usize), cx);
        assert_eq!(view.read(cx).session.control().position, 69);
    });
}

#[gpui_kit::test]
fn large_library_preserves_focus_identity_and_history(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.session.expand_demo();
            cx.notify();
        });
        w.render_frame(cx);
        w.click("profiles", cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).session.profile, 1);
        w.click("devices", cx);
        w.input("Razer 8", cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).session.slot, 14);
        w.press("enter", cx);
        w.click("kind-circle-slash", cx);
        w.click("apply", cx);
        w.click("devices", cx);
        w.press("down", cx);
        w.press("enter", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.display(s.selected, s.layer), "⇧ Q");
        w.press("cmd-p", cx);
        w.press("up", cx);
        w.press("up", cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).session.profile, 14);
        w.press("cmd-d", cx);
        w.input("xyz", cx);
        w.press("enter", cx);
        assert!(view.read(cx).switcher.is_some());
        w.press("escape", cx);
        w.press("cmd-z", cx);
        let s = &view.read(cx).session;
        assert_eq!((s.slot, s.profile), (14, 1));
        assert_eq!(s.display(s.selected, s.layer), "⇧ Q");
        w.press("cmd-p", cx);
        w.input("creation", cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).session.profile, 2);
    });
}

#[gpui_kit::test]
fn native_preview_is_local_and_never_edits_the_profile(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.click("layers", cx);
        w.click(("option", 2usize), cx);
        w.click("native", cx);
        w.click(("layer", 1usize), cx);
        let s = &view.read(cx).session;
        assert_eq!(s.visible_label(s.selected), "←");
        w.press("cmd-k", cx);
        assert!(view.read(cx).picker.is_some());
        w.press("escape", cx);
        w.click("devices", cx);
        w.click(("option", 1usize), cx);
        assert_eq!(view.read(cx).session.unit().native_layer, 0);
        w.click("native-layers", cx);
        w.click(("option", 1usize), cx);
        let s = &view.read(cx).session;
        assert_eq!(s.visible_label(s.selected), "↑");
        assert_eq!(s.signal(s.selected).unwrap().to_string(), "key:up");
        w.press("cmd-shift-l", cx);
        w.input("10", cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).session.unit().native_layer, 9);
        w.click("devices", cx);
        w.click(("option", 0usize), cx);
        assert_eq!(view.read(cx).session.unit().native_layer, 1);
        w.click("neuron", cx);
        let s = &view.read(cx).session;
        assert!(!s.native);
        assert_eq!(s.layer, 2);
        assert_eq!(s.visible_label(s.selected), "←");
        assert!(!s.can_undo(false));
    });
}

#[gpui_kit::test]
fn shared_layer_search_preserves_selection_across_resizes(cx: &mut TestAppContext) {
    let (handle, view) = mount(cx, 1260., 690.);
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |studio, cx| {
            studio.session.expand_demo();
            cx.notify();
        });
        w.render_frame(cx);
        w.click("profiles", cx);
        w.click(("option", 3usize), cx);
        w.click("layers", cx);
        w.click(("option", 3usize), cx);
        assert_eq!(view.read(cx).session.layer, 3);
    })
    .unwrap();
    cx.simulate_window_resize(handle, size(px(1060.), px(680.)));
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.try_find(("layer", 3usize)).is_none());
        assert_eq!(view.read(cx).session.layer, 3);
        w.click("layers", cx);
        w.press("down", cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).session.layer, 4);
    })
    .unwrap();
    cx.simulate_window_resize(handle, size(px(1260.), px(690.)));
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("layers").visible());
        assert_eq!(view.read(cx).session.layer, 4);
        w.click("profiles", cx);
        w.click(("option", 4usize), cx);
        w.click("layers", cx);
        w.input("export", cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).session.layer, 11);
        w.click("activity", cx);
        w.press("cmd-l", cx);
        w.render_frame(cx);
        assert!(w.find(("option", 11usize)).visible());
        w.press("down", cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).session.layer, 0);
    })
    .unwrap();
}

#[gpui_kit::test]
fn live_readings_follow_units_across_reorder_disconnect_and_return(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            cx.notify();
        });
        let update = |devices: &[&str], w: &mut Window, cx: &mut App| {
            view.update(cx, |studio, cx| {
                studio.live.as_mut().unwrap().update(&mut studio.session, reading(devices));
                cx.notify();
            });
            w.render_frame(cx);
        };
        let (a, b, defy) = ("razer:A1111", "razer:B2222", "35ef:0012");
        update(&[], w, cx);
        assert!(w.find("retry").visible());
        update(&[a, b, defy], w, cx);
        w.click("devices", cx);
        w.click(("option", 1usize), cx);
        let s = &view.read(cx).session;
        assert_eq!(s.visible_label(s.selected), "E");
        assert!(s.can_edit());
        w.press("cmd-k", cx);
        assert!(view.read(cx).picker.is_some());
        w.press("escape", cx);
        w.click("native", cx);
        w.press("cmd-k", cx);
        assert!(view.read(cx).picker.is_some());
        w.press("escape", cx);
        assert!(w.try_find("record").is_none());
        w.click(("layer", 1usize), cx);
        update(&[b, a, defy], w, cx);
        let s = &view.read(cx).session;
        assert_eq!(s.unit().id.0, b);
        assert_eq!(s.visible_label(s.selected), "Désactivé");
        update(&[a, defy], w, cx);
        assert!(view.read(cx).session.unit().reading.as_ref().unwrap().status == super::live::State::Disconnected);
        update(&[a, b, defy], w, cx);
        let s = &view.read(cx).session;
        assert_eq!(s.unit().id.0, b);
        assert!(s.unit().reading.as_ref().unwrap().status == super::live::State::Ready);
        w.click("devices", cx);
        w.click(("option", 2usize), cx);
        let s = &view.read(cx).session;
        assert_eq!(s.controls().len(), 70);
        assert_eq!(s.visible_label(0), "↑");
        w.click("neuron", cx);
        assert_eq!(view.read(cx).session.visible_label(0), "↑");
        w.click("native-layers", cx);
        w.click(("option", 0usize), cx);
        assert_eq!(view.read(cx).session.visible_label(0), "Esc");
    });
}

#[gpui_kit::test]
fn live_without_profiles_allows_only_available_layers(cx: &mut TestAppContext) {
    with_studio(cx, 1260., 750., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut data = reading(&["35ef:0012", "razer:A1111"]);
            data.profiles.clear();
            data.devices[1].asleep = true;
            data.devices[1].onboard = None;
            studio.live.as_mut().unwrap().update(&mut studio.session, data);
            cx.notify();
        });
        w.render_frame(cx);
        assert!(view.read(cx).session.native);
        w.press("cmd-p", cx);
        assert!(view.read(cx).switcher.is_none());
        w.click("devices", cx);
        w.click(("option", 1usize), cx);
        w.press("cmd-l", cx);
        assert!(view.read(cx).switcher.is_none());
        assert_eq!(view.read(cx).session.layer_count(), 0);
    });
}

#[gpui_kit::test]
fn receiver_selection_survives_identification_and_permission_change(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut data = reading(&["1532:00ab@00000001", "1532:00ab@00000002"]);
            for (i, d) in data.devices.iter_mut().enumerate() {
                d.location = Some(i as u32 + 1);
                d.error = Some("IOHIDDeviceOpen (0xE00002E2)".into());
                d.onboard = None;
            }
            studio.live.as_mut().unwrap().update(&mut studio.session, data);
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        assert!(w.find("permissions").visible());
        w.press("escape", cx);
        w.click("devices", cx);
        w.click(("option", 1usize), cx);
        view.update(cx, |studio, cx| {
            let mut data = reading(&["razer:B2222", "razer:A1111"]);
            data.devices[0].location = Some(2);
            data.devices[1].location = Some(1);
            studio.live.as_mut().unwrap().update(&mut studio.session, data);
            cx.notify();
        });
        w.render_frame(cx);
        let s = &view.read(cx).session;
        assert_eq!(s.units.len(), 2);
        assert_eq!(s.unit().id.0, "razer:B2222");
        assert!(w.try_find("permissions").is_none());
    });
}

fn with_mac_keyboard() -> neuron_runtime::Inventory {
    let mut inv = reading(&["35ef:0012"]);
    let id = neuron_io::units::BUILT_IN_KEYBOARD;
    inv.devices.push(neuron_runtime::DeviceStatus {
        id: id.into(),
        connection: id.into(),
        name: "Clavier intégré".into(),
        kind: Some(neuron_runtime::DeviceKind::StandardKeyboard),
        ..Default::default()
    });
    inv
}

#[gpui_kit::test]
fn mac_keyboard_edits_a_neuron_profile_only(cx: &mut TestAppContext) {
    use neuron_core::{Key, Signal};
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, with_mac_keyboard());
            cx.notify();
        });
        w.render_frame(cx);
        w.click("native", cx);
        w.click("devices", cx);
        w.input("macbook", cx);
        w.press("enter", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.unit().id.0, neuron_io::units::BUILT_IN_KEYBOARD);
        assert!(!s.native && !s.has_native() && !s.can_switch_automatically());
        assert!(w.try_find("native").is_none() && w.find("crosshair").visible());
        for (i, c) in s.controls().iter().enumerate() {
            assert_eq!(s.signal(i), c.signal);
            assert_eq!(s.input(i, 0).as_ref(), Some(&c.id));
        }
        assert!(w.find(("keyboard-key", 0x39usize)).visible());
        w.click("find-key", cx);
        w.input("caps lock", cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).session.control().signal, Some(Signal::Key(Key::CAPS_LOCK)));
        w.press("escape", cx);
        w.click("find-key", cx);
        w.input("fleche haut", cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).session.control().signal, Some(Signal::Key(Key::UP)));
        w.click("kind-circle-slash", cx);
        w.click("apply", cx);
        assert!(view.read(cx).dirty(0));
        view.update(cx, |studio, cx| {
            studio.live.as_mut().unwrap().update(&mut studio.session, with_mac_keyboard());
            cx.notify();
        });
        w.render_frame(cx);
        let s = &view.read(cx).session;
        assert_eq!(s.visible_label(s.selected), "Désactivé");
        assert!(!s.native_dirty());
        w.press("cmd-z", cx);
        assert!(!view.read(cx).dirty(0));
        w.press("cmd-shift-z", cx);
        assert!(view.read(cx).dirty(0));
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn keyboard_diagram_changes_letter_guides_without_retargeting_a_binding(cx: &mut TestAppContext) {
    use neuron_core::Key;
    with_studio(cx, 980., 620., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, with_mac_keyboard());
            studio.session.select_slot(1);
            cx.notify();
        });
        w.render_frame(cx);
        let q = ("keyboard-key", Key::Q.usage() as usize);
        assert_eq!(w.find(q).label(), Some("Q"));
        w.click(("keyboard-guide", 1usize), cx);
        assert_eq!(w.find(q).label(), Some("A · Position US Q"));
        assert!(!view.read(cx).dirty(0));
        w.click(q, cx);
        assert_eq!(view.read(cx).session.control().id.0, "key:q");
        w.click("kind-circle-slash", cx);
        w.click("apply", cx);
        assert_eq!(w.find(q).label(), Some("A · Position US Q → Désactivé"));
        w.click(("keyboard-guide", 0usize), cx);
        assert_eq!(w.find(q).label(), Some("Q → Désactivé"));
        w.click("list", cx);
        assert!(w.try_find(q).is_none());
        w.click("find-key", cx);
        w.input("q", cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).session.control().id.0, "key:q");
        w.press("escape", cx);
        w.click("crosshair", cx);
        w.press("cmd-z", cx);
        assert_eq!(w.find(q).label(), Some("Q"));
        assert!(!view.read(cx).dirty(0));
        for (arrow, position) in [("right", "key:w"), ("down", "key:s"), ("left", "key:a"), ("up", "key:q")] {
            w.press(arrow, cx);
            assert_eq!(view.read(cx).session.control().id.0, position);
        }
        w.press("enter", cx);
        assert!(view.read(cx).popup.is_some());
        w.press("escape", cx);
        w.click("activity", cx);
        w.click(("keyboard-guide", 1usize), cx);
        w.click(q, cx);
        assert_eq!(w.find(q).selected(), Some(true));
        w.press("a", cx);
        assert_eq!(view.read(cx).session.control().id.0, "key:a");
        assert_eq!(w.find(q).selected(), Some(false));
        w.press("q", cx);
        assert_eq!(w.find(q).selected(), Some(true));
        let studio = view.read(cx);
        assert!(studio.session.trace.is_some() && studio.popup.is_none());
        assert_eq!(studio.session.control().id.0, "key:q");
        assert!(studio.live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn keyboard_french_iso_uses_the_hardware_hint_and_keeps_each_model_independent(cx: &mut TestAppContext) {
    use super::snapshots::keyboard_inventory as inventory;
    use neuron_core::Key;
    with_studio(cx, 980., 620., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, inventory());
            studio.session.select_slot(1);
            cx.notify();
        });
        w.render_frame(cx);
        let cap = |usage: usize| ("keyboard-key", usage);
        let enter = cap(0x28);
        let iso = ("keyboard-guide", 1usize);
        let us = ("keyboard-guide", 0usize);
        assert_eq!(w.find(iso).selected(), Some(true));
        let tall = w.find(enter).bounds();
        assert!(tall.size.height > tall.size.width);
        assert!(w.find(cap(0x64)).label().unwrap().starts_with("@ ·"));
        assert!(w.find(cap(0x35)).label().unwrap().starts_with("< ·"));
        assert!(w.find(cap(0x1f)).label().unwrap().starts_with("é 2 ·"));
        assert!(w.find(cap(0x64)).bounds().top() < w.find(cap(0x35)).bounds().top());
        w.click("iso-enter-wing", cx);
        assert_eq!(view.read(cx).session.control().id.0, "key:enter");
        assert!(view.read(cx).popup.is_some());
        w.press("escape", cx);
        w.click(cap(0x31), cx);
        w.press("escape", cx);
        w.press("right", cx);
        assert_eq!(view.read(cx).session.control().id.0, "key:enter");
        w.click(us, cx);
        let wide = w.find(enter).bounds();
        assert!(wide.size.width > wide.size.height);
        assert!(w.try_find("iso-enter-wing").is_none());
        assert_eq!(w.find(cap(Key::Q.usage() as usize)).label(), Some("Q"));
        w.click("devices", cx);
        w.input("nuphy", cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).session.unit().id.0, "19f5:3246");
        assert_eq!(w.find(us).selected(), Some(true));
        w.click(iso, cx);
        view.update(cx, |studio, cx| {
            studio.live.as_mut().unwrap().update(&mut studio.session, inventory());
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(w.find(iso).selected(), Some(true));
        w.click("devices", cx);
        w.input("macbook", cx);
        w.press("enter", cx);
        assert_eq!(w.find(us).selected(), Some(true));
        w.click("find-key", cx);
        w.input("section iso", cx);
        w.press("enter", cx);
        assert!(view.read(cx).list);
        assert_eq!(view.read(cx).session.control().id.0, "key:intl_backslash");
        assert!(!view.read(cx).dirty(0));
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn keyboard_air75_keeps_the_navigation_column_and_searches_off_diagram_keys(cx: &mut TestAppContext) {
    with_studio(cx, 980., 620., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, super::snapshots::keyboard_inventory());
            studio.session.select_slot(2);
            studio.session.device_names.insert("19f5:3246".into(), "Bureau".into());
            cx.notify();
        });
        w.render_frame(cx);
        let cap = |usage: usize| ("keyboard-key", usage);
        for french in [false, true] {
            w.click(("keyboard-guide", french as usize), cx);
            let mut rects = vec![w.find("air-capture").bounds(), w.find("air-fn").bounds()];
            for c in view.read(cx).session.controls() {
                let Some(key) = w.try_find(cap(c.position)) else { continue };
                let b = key.bounds();
                assert!(b.left() >= px(super::NAV) && b.right() <= w.viewport_size().width);
                assert!(rects.iter().all(|other| !b.intersects(other)), "{}", c.name);
                rects.push(b);
            }
            assert_eq!(rects.len(), if french { 85 } else { 84 });
            for hidden in [0x68, 0x5f, 0xe6] {
                // F13, keypad 7 and right Option
                assert!(w.try_find(cap(hidden)).is_none());
            }
            let right = w.find(cap(0x4f)).bounds();
            let mut row = right.top();
            for usage in [0x4d, 0x4a, 0x4e, 0x4b, 0x4c] {
                // End through Delete
                let b = w.find(cap(usage)).bounds();
                assert_eq!(b.left(), right.left());
                assert!(b.bottom() < row);
                row = b.top();
            }
            assert_eq!(w.find(cap(0x52)).bounds().left(), w.find(cap(0x51)).bounds().left());
            assert!(w.find(cap(0xe5)).bounds().right() < w.find(cap(0x52)).bounds().left());
        }
        w.click(cap(0x52), cx);
        assert_eq!(view.read(cx).session.control().id.0, "key:up");
        w.press("escape", cx);
        w.press("right", cx);
        assert_eq!(view.read(cx).session.control().id.0, "key:end");
        w.click("find-key", cx);
        w.input("pave 7", cx);
        w.press("enter", cx);
        assert!(view.read(cx).list);
        assert_eq!(view.read(cx).session.control().id.0, "key:num_7");
        assert!(view.read(cx).popup.is_some());
        assert!(!view.read(cx).dirty(0));
    });
}

#[gpui_kit::test]
fn keyboard_tkl_keeps_hidden_keys_searchable_and_legends_independent(cx: &mut TestAppContext) {
    use super::snapshots::generic_keyboard_inventory;
    with_studio(cx, 1060., 680., |view, w, cx| {
        let tkl = ("keyboard-format", 1usize);
        let full = ("keyboard-format", 0usize);
        let iso = ("keyboard-guide", 1usize);
        let cap = |usage: usize| ("keyboard-key", usage);
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, generic_keyboard_inventory());
            cx.notify();
        });
        for slot in 1..=3 {
            view.update(cx, |studio, cx| {
                studio.session.select_slot(slot);
                cx.notify();
            });
            w.render_frame(cx);
            if slot < 3 {
                assert!(w.try_find(tkl).is_none());
            }
        }
        assert_eq!(view.read(cx).session.unit().id.0, "1234:abcd");
        assert_eq!(w.find(full).selected(), Some(true));
        let keypad = cap(0x5f);
        w.click(keypad, cx);
        w.click("kind-circle-slash", cx);
        w.click("apply", cx);
        w.click(tkl, cx);
        assert_eq!(w.find(cap(0x4f)).selected(), Some(true));
        w.press("left", cx);
        assert_eq!(view.read(cx).session.control().id.0, "key:down");
        for french in [false, true] {
            w.click(("keyboard-guide", french as usize), cx);
            assert_eq!(w.find(tkl).selected(), Some(true));
            assert_eq!(w.try_find("iso-enter-wing").is_some(), french);
            for usage in (0x53..=0x63).chain([0x67]).chain(0x6b..=0x6f) {
                assert!(w.try_find(cap(usage)).is_none());
            }
            for usage in (0x49..=0x52).chain(0x68..=0x6a) {
                assert!(w.find(cap(usage)).visible());
            }
        }
        w.click(cap(0x4b), cx);
        w.press("escape", cx);
        w.press("right", cx);
        assert_eq!(view.read(cx).session.control().id.0, "key:page_up");
        w.press("cmd-f", cx);
        w.input("pave 7", cx);
        w.press("enter", cx);
        assert!(view.read(cx).list);
        assert_eq!(view.read(cx).session.control().id.0, "key:num_7");
        assert!(view.read(cx).popup.is_some());
        w.press("escape", cx);
        w.click("crosshair", cx);
        assert_eq!(w.find(tkl).selected(), Some(true));
        assert_eq!(w.find(cap(0x4f)).selected(), Some(true));
        w.click(full, cx);
        assert_eq!(w.find(iso).selected(), Some(true));
        assert!(w.find(keypad).label().unwrap().contains("Désactivé"));
        w.press("cmd-z", cx);
        assert!(!view.read(cx).dirty(0));
    });
}

#[gpui_kit::test]
fn keyboard_diagram_fits_every_observable_position_without_overlap(cx: &mut TestAppContext) {
    with_studio(cx, 980., 620., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = with_mac_keyboard();
            inv.devices.push(neuron_runtime::DeviceStatus {
                id: "1234:abcd".into(),
                connection: "1234:abcd".into(),
                name: "Example keyboard".into(),
                kind: Some(neuron_runtime::DeviceKind::StandardKeyboard),
                ..Default::default()
            });
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        for (slot, french) in [(1, false), (1, true), (2, false), (2, true)] {
            view.update(cx, |studio, cx| {
                studio.session.select_slot(slot);
                cx.notify();
            });
            w.render_frame(cx);
            w.click(("keyboard-guide", french as usize), cx);
            let mut rects = Vec::new();
            for c in view.read(cx).session.controls() {
                if !french && c.position == 0x64 {
                    assert!(w.try_find(("keyboard-key", c.position)).is_none());
                    continue;
                }
                let key = w.find(("keyboard-key", c.position));
                assert!(key.visible(), "{}", c.name);
                let b = key.bounds();
                assert!(b.left() >= px(super::NAV) && b.right() <= w.viewport_size().width);
                assert!(b.top() >= px(super::BAR + 78.) && b.bottom() <= w.viewport_size().height - px(64.));
                assert!(rects.iter().all(|other| !b.intersects(other)), "{}", c.name);
                rects.push(b);
            }
            assert!(rects.len() > 70);
        }
        w.click(("keyboard-key", 0x5fusize), cx);
        assert_eq!(view.read(cx).session.control().id.0, "key:num_7");
        assert!(view.read(cx).popup.is_some());
    });
}

#[gpui_kit::test]
fn keyboard_search_follows_the_french_legend_and_keeps_us_positions_available(cx: &mut TestAppContext) {
    let (window, view) = mount(cx, 980., 620.);
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, super::snapshots::keyboard_inventory());
            studio.session.select_slot(1);
            cx.notify();
        });
        w.render_frame(cx);
        for (query, position) in [
            ("a", "key:q"),
            ("Q", "key:a"),
            ("us a", "key:a"),
            ("US \\", "key:backslash"),
            ("e\u{301}", "key:2"),
            ("é", "key:2"),
            ("è", "key:7"),
            ("e", "key:e"),
            ("à", "key:0"),
            ("ç", "key:9"),
            ("ù", "key:quote"),
            ("@", "key:intl_backslash"),
            ("<", "key:grave"),
            ("=", "key:slash"),
            ("-", "key:equal"),
            ("’", "key:4"),
            ("m", "key:semicolon"),
            (",", "key:m"),
            ("fleche haut", "key:up"),
        ] {
            w.press("cmd-f", cx);
            w.input(query, cx);
            w.press("enter", cx);
            assert!(view.read(cx).popup.is_some(), "{query}");
            assert_eq!(view.read(cx).session.control().id.0, position, "{query}");
            w.press("escape", cx);
        }
        w.click("find-key", cx);
        w.input("a", cx);
    })
    .unwrap();
    // Let the filter subscription scroll back from the arrow keys to the first results.
    cx.run_until_parked();
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        let us_a = view.read(cx).session.controls().iter().position(|c| c.id.0 == "key:a").unwrap();
        assert_eq!(w.find(("option", us_a)).label(), Some("Q · Position US A"));
        w.click(("option", us_a), cx);
        assert_eq!(view.read(cx).session.control().id.0, "key:a");
        w.press("escape", cx);
        w.press("cmd-f", cx);
        w.input("a", cx);
        w.press("down", cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).session.control().id.0, "key:a");
        w.press("escape", cx);
        w.click("list", cx);
        w.press("cmd-f", cx);
        w.input("a", cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).session.control().id.0, "key:a");
        assert!(!view.read(cx).dirty(0));
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn mac_keyboard_search_prefers_the_physical_key_to_another_keys_action(cx: &mut TestAppContext) {
    with_studio(cx, 1024., 660., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = with_mac_keyboard();
            inv.profiles[0].1.layers[0] = neuron_core::Layer::new("base", "Base").bind(
                neuron_io::units::BUILT_IN_KEYBOARD,
                "key:a",
                neuron_core::Action::keys(&[neuron_core::Key::D]),
            );
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            studio.session.select_slot(1);
            cx.notify();
        });
        w.render_frame(cx);
        let s = &view.read(cx).session;
        let found = super::Library::Keys.results(s, "d");
        assert!(found.iter().any(|&i| s.controls()[i].id.0 == "key:a"));
        w.click("find-key", cx);
        w.input("d", cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).session.control().id.0, "key:d");
    });
}

#[gpui_kit::test]
fn mac_keyboard_stays_in_neuron_when_leaving_a_simulation_started_on_the_defy(cx: &mut TestAppContext) {
    with_studio(cx, 1024., 660., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, with_mac_keyboard());
            cx.notify();
        });
        w.render_frame(cx);
        w.click("native", cx);
        w.click("activity", cx);
        w.click(("key", 0usize), cx);
        assert!(view.read(cx).session.trace.is_some());
        w.click("devices", cx);
        w.click(("option", 1usize), cx);
        assert!(
            view.read(cx)
                .session
                .controls()
                .iter()
                .filter(|c| c.position != 0x64) // ISO Section belongs only to the French diagram.
                .all(|c| w.find(("keyboard-key", c.position)).selected() == Some(false))
        );
        w.click("find-key", cx);
        w.input("commande droite", cx);
        w.press("enter", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.control().id.0, "key:right_gui");
        assert!(s.trace.is_some());
        w.click("done", cx);
        assert!(!view.read(cx).session.native);
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn external_keyboard_edits_follow_the_model_across_refreshes(cx: &mut TestAppContext) {
    use neuron_io::scan::KeyboardTransport;
    let inventory = |transport| {
        let mut inv = with_mac_keyboard();
        inv.devices.push(neuron_runtime::DeviceStatus {
            id: "1234:abcd".into(),
            connection: "1234:abcd".into(),
            vendor_id: 0x1234,
            product_id: 0xabcd,
            name: "Example 75".into(),
            kind: Some(neuron_runtime::DeviceKind::StandardKeyboard),
            keyboard_transport: Some(transport),
            ..Default::default()
        });
        inv
    };
    with_studio(cx, 1024., 660., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, inventory(KeyboardTransport::Bluetooth));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("native", cx);
        w.click("devices", cx);
        w.input("externe bluetooth", cx);
        w.press("enter", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.unit().id.0, "1234:abcd");
        assert!(!s.native && !s.has_native() && !s.can_switch_automatically());
        assert!(w.try_find("native").is_none() && w.try_find("device-settings").is_none());
        let keys = super::Library::Keys;
        for (q, id) in [("debut", "key:home"), ("f20", "key:f20"), ("pave entree", "key:num_enter"), ("7", "key:7")] {
            assert_eq!(s.controls()[keys.results(s, q)[0]].id.0, id);
        }
        for query in ["caps lock", "verr maj", "⇪"] {
            assert_eq!(s.controls()[keys.results(s, query)[0]].id.0, "key:caps_lock");
        }
        for hidden in ["key:f21", "key:print_screen"] {
            assert!(!s.controls().iter().any(|c| c.id.0 == hidden));
        }
        w.click("find-key", cx);
        w.input("pave 7", cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).session.control().id.0, "key:num_7");
        w.click("kind-circle-slash", cx);
        w.click("apply", cx);
        assert!(view.read(cx).dirty(0));
        view.update(cx, |studio, cx| {
            studio.live.as_mut().unwrap().update(&mut studio.session, with_mac_keyboard());
            assert!(!studio.session.device_ready());
            studio.live.as_mut().unwrap().update(&mut studio.session, inventory(KeyboardTransport::Usb));
            cx.notify();
        });
        w.render_frame(cx);
        let s = &view.read(cx).session;
        assert_eq!(s.unit().reading.as_ref().unwrap().connection, "USB");
        assert_eq!(s.control().id.0, "key:num_7");
        assert_eq!(s.visible_label(s.selected), "Désactivé");
        assert!(!s.native_dirty());
        w.press("cmd-z", cx);
        assert!(!view.read(cx).dirty(0));
        w.click("devices", cx);
        w.input("macbook", cx);
        w.press("enter", cx);
        assert!(keys.results(&view.read(cx).session, "pave").is_empty());
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn drafts_follow_profiles_through_scans_and_guard_closing(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, reading(&["razer:B2222"]));
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        w.click("kind-circle-slash", cx);
        w.click("apply", cx);
        assert!(view.read(cx).dirty(0));
        view.update(cx, |studio, cx| {
            let mut inv = reading(&["35ef:0012", "razer:B2222"]);
            let mut other = inv.profiles[0].1.clone();
            other.name = "Other".into();
            inv.originals.insert("other".into(), other.clone());
            inv.profiles.insert(0, ("other".into(), other));
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        let s = &view.read(cx).session;
        assert_eq!(s.profile, 1);
        assert_eq!(s.visible_label(s.selected), "Désactivé");
        w.press("cmd-z", cx);
        assert!(!view.read(cx).dirty(1));
        w.press("cmd-shift-z", cx);
        assert!(view.read(cx).dirty(1));
        w.click("profiles", cx);
        w.click(("option", 0usize), cx);
        w.press("cmd-z", cx);
        assert_eq!(view.read(cx).session.profile, 0);
        w.press("cmd-w", cx);
        assert!(matches!(view.read(cx).modal, Some(super::editor::Op::Quit(None))));
        w.press("escape", cx);
        w.click("profiles", cx);
        w.click(("option", 1usize), cx);
        w.click("profiles", cx);
        w.click("manage-profile", cx);
        w.click("op-undo-2", cx);
        w.press("enter", cx);
        assert!(view.read(cx).dirty(1));
        w.click("confirm-op", cx);
        assert!(!view.read(cx).dirty(1));
    });
}

#[gpui_kit::test]
fn create_duplicate_and_remove_layers_and_profiles(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, reading(&["razer:B2222"]));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("profiles", cx);
        w.click("new-profile", cx);
        w.input("Office", cx);
        w.press("enter", cx);
        assert!(view.read(cx).modal.is_some(), "{:?}", view.read(cx).session.profile().name);
        w.input(" 2", cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).session.profile().name, "Office 2");
        w.click("layers", cx);
        w.click("manage-layers", cx);
        w.click("op-plus", cx);
        w.input("Nav", cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).session.layer, 1);
        w.click("layers", cx);
        w.click("manage-layers", cx);
        w.click("op-copy", cx);
        w.click("confirm-op", cx);
        assert_eq!(view.read(cx).session.layer_count(), 3);
        w.click("layers", cx);
        w.click("manage-layers", cx);
        w.click("op-trash", cx);
        w.click("confirm-op", cx);
        assert_eq!(view.read(cx).session.layer_count(), 2);
        w.click("profiles", cx);
        w.click("manage-profile", cx);
        w.click("op-copy", cx);
        w.click("confirm-op", cx);
        assert_eq!(view.read(cx).session.profile, 2);
        assert_eq!(view.read(cx).session.layer_count(), 2);
        w.click("profiles", cx);
        w.click("manage-profile", cx);
        w.click("op-trash", cx);
        w.click("confirm-op", cx);
        assert_eq!(view.read(cx).session.profiles.len(), 2);
        assert!(view.read(cx).dirty(1));
    });
}

#[gpui_kit::test]
fn explicit_save_and_external_change(cx: &mut TestAppContext) {
    let temp = std::env::temp_dir().join(format!(
        "studio-editor-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::create_dir(&temp).unwrap();
    let (events, _) = async_channel::unbounded();
    let engine = super::background::engine(temp.clone(), events, Default::default(), Default::default());
    let (handle, view) = mount(cx, 1060., 680.);
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let live = studio.live.as_mut().unwrap();
            let mut inventory = reading(&["razer:B2222"]);
            let wheel =
                inventory.devices[0].onboard.as_mut().unwrap().buttons.iter_mut().find(|b| b.button == 3).unwrap();
            let key = |name| neuron_devices::razer::mapping::Action::Key {
                modifiers: 0,
                key: neuron_core::Key::from_name(name).unwrap(),
            };
            wheel.normal = key("f13");
            wheel.hypershift = key("f14");
            live.update(&mut studio.session, inventory);
            live.docs.store = Some(engine.reader().profile_store());
            cx.notify();
        });
        w.render_frame(cx);
        w.press("cmd-n", cx);
        w.input("Focus", cx);
        w.press("enter", cx);
        assert!(view.read(cx).dirty(1));
        assert!(!temp.join("profiles/focus.json").exists());
        let wheel = view.read(cx).session.controls().iter().position(|c| c.id.0 == "wheel_click").unwrap();
        for (i, key) in ["r", "m"].into_iter().enumerate() {
            w.click(("layer", i), cx);
            w.click(("tag", wheel), cx);
            w.click("record", cx);
            w.press(key, cx);
            w.click("apply", cx);
        }
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
        assert!(!temp.join("profiles/focus.json").exists());
        w.press("cmd-s", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let file = temp.join("profiles/focus.json");
    let contents = std::fs::read_to_string(&file).unwrap();
    assert!(contents.contains("Focus"));
    assert!(contents.contains("key:f13") && contents.contains("key:f14"));
    assert!(!contents.contains("wheel_click") && !contents.contains("hypershift"));
    cx.update_window(handle, |_, w, cx| {
        assert!(!view.read(cx).dirty(1));
        assert!(view.read(cx).modal.is_none());
        assert!(engine.routing.has_profile("focus"));
        assert_eq!(engine.routing.snapshot().active.as_deref(), Some("default"));
        w.render_frame(cx);
        w.click("activate-profile", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let studio = view.read(cx);
        let docs = &studio.live.as_ref().unwrap().docs;
        assert!(studio.modal.is_none());
        assert!(!docs.sync_failed(1) && docs.active(1));
        assert_eq!(engine.routing.snapshot().active.as_deref(), Some("focus"));
        assert!(!engine.routing.running());
    });
    assert_eq!(std::fs::read_dir(temp.join("profiles")).unwrap().count(), 2);
    let other = contents.replace("Focus", "External");
    std::fs::write(&file, &other).unwrap();
    cx.update_window(handle, |_, w, cx| {
        assert!(!view.read(cx).dirty(1));
        w.render_frame(cx);
        w.click("profiles", cx);
        w.click("manage-profile", cx);
        w.click("op-pen-line", cx);
        w.input(" 2", cx);
        w.press("enter", cx);
        assert!(view.read(cx).dirty(1));
        w.press("cmd-s", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(view.read(cx).dirty(1));
        assert!(matches!(view.read(cx).modal, Some(super::editor::Op::Error(_))));
    });
    assert_eq!(std::fs::read_to_string(&file).unwrap(), other);
    std::fs::remove_dir_all(temp).unwrap();
}

#[gpui_kit::test]
fn layer_actions_preserve_target_and_block_removal(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, reading(&["razer:B2222"]));
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        w.click("kind-layers", cx);
        w.click("new-target-layer", cx);
        w.input("Navigation", cx);
        w.press("enter", cx);
        w.click("layers", cx);
        w.click(("option", 0usize), cx);
        w.press("enter", cx);
        w.click("kind-layers", cx);
        w.click(("action", 0usize), cx);
        w.click(("mode", 1usize), cx);
        w.click("apply", cx);
        let s = &view.read(cx).session;
        assert!(
            matches!(s.resolve(s.selected,0),Some((0,super::Binding::Layer{mode:neuron_core::LayerMode::Hold,layer})) if layer==&s.profile().layers[1].id)
        );
        w.click("layers", cx);
        w.click(("option", 1usize), cx);
        w.click("layers", cx);
        w.click("manage-layers", cx);
        w.click("op-trash", cx);
        w.click("confirm-op", cx);
        assert!(matches!(view.read(cx).modal, Some(super::editor::Op::Error(_))));
        assert_eq!(view.read(cx).session.layer_count(), 2);
        w.press("escape", cx);
        w.press("cmd-z", cx);
        assert_eq!(view.read(cx).session.layer, 0);
        w.press("enter", cx);
        w.click("kind-mouse", cx);
        w.click(("action", 5usize), cx);
        w.click("apply", cx);
        let s = &view.read(cx).session;
        assert!(matches!(
            s.resolve(s.selected, 0),
            Some((0, super::Binding::Scroll { direction: neuron_core::Cardinal::Up }))
        ));
    });
}

#[gpui_kit::test]
fn native_profiles_are_independent_from_neuron_and_other_receivers(cx: &mut TestAppContext) {
    use super::{razer::Load, snapshots::razer_buttons};
    with_studio(cx, 1060., 680., |view, w, cx| {
        let (a, b) = ("razer:A1111", "razer:B2222");
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, reading(&[a, b, "35ef:0012"]));
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.find("native-profiles").visible());
        w.click("native", cx);
        assert!(w.find(("layer", 1usize)).visible());
        w.click("native-profiles", cx);
        assert!(w.find(("option", 2usize)).visible());
        assert!(w.try_find(("option", 3usize)).is_none());
        w.input("creation", cx);
        w.press("enter", cx);
        let s = &view.read(cx).session;
        let p = s.native_profiles().unwrap();
        assert_eq!((p.shown().number, p.active), (3, 1));
        assert!(s.controls().is_empty());
        let Load::Pending(token) = p.shown().state else { panic!("expected a slot read") };
        w.click(("layer", 1usize), cx);
        w.click("devices", cx);
        w.click(("option", 1usize), cx);
        view.update(cx, |studio, cx| {
            let s = &mut studio.session;
            s.finish_preview(&a.into(), 3, token, Ok(razer_buttons(3)));
            assert_eq!(s.native_profiles().unwrap().shown().number, 1);
            assert_eq!(s.visible_label(s.selected), "Précédent");
            let mut inv = reading(&[b, a, "35ef:0012"]);
            inv.devices[1].onboard.as_mut().unwrap().profiles = vec![5, 1, 3];
            studio.live.as_mut().unwrap().update(s, inv);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("devices", cx);
        w.click(("option", 1usize), cx);
        let s = &view.read(cx).session;
        assert_eq!(s.native_profiles().unwrap().shown().number, 3);
        assert_eq!(s.visible_label(s.selected), "Q");
        w.click(("layer", 0usize), cx);
        let s = &view.read(cx).session;
        assert_eq!(s.visible_label(s.selected), "←");
        w.click("neuron", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.visible_label(s.selected), "←");
        assert!(!view.read(cx).dirty(0));
        w.press("cmd-shift-p", cx);
        w.input("actif", cx);
        w.press("enter", cx);
        let s = &view.read(cx).session;
        assert!(!s.native);
        assert_eq!(s.native_profiles().unwrap().shown().number, 1);
        w.click("devices", cx);
        w.click(("option", 2usize), cx);
        assert!(w.try_find("native-profiles").is_none());
        w.press("cmd-shift-p", cx);
        assert!(view.read(cx).switcher.is_none());
    });
}

#[gpui_kit::test]
fn native_profiles_search_uses_slot_numbers_and_live_status_over_similar_names(cx: &mut TestAppContext) {
    use super::{Library::NativeProfiles as Profiles, native::Value, razer::Load, snapshots::razer_buttons};
    use neuron_devices::razer::mapping::Action;
    with_studio(cx, 1060., 680., |view, w, cx| {
        let id = "razer:A1111";
        let inventory = || {
            let mut inv = reading(&[id, "razer:B2222"]);
            inv.devices[0].onboard.as_mut().unwrap().profiles = vec![5, 1, 3];
            inv.layer_names.insert(
                id.into(),
                [(5, "Inactif 2 · Dernière lecture".into()), (1, "FPS 3".into()), (3, "Création FPS 2".into())].into(),
            );
            inv
        };
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let s = &mut studio.session;
            studio.live.as_mut().unwrap().update(s, inventory());
            s.native = true;
            assert_eq!(Profiles.results(s, "3"), [2]);
            assert_eq!(Profiles.results(s, "profil 3"), [2]);
            assert_eq!(Profiles.results(s, "actif"), [1]);
            assert_eq!(Profiles.results(s, "inactif"), [0]);
            assert_eq!(Profiles.results(s, "FPS 3"), [1]);
            assert_eq!(Profiles.results(s, "fps 2"), [2]);
            assert!(Profiles.results(s, "dernière lecture").is_empty());
            assert!(Profiles.results(s, "2").is_empty());
            assert!(Profiles.results(s, "profil 2").is_empty());
            cx.notify();
        });
        w.render_frame(cx);
        w.press("cmd-shift-p", cx);
        w.input("3", cx);
        assert!(w.try_find(("option", 1usize)).is_none());
        assert_eq!(w.find(("option", 2usize)).label(), Some("Création FPS 2"));
        w.press("enter", cx);
        view.update(cx, |studio, cx| {
            let s = &mut studio.session;
            let p = s.native_profiles().unwrap();
            assert_eq!((p.shown().number, p.active), (3, 1));
            let Load::Pending(token) = p.shown().state else { panic!() };
            s.finish_preview(&id.into(), 3, token, Ok(razer_buttons(3)));
            s.preview_layer(1);
            s.select(s.controls().iter().position(|c| c.id.0 == "dpi_cycle").unwrap());
            s.stage(Value::Button(Action::Disabled));
            assert_eq!(Profiles.results(s, "brouill"), [2]);
            assert_eq!(Profiles.results(s, "brouillon creation"), [2]);
            assert_eq!(Profiles.results(s, "brouillon 3"), [2]);
            assert!(Profiles.results(s, "actif brouillon").is_empty());
            s.select_slot(1);
            assert!(Profiles.results(s, "brouillon").is_empty());
            s.select_slot(0);
            let mut asleep = inventory();
            asleep.devices[0].asleep = true;
            asleep.devices[0].onboard = None;
            let live = studio.live.as_mut().unwrap();
            live.update(s, asleep);
            assert!(Profiles.results(s, "actif").is_empty());
            assert_eq!(Profiles.results(s, "dernière lecture"), [1]);
            assert_eq!(Profiles.results(s, "brouillon"), [2]);
            live.update(s, inventory());
            assert_eq!(Profiles.results(s, "actif profil 1"), [1]);
            s.undo_native(false);
            assert!(Profiles.results(s, "brouillon").is_empty());
            assert!(live.test_command.is_none());
            cx.notify();
        });
    });
}

#[gpui_kit::test]
fn stale_native_replies_and_deleted_slots_do_not_replace_the_current_preview(cx: &mut TestAppContext) {
    use super::{razer::Load, snapshots::razer_buttons};
    with_studio(cx, 1260., 800., |view, w, cx| {
        let a = "razer:A1111";
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, reading(&[a]));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("native", cx);
        w.click("native-profiles", cx);
        w.click(("option", 1usize), cx);
        let Load::Pending(first) = view.read(cx).session.native_profiles().unwrap().shown().state else { panic!() };
        view.update(cx, |studio, cx| {
            studio.session.finish_preview(&a.into(), 3, first, Err("asleep".into()));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("retry-native", cx);
        let Load::Pending(retry) = view.read(cx).session.native_profiles().unwrap().shown().state else { panic!() };
        assert_ne!(retry, first);
        view.update(cx, |studio, cx| {
            let s = &mut studio.session;
            s.finish_preview(&a.into(), 3, first, Ok(razer_buttons(3)));
            assert!(s.controls().is_empty());
            let mut inv = reading(&[a]);
            let o = inv.devices[0].onboard.as_mut().unwrap();
            o.profiles = vec![1, 5];
            o.active = 5;
            studio.live.as_mut().unwrap().update(s, inv);
            s.finish_preview(&a.into(), 3, retry, Ok(razer_buttons(3)));
            assert_eq!(s.native_profiles().unwrap().shown().number, 5);
            assert_eq!(s.visible_label(s.selected), "Précédent");
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.try_find("retry-native").is_none());
    });
}

#[track_caller]
fn pending_preview(studio: &Studio) -> u64 {
    let super::razer::Load::Pending(token) = studio.session.native_profiles().unwrap().shown().state else {
        panic!("expected a profile read")
    };
    token
}

#[gpui_kit::test]
fn mouse_reconnect_restores_the_usb_draft_after_a_partial_bluetooth_scan(cx: &mut TestAppContext) {
    use super::{native::Value, snapshots::razer_buttons};
    use neuron_devices::razer::mapping::Action;
    with_studio(cx, 1060., 680., |view, w, cx| {
        let id = "razer:A1111";
        let mouse = |bluetooth: bool| {
            let mut inv = reading(&[id]);
            let d = &mut inv.devices[0];
            d.connection = if bluetooth { "068e:00ac" } else { "1532:00aa" }.into();
            d.bluetooth = bluetooth;
            d.location = (!bluetooth).then_some(42);
            if bluetooth {
                d.onboard.as_mut().unwrap().profiles = vec![5, 1, 3];
            }
            inv
        };
        let apply = |inv, w: &mut Window, cx: &mut App| {
            view.update(cx, |studio, cx| {
                studio.apply_inventory(inv, cx);
                cx.notify();
            });
            w.render_frame(cx);
        };
        view.update(cx, |studio, _| studio.prepare_live());
        apply(mouse(false), w, cx);
        w.click("native", cx);
        w.click("native-profiles", cx);
        w.click(("option", 1usize), cx);
        w.click(("layer", 1usize), cx);
        view.update(cx, |studio, cx| {
            let token = pending_preview(studio);
            let s = &mut studio.session;
            s.finish_preview(&id.into(), 3, token, Ok(razer_buttons(3)));
            s.select(s.controls().iter().position(|c| c.id.0 == "forward").unwrap());
            s.stage(Value::Button(Action::Disabled));
            assert_eq!(s.native_count(), 1);
            cx.notify();
        });
        apply(mouse(false), w, cx);
        let usb = pending_preview(view.read(cx));
        apply(reading(&["razer:B2222"]), w, cx);
        let s = &view.read(cx).session;
        assert_eq!(s.unit().id.0, id);
        assert!(s.native && !s.can_save_native());
        w.click("native-drafts", cx);
        w.click(("native-draft", 0usize), cx);
        assert!(w.try_find(("show-native-change", 0usize)).is_none());
        w.press("escape", cx);
        w.press("escape", cx);

        // A failed DPI query can also leave the runtime type unknown on USB.
        let mut incomplete = mouse(false);
        incomplete.devices[0].kind = None;
        incomplete.devices[0].dpi = None;
        incomplete.devices[0].onboard = None;
        incomplete.devices[0].error = Some("Incomplete USB read".into());
        apply(incomplete, w, cx);
        assert!(view.read(cx).session.native_dirty());
        assert!(!view.read(cx).session.can_save_native());

        let mut partial = mouse(true);
        partial.devices[0].onboard = None;
        partial.devices[0].error = Some("Incomplete read".into());
        apply(partial, w, cx);
        assert!(view.read(cx).session.native_dirty());
        assert!(w.try_find("native-profiles").is_none());
        apply(mouse(true), w, cx);
        assert_eq!(view.read(cx).session.native_number(), Some(3));
        assert_eq!(w.find(("layer", 1usize)).selected(), Some(true));
        let bluetooth = pending_preview(view.read(cx));
        apply(mouse(false), w, cx);
        view.update(cx, |studio, cx| {
            let current = pending_preview(studio);
            let s = &mut studio.session;
            s.finish_preview(&id.into(), 3, usb, Ok(razer_buttons(1)));
            s.finish_preview(&id.into(), 3, bluetooth, Err("late".into()));
            assert!(s.controls().is_empty() && !s.can_save_native());
            s.finish_preview(&id.into(), 3, current, Ok(razer_buttons(3)));
            assert_eq!(s.control().id.0, "forward");
            assert_eq!(s.native_change(s.selected), Some(&Value::Button(Action::Disabled)));
            assert!(s.can_save_native() && !s.native_conflicts());
            cx.notify();
        });
        w.render_frame(cx);
        w.press("cmd-z", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.visible_label(s.selected), "→");
        w.press("cmd-shift-z", cx);
        assert_eq!(view.read(cx).session.native_count(), 1);
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn mouse_reconnect_only_offers_retry_while_the_receiver_is_ready(cx: &mut TestAppContext) {
    use super::{native::Value, snapshots::razer_buttons};
    use neuron_devices::razer::mapping::Action;
    with_studio(cx, 1060., 680., |view, w, cx| {
        let id = "razer:A1111";
        let scan = |active| {
            let mut inv = reading(&[id]);
            inv.devices[0].location = Some(42);
            let onboard = inv.devices[0].onboard.as_mut().unwrap();
            onboard.active = active;
            onboard.buttons = razer_buttons(active);
            inv
        };
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.apply_inventory(scan(1), cx);
            studio.session.native = true;
            studio.session.stage(Value::Button(Action::Disabled));
            studio.apply_inventory(scan(3), cx);
            let token = pending_preview(studio);
            studio.session.finish_preview(&id.into(), 1, token, Err("timeout".into()));
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        assert!(w.find("retry-native").visible());
        w.press("escape", cx);
        view.update(cx, |studio, cx| {
            studio.apply_inventory(reading(&[]), cx);
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        assert!(view.read(cx).popup.is_some());
        assert!(w.try_find("retry-native").is_none());
        w.press("escape", cx);
        view.update(cx, |studio, cx| {
            studio.apply_inventory(scan(3), cx);
            let token = pending_preview(studio);
            let s = &mut studio.session;
            assert!(s.controls().is_empty() && !s.can_save_native());
            s.finish_preview(&id.into(), 1, token, Ok(razer_buttons(1)));
            assert_eq!(s.native_number(), Some(1));
            assert_eq!(s.native_count(), 1);
            assert!(s.can_save_native());
            assert!(studio.live.as_ref().unwrap().test_command.is_none());
        });
    });
}

#[gpui_kit::test]
fn mouse_reconnect_naga_plate_swap_rejects_late_preview_and_keeps_the_edited_button(cx: &mut TestAppContext) {
    use super::{Device, demo, native::Value};
    use neuron_devices::razer::mapping::Action;
    with_studio(cx, 1060., 680., |view, w, cx| {
        let id = "razer:N3333";
        let refresh = |plate, w: &mut Window, cx: &mut App| {
            view.update(cx, |studio, cx| {
                let mut inv = reading(&["1532:00e8"]);
                let d = &mut inv.devices[0];
                d.id = id.into();
                d.serial = Some("N3333".into());
                d.location = Some(42);
                d.naga_plate_buttons = Some(plate);
                studio.apply_inventory(inv, cx);
                cx.notify();
            });
            w.render_frame(cx);
        };
        view.update(cx, |studio, _| studio.prepare_live());
        refresh(6, w, cx);
        w.click("native", cx);
        w.click(("plate", 6usize), cx);
        w.press("right", cx);
        w.click(("layer", 1usize), cx);
        w.click("native-profiles", cx);
        w.click(("option", 1usize), cx);
        let edit = Value::Button(Action::DpiClutch { x: 1200, y: 2400 });
        view.update(cx, |studio, cx| {
            let token = pending_preview(studio);
            studio.session.finish_preview(&id.into(), 2, token, Ok(demo::model_buttons(Device::Naga)));
            assert_eq!(studio.session.control().id.0, "plate6_2");
            studio.session.stage(edit.clone());
            cx.notify();
        });
        refresh(6, w, cx);
        let old = pending_preview(view.read(cx));
        refresh(6, w, cx);
        assert_eq!(pending_preview(view.read(cx)), old);
        refresh(12, w, cx);
        assert_eq!(w.find(("plate", 6usize)).selected(), Some(true));
        assert!(!view.read(cx).session.can_save_native());
        view.update(cx, |studio, cx| {
            let current = pending_preview(studio);
            studio.session.finish_preview(&id.into(), 2, old, Err("late".into()));
            assert_eq!(pending_preview(studio), current);
            let s = &mut studio.session;
            s.finish_preview(&id.into(), 2, current, Ok(demo::model_buttons(Device::Naga)));
            assert_eq!(s.native_number(), Some(2));
            assert_eq!(s.active_layer(), 1);
            assert_eq!(s.control().id.0, "plate6_2");
            assert_eq!(s.native_change(s.selected), Some(&edit));
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(w.find(("plate", 6usize)).selected(), Some(true));
        let fitted = w.find(("plate", 12usize));
        assert_eq!(fitted.selected(), Some(false));
        assert!(fitted.label().unwrap().starts_with("Plaque installée"));
        assert!(fitted.bounds().right() <= w.find("minus").bounds().left());
        assert!(w.find("manage-native").bounds().right() <= w.viewport_size().width);
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn tartarus_diagonals_edit_test_and_restore_the_two_adjacent_actions(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = super::snapshots::stick_reading(&["1532:02eb"]);
            inv.profiles[0].1.layers.push(neuron_core::Layer::new("game", "Game"));
            inv.originals = inv.profiles.iter().cloned().collect();
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        let index = |id: &str, cx: &App| view.read(cx).session.controls().iter().position(|c| c.id.0 == id).unwrap();
        let ur = index("stick_up_right", cx);
        let ul = index("stick_up_left", cx);
        for id in ["stick_up_left", "stick_up_right", "stick_down_left", "stick_down_right"] {
            let i = index(id, cx);
            assert!(w.find(("detail", i)).visible());
        }
        let label = |i, cx: &App| view.read(cx).session.visible_label(i);
        assert_eq!(label(ur, cx), "E");
        assert_eq!(label(ul, cx), "W + A");
        w.click(("detail", ur), cx);
        w.click("kind-rotate-ccw", cx);
        w.click("apply", cx);
        assert_eq!(label(ur, cx), "W + D");
        w.press("cmd-z", cx);
        assert_eq!(label(ur, cx), "E");
        w.click(("detail", ul), cx);
        w.click("record", cx);
        w.press("q", cx);
        w.click("apply", cx);
        let s = &view.read(cx).session;
        assert_eq!(
            s.resolve(ul, 1),
            Some((0, &neuron_core::Action::keys(&[neuron_core::Key::from_name("q").unwrap()])))
        );
        assert_eq!(label(index("stick_up", cx), cx), "W");
        assert!(!s.native_dirty());
        w.click("activity", cx);
        w.click(("detail", ul), cx);
        assert_eq!(view.read(cx).session.trace.as_ref().unwrap()[3], "Q");
        w.click(("detail", index("stick_down_left", cx)), cx);
        assert_eq!(view.read(cx).session.trace.as_ref().unwrap()[3], "S + A");
        view.update(cx, |studio, _| {
            let s = &mut studio.session;
            s.units[s.slot].stick_tuning.cardinal_only = true;
            s.select(ur);
            assert_eq!(s.trace.as_ref().unwrap()[3], "Diagonales désactivées");
        });
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn tartarus_upper_layer_can_combine_or_inherit_the_same_corner(cx: &mut TestAppContext) {
    use neuron_core::{Action, Key, Layer};
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = super::snapshots::stick_reading(&["1532:02eb"]);
            inv.profiles[0].1.layers.push(Layer::new("game", "Game").bind(
                "1532:02eb",
                "stick:right",
                Action::keys(&[Key::A]),
            ));
            inv.originals = inv.profiles.iter().cloned().collect();
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            studio.change_layer(1);
            cx.notify();
        });
        w.render_frame(cx);
        let ur = view.read(cx).session.controls().iter().position(|c| c.id.0 == "stick_up_right").unwrap();
        let label = |cx: &App| view.read(cx).session.visible_label(ur);
        assert_eq!(label(cx), "E");
        w.click(("detail", ur), cx);
        w.input("combiner", cx);
        w.click("kind-combine", cx);
        w.click("apply", cx);
        assert_eq!(label(cx), "W + A");
        w.press("cmd-z", cx);
        assert_eq!(label(cx), "E");
        w.press("cmd-shift-z", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.resolve(ur, 1), Some((1, &Action::CombineDirections)));
        assert_eq!(s.display(ur, 0), "E");
        assert_eq!(s.inherited_label(ur), "E");
        w.click(("detail", ur), cx);
        w.input("hériter", cx);
        w.click("kind-rotate-ccw", cx);
        w.click("apply", cx);
        assert_eq!(label(cx), "E");
        w.press("cmd-z", cx);
        w.click("activity", cx);
        w.click(("detail", ur), cx);
        assert_eq!(view.read(cx).session.trace.as_ref().unwrap()[3], "W + A");
        assert!(!view.read(cx).session.native_dirty());
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn tartarus_dial_previews_rotation_and_thresholds_without_routing(cx: &mut TestAppContext) {
    use super::editor::Op;
    use gpui_kit::point;
    use neuron_io::config::StickTuning;

    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, reading(&["1532:02eb"]));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("tune-stick", cx);
        let dial = w.find("stick-dial").bounds();
        let radius = dial.size.width / 2.;
        let at = |x: f32, y: f32| point(radius * (1. + x), radius * (1. - y));
        assert!(w.find("confirm-op").bounds().bottom() <= w.viewport_size().height - px(20.));
        w.hover("stick-dial", cx);
        assert_eq!(w.find("stick-result").label(), Some("Zone morte"));
        w.click_at("stick-dial", at(0., 0.27), cx);
        assert_eq!(w.find("stick-result").label(), Some("Zone morte"));
        w.click_at("stick-dial", at(0., 0.35), cx);
        assert_eq!(w.find("stick-result").label(), Some("Haut"));
        // Movement that has crossed the activation threshold stays engaged until 25%.
        w.click_at("stick-dial", at(0., 0.27), cx);
        assert_eq!(w.find("stick-result").label(), Some("Haut"));
        w.click_at("stick-dial", at(0., 0.22), cx);
        assert_eq!(w.find("stick-result").label(), Some("Zone morte"));
        w.click_at("stick-dial", at(0.5, 0.5), cx);
        assert_eq!(w.find("stick-result").label(), Some("Haut droite"));
        assert_eq!(w.find(("stick-sector-preview", 1usize)).selected(), Some(true));
        w.press("left", cx);
        assert!(w.try_find(("stick-sector-preview", 4usize)).is_none());
        assert!(matches!(w.find("stick-result").label(), Some("Haut" | "Droite")));
        w.press("down", cx);
        w.click_at("stick-dial", at(0., 0.5), cx);
        for expected in ["Gauche", "Droite", "Bas", "Haut"] {
            w.press("right", cx);
            assert_eq!(w.find("stick-result").label(), Some(expected));
            let top = w.find(("stick-sector-preview", 1usize));
            assert_eq!(top.label(), Some(expected));
            assert_eq!(top.selected(), Some(true));
        }
        w.press("down", cx);
        w.click_at("stick-dial", at(0., 0.32), cx);
        w.press("right", cx);
        assert_eq!(w.find("stick-result").label(), Some("Zone morte"));
        w.hover("reset-stick", cx);
        assert!(w.try_find("stick-result").is_none());
        w.click("reset-stick", cx);
        assert!(w.find(("stick-sector-preview", 7usize)).visible());
        w.click_at("stick-dial", at(0., 0.32), cx);
        assert_eq!(w.find("stick-result").label(), Some("Haut"));
        w.click_at("stick-dial", at(0.9, 0.9), cx);
        assert!(w.try_find("stick-result").is_none());
        let Some(Op::Stick(draft)) = &view.read(cx).modal else { panic!() };
        assert!(!draft.can_save(&view.read(cx).session));
        w.press("escape", cx);
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
        assert_eq!(view.read(cx).session.unit().stick_tuning, StickTuning::default());
    });
}

#[gpui_kit::test]
fn tartarus_dial_combines_the_rotated_keymap_with_only_the_requested_turn(cx: &mut TestAppContext) {
    use neuron_devices::razer::tartarus::Orientation;
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&["1532:02eb"]);
            inv.devices[0].keymaps.as_mut().unwrap().stick.orientation = Some(Orientation::Rotated);
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("tune-stick", cx);
        for (i, label) in [(2, "Gauche"), (0, "Haut"), (6, "Droite"), (4, "Bas")] {
            assert_eq!(w.find(("stick-sector-preview", i as usize)).label(), Some(label));
        }
        let r = w.find("stick-dial").bounds().size.width / 2.;
        w.click_at("stick-dial", gpui_kit::point(r, r / 2.), cx);
        assert_eq!(w.find("stick-result").label(), Some("Gauche"));
        w.press("down", cx);
        for expected in ["Bas", "Haut", "Droite", "Gauche"] {
            w.press("right", cx);
            assert_eq!(w.find("stick-result").label(), Some(expected));
        }
        w.press("escape", cx);
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn tartarus_directional_keymaps_keep_local_controls_with_an_analog_gamepad_preference(cx: &mut TestAppContext) {
    use neuron_devices::razer::tartarus::StickMode;
    use neuron_io::config::StickRoute;
    with_studio(cx, 1060., 680., |view, w, cx| {
        for mode in [StickMode::FourWay, StickMode::EightWay] {
            view.update(cx, |studio, cx| {
                studio.prepare_live();
                let mut inv = reading(&["1532:02eb"]);
                inv.devices[0].keymaps.as_mut().unwrap().stick.mode = Some(mode);
                studio.live.as_mut().unwrap().update(&mut studio.session, inv);
                let slot = studio.session.slot;
                studio.session.units[slot].stick_tuning.route = StickRoute::Gamepad;
                cx.notify();
            });
            w.render_frame(cx);
            w.click("tune-stick", cx);
            assert_eq!(view.read(cx).session.stick_cardinal_only(), mode == StickMode::FourWay);
            assert_eq!(w.find(("stick-route", 0usize)).selected(), Some(true));
            assert!(w.try_find("stick-dial").is_none());
            assert!(w.try_find("stick-more").is_none());
            assert!(w.try_find(("stick-mode", 0usize)).is_none());
            w.press("right", cx);
            assert_eq!(w.find(("stick-route", 1usize)).selected(), Some(true));
            assert!(w.try_find(("stick-turn", 0usize)).is_none());
            w.click(("stick-route", 2usize), cx);
            w.press("down", cx);
            w.press("right", cx);
            assert_eq!(w.find(("stick-turn", 1usize)).selected(), Some(true));
            let Some(super::editor::Op::Stick(draft)) = &view.read(cx).modal else { panic!() };
            assert_eq!(draft.tuning.route, StickRoute::Gamepad);
            assert_eq!(draft.tuning.dpad_route, StickRoute::Both);
            w.click("reset-stick", cx);
            let Some(super::editor::Op::Stick(draft)) = &view.read(cx).modal else { panic!() };
            assert_eq!(draft.tuning.route, StickRoute::Gamepad);
            assert_eq!(draft.tuning.dpad_route, StickRoute::Neuron);
            w.press("escape", cx);
        }
    });
}

#[gpui_kit::test]
fn tartarus_stick_tuning_is_local_to_the_active_slot(cx: &mut TestAppContext) {
    use super::editor::Op;
    use neuron_io::config::{Config, Settings, StickRoute, StickTuning, StickTurn};
    let dir = std::env::temp_dir().join(format!(
        "neuron-stick-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let config = Config::new(dir.clone());
    config.save_settings(&Settings { paused: true, ..Default::default() }).unwrap();
    let (events, _rx) = async_channel::unbounded();
    let app = super::background::engine(dir.clone(), events, Default::default(), Default::default());
    let (window, view) = mount(cx, 1060., 680.);
    let scan = |slot: u8| {
        let mut inv = reading(&["1532:02eb"]);
        inv.devices[0].location = Some(42);
        inv.devices[0].onboard.as_mut().unwrap().active = slot;
        inv.stick_tuning = app.reader().cached().stick_tuning;
        inv
    };
    let expected = StickTuning {
        route: StickRoute::Both,
        cardinal_only: true,
        turn: StickTurn::Left,
        deadzone: 25,
        ..Default::default()
    };
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let live = studio.live.as_mut().unwrap();
            live.reader = Some(app.reader());
            live.update(&mut studio.session, scan(1));
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.find("tune-stick").visible());
        w.click("tune-stick", cx);
        w.click(("stick-turn", 2usize), cx);
        w.press("escape", cx);
        assert!(config.load_settings().stick_tuning.is_empty());
        w.click("keymaps", cx);
        w.click("observe-stick", cx);
        assert!(w.find("stick-unavailable").visible());
        assert!(app.routing.paused() && !app.routing.running());
        w.click("back-keymaps", cx);
        w.click("keymap-tune-stick", cx);
        w.click(("stick-route", 1usize), cx);
        assert!(w.try_find("stick-dial").is_none());
        assert_eq!(w.find(("stick-route", 1usize)).selected(), Some(true));
        w.press("right", cx);
        assert_eq!(w.find(("stick-route", 2usize)).selected(), Some(true));
        assert!(w.find("stick-dial").visible());
        w.click(("stick-mode", 0usize), cx);
        w.press("left", cx);
        w.press("down", cx);
        w.press("right", cx);
        w.press("down", cx);
        w.press("left", cx);
        let Some(Op::Stick(draft)) = &view.read(cx).modal else { panic!() };
        assert_eq!(draft.tuning, expected);
        assert!(w.find("confirm-op").visible());
        assert!(config.load_settings().stick_tuning.is_empty());
        w.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    // An older editor cannot overwrite a route changed by a binding.
    assert!(app.routing.set_stick_tuning("1532:02eb", 1, StickTuning::default(), StickTuning::default()).is_err());
    assert_eq!(config.load_settings().stick_tuning["1532:02eb"], [(1, expected)].into());
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |studio, cx| {
            let live = studio.live.as_mut().unwrap();
            assert!(live.test_command.is_none());
            let s = &mut studio.session;
            let mut unknown = scan(1);
            unknown.devices[0].id = "razer:UNKNOWN".into();
            unknown.devices[0].serial = None;
            unknown.stick_tuning.insert("razer:UNKNOWN".into(), [(1, expected)].into());
            live.update(s, unknown);
            assert!(!s.units[0].identified);
            assert_eq!(s.units[0].stick_tuning, StickTuning::default());
            live.update(s, scan(4));
            assert_eq!(s.unit().stick_tuning, StickTuning::default());
            live.update(s, scan(1));
            assert_eq!(s.unit().stick_tuning, expected);
            assert!(!s.native_dirty());
            cx.notify();
        });
        w.render_frame(cx);
        w.click("tune-stick", cx);
        w.click("reset-stick", cx);
        w.click("confirm-op", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(config.load_settings().stick_tuning.is_empty());
    assert!(app.routing.paused() && !app.routing.running());
    assert!(app.routing.set_stick_tuning("1532:02eb@1234", 1, StickTuning::default(), expected).is_err());
    assert!(app.routing.set_stick_tuning("1532:02eb", 0, StickTuning::default(), expected).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui_kit::test]
fn tartarus_directions_share_one_local_revision_and_leave_the_keypad_alone(cx: &mut TestAppContext) {
    use super::{Binding, Key, editor::Op, snapshots::identify_pad};
    use neuron_devices::razer::tartarus::{StickMode, StickSettings};

    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&["1532:02eb"]);
            identify_pad(&mut inv.devices[0]);
            let maps = inv.devices[0].keymaps.as_mut().unwrap();
            maps.stick = StickSettings { mode: Some(StickMode::EightWay), ..Default::default() };
            maps.click = Some(Key(0x42));
            inv.profiles[0].1.layers.push(neuron_core::Layer::new("other", "Other"));
            inv.originals = inv.profiles.iter().cloned().collect();
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("native", cx);
        let before = view.read(cx).session.profile().clone();
        w.click("keymaps", cx);
        w.click(("direction", 1usize), cx);
        w.click(("direction-position", 31usize), cx);
        w.press("escape", cx);
        assert_eq!(view.read(cx).session.profile(), &before);
        w.click("keymaps", cx);
        w.click(("direction", 0usize), cx);
        assert!(matches!(view.read(cx).modal, Some(Op::Directions(_))));
        for n in 0..8 {
            w.click(("direction", n), cx);
            w.click(("direction-position", 30usize + n), cx);
        }
        w.press("cmd-q", cx);
        assert!(matches!(view.read(cx).modal, Some(Op::Quit(Some(_)))));
        w.press("escape", cx);
        assert!(matches!(view.read(cx).modal, Some(Op::Directions(_))));
        assert!(w.find("apply-directions").bounds().bottom() <= w.viewport_size().height - px(14.));
        assert_eq!(view.read(cx).session.profile(), &before);
        w.click("apply-directions", cx);
        let s = &view.read(cx).session;
        assert!(!s.native && !s.native_dirty());
        let keys = &s.profile().layers[0].devices[&s.unit().id];
        for (n, id) in
            ["up", "up_right", "right", "down_right", "down", "down_left", "left", "up_left"].into_iter().enumerate()
        {
            assert_eq!(keys[&format!("stick:{id}").as_str().into()], Binding::keys(&[Key(30 + n as u16)]));
        }
        assert_eq!(s.keymaps().unwrap().click, Some(Key(0x42)));
        let after = s.profile().clone();
        w.press("cmd-z", cx);
        assert_eq!(&before, view.read(cx).session.profile());
        w.press("cmd-shift-z", cx);
        assert_eq!(&after, view.read(cx).session.profile());
        w.click("keymaps", cx);
        w.click(("direction", 1usize), cx);
        w.click("direction-reset", cx);
        w.click("apply-directions", cx);
        let label = |cx: &App| {
            let s = &view.read(cx).session;
            let ur = s.controls().iter().position(|c| c.id.0 == "stick_up_right").unwrap();
            s.visible_label(ur)
        };
        assert_eq!(label(cx), "1 + 3");
        // Keep a dedicated base action so Combine and Inherit have different results.
        w.press("cmd-z", cx);
        assert_eq!(label(cx), "2");
        view.update(cx, |studio, cx| {
            studio.change_layer(1);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("keymaps", cx);
        w.click(("direction", 1usize), cx);
        w.click("direction-combine", cx);
        w.click(("direction", 2usize), cx);
        assert!(w.try_find("direction-combine").is_none());
        w.click(("direction-position", 35usize), cx);
        w.click("apply-directions", cx);
        assert_eq!(label(cx), "1 + 6");
        let s = &view.read(cx).session;
        assert_eq!(s.profile().layers[1].devices[&s.unit().id][&"stick:up_right".into()], Binding::CombineDirections);
        w.press("cmd-z", cx);
        assert_eq!(label(cx), "2");
        w.click("keymaps", cx);
        w.click(("direction", 1usize), cx);
        w.click("direction-off", cx);
        w.click("apply-directions", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.profile().layers[1].devices[&s.unit().id][&"stick:up_right".into()], Binding::Disabled);
        w.click("keymaps", cx);
        w.click(("direction", 1usize), cx);
        w.click("direction-reset", cx);
        w.click("apply-directions", cx);
        assert_eq!(label(cx), "2");
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn tartarus_directions_cancel_if_the_target_changes(cx: &mut TestAppContext) {
    use super::snapshots::identify_pad;
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&["1532:02eb"]);
            identify_pad(&mut inv.devices[0]);
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("keymaps", cx);
        w.click("edit-directions", cx);
        w.click(("direction-position", 5usize), cx);
        let before = view.read(cx).session.profile().clone();
        view.update(cx, |studio, cx| {
            studio.session.units[0].id = "razer:OTHER".into();
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.try_find("apply-directions").is_none());
        assert_eq!(view.read(cx).session.profile(), &before);
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn tartarus_center_key_requires_a_verified_original_and_explicit_confirmation(cx: &mut TestAppContext) {
    use super::{Key, editor::Op, snapshots::identify_pad};
    use neuron_devices::razer::tartarus::{StickAction, StickMode, StickSettings};
    use neuron_runtime::HardwareCommand;

    with_studio(cx, 1060., 680., |view, w, cx| {
        let scan = |click| {
            let mut inv = reading(&["1532:02eb"]);
            identify_pad(&mut inv.devices[0]);
            let maps = inv.devices[0].keymaps.as_mut().unwrap();
            maps.active = 1;
            maps.stick = StickSettings { mode: Some(StickMode::EightWay), ..Default::default() };
            maps.click = click;
            inv
        };
        let f9 = Key(0x42);
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, scan(None));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("native", cx);
        w.click("keymaps", cx);
        w.click("center-key", cx);
        assert!(matches!(view.read(cx).modal, Some(Op::TartarusKeymaps)));
        for stale in [true, false] {
            view.update(cx, |studio, cx| {
                studio.live.as_mut().unwrap().update(&mut studio.session, scan(Some(f9)));
                cx.notify();
            });
            w.render_frame(cx);
            let s = &view.read(cx).session;
            let center = s.controls().iter().position(|c| c.id.0 == "stick_click").unwrap();
            assert_eq!(s.visible_label(center), "F9");
            w.click("center-key", cx);
            assert!(w.find("back-keymaps").bounds().bottom() <= w.viewport_size().height - px(20.));
            w.click(("center-position", 0x42usize), cx);
            assert!(matches!(view.read(cx).modal, Some(Op::CenterKey)));
            w.click(("center-position", 5usize), cx);
            assert!(matches!(view.read(cx).modal, Some(Op::EditStick(_))));
            w.press("enter", cx);
            assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
            assert!(w.find("confirm-op").bounds().bottom() <= w.viewport_size().height - px(20.));
            if stale {
                view.update(cx, |studio, cx| {
                    studio.live.as_mut().unwrap().update(&mut studio.session, scan(Some(Key::A)));
                    cx.notify();
                });
            }
            w.click("confirm-op", cx);
            let studio = view.read(cx);
            let cmd = &studio.live.as_ref().unwrap().test_command;
            if stale {
                assert!(cmd.is_none());
                w.click("cancel-op", cx);
            } else {
                let Some(HardwareCommand::SetStick(change)) = cmd else { panic!() };
                assert_eq!(change.edit, StickAction::Click { from: f9, to: Key(5) });
                assert_eq!((change.profile, change.keymap), (1, 1));
            }
        }
    });
}

#[gpui_kit::test]
fn tartarus_selectors_preview_then_confirm_only_the_displayed_change(cx: &mut TestAppContext) {
    use super::{editor::Op, snapshots::identify_pad};
    use neuron_devices::razer::tartarus::{StickAction, StickMode};
    use neuron_runtime::HardwareCommand;

    with_studio(cx, 1060., 680., |view, w, cx| {
        let scan = || {
            let mut inv = reading(&["1532:02eb"]);
            identify_pad(&mut inv.devices[0]);
            inv
        };
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, scan());
            cx.notify();
        });
        w.render_frame(cx);
        w.click("native", cx);
        w.click("keymaps", cx);
        w.click(("keymap", 2usize), cx);
        w.click("mode-analog", cx);
        assert!(w.try_find("confirm-op").is_none());
        w.click(("keymap", 8usize), cx);
        w.press("enter", cx);
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
        assert!(w.find("confirm-op").bounds().bottom() <= w.viewport_size().height - px(20.));
        w.click(("keymap", 2usize), cx);
        assert!(w.try_find("confirm-op").is_none());
        w.click("mode-four", cx);
        w.click("mode-eight", cx);
        w.click("cancel-op", cx);
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
        w.click(("keymap", 3usize), cx);
        view.update(cx, |studio, cx| {
            let mut inv = scan();
            inv.devices[0].keymaps.as_mut().unwrap().names.retain(|(n, _)| *n != 3);
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.click("confirm-op", cx);
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
        w.click("cancel-op", cx);
        for action in [
            StickAction::Keymap(8),
            StickAction::Mode(StickMode::FourWay),
            StickAction::Mode(StickMode::EightWay),
            StickAction::Mode(StickMode::Analog),
        ] {
            match action {
                StickAction::Keymap(n) => w.click(("keymap", usize::from(n)), cx),
                StickAction::Mode(StickMode::FourWay) => w.click("mode-four", cx),
                StickAction::Mode(StickMode::EightWay) => w.click("mode-eight", cx),
                StickAction::Mode(StickMode::Analog) => w.click("mode-analog", cx),
                _ => unreachable!(),
            }
            assert!(matches!(view.read(cx).modal, Some(Op::EditStick(_))));
            assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
            assert!(w.find("confirm-op").bounds().bottom() <= w.viewport_size().height - px(20.));
            w.click("confirm-op", cx);
            view.update(cx, |studio, cx| {
                let Some(HardwareCommand::SetStick(change)) = studio.live.as_mut().unwrap().test_command.take() else {
                    panic!()
                };
                assert_eq!(change.edit, action);
                let before = studio.session.keymaps().unwrap();
                assert_eq!((change.profile, change.keymap, change.before), (1, before.active, before.stick));
                let mut inv = scan();
                let maps = inv.devices[0].keymaps.as_mut().unwrap();
                maps.active = 8;
                if matches!(action, StickAction::Mode(StickMode::FourWay | StickMode::EightWay)) {
                    maps.stick = change.after();
                }
                let id = studio.session.unit().id.clone();
                studio.complete_command(id, HardwareCommand::SetStick(change), Ok(None), inv, cx);
                assert!(matches!(studio.modal, Some(Op::TartarusKeymaps)));
                assert_eq!(studio.session.keymaps().unwrap().active, 8);
            });
            w.render_frame(cx);
        }
        assert!(w.find("stick-guide").visible());
    });
}

#[gpui_kit::test]
fn tartarus_analog_edit_requires_a_click_and_the_original_target(cx: &mut TestAppContext) {
    use super::{editor::Op, snapshots::identify_pad};
    use neuron_devices::razer::tartarus::{Orientation, StickAction, StickSide};
    use neuron_runtime::HardwareCommand;

    with_studio(cx, 1060., 680., |view, w, cx| {
        let scan = || {
            let mut inv = reading(&["1532:02eb"]);
            identify_pad(&mut inv.devices[0]);
            inv
        };
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, scan());
            cx.notify();
        });
        w.render_frame(cx);
        w.click("native", cx);
        w.click("keymaps", cx);
        let guide = w.find("stick-guide").bounds();
        w.click("stick-right", cx);
        w.click("stick-default", cx);
        assert!(matches!(view.read(cx).modal, Some(Op::TartarusKeymaps)));
        assert!(w.try_find("confirm-op").is_none());
        w.click("stick-rotated", cx);
        assert!(matches!(view.read(cx).modal, Some(Op::EditStick(_))));
        assert_eq!(w.find("stick-guide").bounds(), guide);
        assert!(w.find("confirm-op").bounds().bottom() <= w.viewport_size().height - px(20.));
        w.click("stick-default", cx);
        assert!(matches!(view.read(cx).modal, Some(Op::TartarusKeymaps)));
        w.click("stick-left", cx);
        w.click("cancel-op", cx);
        assert!(matches!(view.read(cx).modal, Some(Op::TartarusKeymaps)));
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
        w.click("stick-left", cx);
        w.press("enter", cx);
        assert!(matches!(view.read(cx).modal, Some(Op::EditStick(_))));
        w.press("escape", cx);
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
        for mutate in 0..3 {
            w.click("keymaps", cx);
            w.click("stick-rotated", cx);
            view.update(cx, |studio, cx| {
                let mut inv = scan();
                let pad = &mut inv.devices[0];
                match mutate {
                    0 => pad.location = Some(43),
                    1 => pad.keymaps.as_mut().unwrap().active = 3,
                    _ => pad.keymaps.as_mut().unwrap().stick.side = Some(StickSide::Left),
                }
                studio.live.as_mut().unwrap().update(&mut studio.session, inv);
                cx.notify();
            });
            w.click("confirm-op", cx);
            assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
            w.press("escape", cx);
            view.update(cx, |studio, cx| {
                studio.live.as_mut().unwrap().update(&mut studio.session, scan());
                cx.notify();
            });
            w.render_frame(cx);
        }
        for (button, edit) in [
            ("stick-left", StickAction::Side(StickSide::Left)),
            ("stick-rotated", StickAction::Orientation(Orientation::Rotated)),
        ] {
            w.click("keymaps", cx);
            w.click(button, cx);
            w.click("confirm-op", cx);
            view.update(cx, |studio, cx| {
                let Some(HardwareCommand::SetStick(change)) = studio.live.as_mut().unwrap().test_command.take() else {
                    panic!()
                };
                assert_eq!((change.profile, change.keymap, change.edit), (1, 2, edit));
                assert_eq!(studio.session.keymaps().unwrap().stick, change.before);
                assert!(!studio.session.native_dirty());
                let mut inv = scan();
                inv.devices[0].keymaps.as_mut().unwrap().stick = change.after();
                let id = studio.session.unit().id.clone();
                studio.complete_command(id, HardwareCommand::SetStick(change), Ok(None), inv, cx);
                assert!(matches!(studio.modal, Some(Op::TartarusKeymaps)));
                assert_eq!(studio.session.keymaps().unwrap().stick, change.after());
            });
            w.render_frame(cx);
            w.click(button, cx);
            assert!(w.try_find("confirm-op").is_none());
            w.press("escape", cx);
        }
        for missing in 0..3 {
            view.update(cx, |studio, cx| {
                let mut inv = scan();
                let stick = &mut inv.devices[0].keymaps.as_mut().unwrap().stick;
                match missing {
                    0 => stick.mode = None,
                    1 => stick.side = None,
                    _ => stick.orientation = None,
                }
                studio.live.as_mut().unwrap().update(&mut studio.session, inv);
                cx.notify();
            });
            w.render_frame(cx);
            w.click("keymaps", cx);
            assert!(w.find("stick-incomplete").visible());
            assert!(w.find("refresh-keymaps").visible());
            assert!(w.try_find("stick-left").is_none());
            assert!(w.try_find("stick-rotated").is_none());
            w.press("escape", cx);
        }
    });
}

#[gpui_kit::test]
fn native_review_blocks_a_defy_conflict_and_drops_only_that_edit_with_undo(cx: &mut TestAppContext) {
    use super::{editor::Op, native::Value};
    use neuron_core::Key;
    use neuron_devices::defy::KeymapKey;
    use neuron_runtime::HardwareCommand;

    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let live = studio.live.as_mut().unwrap();
            let s = &mut studio.session;
            live.update(s, reading(&["35ef:0012"]));
            s.native = true;
            for layer in [0, 1] {
                s.preview_layer(layer);
                s.stage(Value::Key(KeymapKey::Keys { keys: vec![Key::F17] }));
            }
            let mut inv = reading(&["35ef:0012"]);
            for ((layer, pos), _, _) in s.draft().unwrap().changes() {
                inv.devices[0].layer_codes[layer][pos] = if layer == 0 { Key::F18 } else { Key::F17 }.usage();
            }
            live.update(s, inv);
            assert!(s.native_save().is_none());
            cx.notify();
        });
        w.render_frame(cx);
        w.click("save-native", cx);
        assert!(w.find(("native-conflict", 0usize)).visible());
        assert!(w.try_find(("native-conflict", 1usize)).is_none());
        for i in [0usize, 1] {
            let name = w.find(("remove-native-change", i));
            assert!(name.label().unwrap().contains(&format!("Couche {} · Touche", i + 1)));
        }
        w.press("enter", cx);
        w.click("confirm-op", cx);
        assert!(matches!(view.read(cx).modal, Some(Op::SaveNative(_))));
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
        w.click(("remove-native-change", 0usize), cx);
        assert_eq!(view.read(cx).session.native_count(), 1);
        w.press("escape", cx);
        w.press("cmd-z", cx);
        assert_eq!(view.read(cx).session.native_count(), 2);
        w.press("cmd-s", cx);
        w.click(("remove-native-change", 0usize), cx);
        w.press("enter", cx);
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
        w.click("confirm-op", cx);
        let Some(HardwareCommand::Keys(keys)) = &view.read(cx).live.as_ref().unwrap().test_command else { panic!() };
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].layer, 2);
    });
}

#[gpui_kit::test]
fn native_review_distinguishes_navigation_and_tracks_through_a_conflict(cx: &mut TestAppContext) {
    use super::{Library, native::Value};
    use neuron_core::MediaKey;
    use neuron_devices::razer::mapping::Action;
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let s = &mut studio.session;
            studio.live.as_mut().unwrap().update(s, reading(&["razer:A1111"]));
            s.native = true;
            s.select(s.controls().iter().position(|c| c.position == 4).unwrap());
            s.stage(Value::Button(Action::Media { media: MediaKey::PreviousTrack }));
            assert_eq!(s.native_label(s.selected), "Précédent");
            assert_eq!(Library::Keys.results(s, "piste precedente"), [s.selected]);
            assert!(s.native_save().is_some());
            cx.notify();
        });
        w.render_frame(cx);
        w.click("native-drafts", cx);
        w.click(("native-draft", 0usize), cx);
        let change = ("native-change", 0usize);
        let expected = "Précédent → Piste précédente";
        assert!(w.find(change).label().unwrap().ends_with(expected));
        w.press("escape", cx);
        w.press("escape", cx);
        w.click("save-native", cx);
        assert!(w.find(change).label().unwrap().ends_with(expected));
        view.update(cx, |studio, cx| {
            let mut inv = reading(&["razer:A1111"]);
            let buttons = &mut inv.devices[0].onboard.as_mut().unwrap().buttons;
            buttons.iter_mut().find(|b| b.button == 4).unwrap().normal = Action::Media { media: MediaKey::NextTrack };
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            assert!(studio.session.native_save().is_none());
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(w.find(("native-conflict", 0usize)).label().unwrap(), "Dernière lecture · Piste suivante");
        w.click("confirm-op", cx);
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn native_review_distinguishes_defy_modifier_side_and_chord(cx: &mut TestAppContext) {
    use super::{Library, native::Value};
    use neuron_core::Key;
    use neuron_devices::defy::KeymapKey;
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&["35ef:0012"]);
            inv.devices[0].layer_codes[0][0] = Key::from_name("right_shift").unwrap().usage();
            let s = &mut studio.session;
            studio.live.as_mut().unwrap().update(s, inv);
            s.native = true;
            s.preview_layer(0);
            s.select(s.controls().iter().position(|c| c.position == 0).unwrap());
            assert!(Library::Keys.results(s, "maj droite").contains(&s.selected));
            assert!(!Library::Keys.results(s, "d").contains(&s.selected));
            assert!(!Library::KeyLayers(0).results(s, "d").contains(&0));
            assert!(Library::KeyLayers(0).results(s, "maj droite").contains(&0));
            let original = s.native_label(s.selected);
            s.stage(Value::Key(KeymapKey::Keys { keys: vec![Key::LEFT_SHIFT, Key::D] }));
            assert_eq!(s.native_label(s.selected), original);
            assert_eq!(s.defy_assignment(0, 0), ("⇧ + D".into(), true));
            assert!(Library::Keys.results(s, "d").contains(&s.selected));
            assert_eq!(Library::KeyLayers(0).results(s, "brouillon d"), [0]);
            studio.list = true;
            cx.notify();
        });
        w.render_frame(cx);
        let selected = view.read(cx).session.selected;
        assert_eq!(w.find(("input", selected)).label().unwrap(), "Touche 1 · ⇧ + D");
        w.click("save-native", cx);
        assert!(w.find(("native-change", 0usize)).label().unwrap().ends_with("Maj droite → ⇧ + D"));
        w.click(("remove-native-change", 0usize), cx);
        assert_eq!(view.read(cx).session.defy_assignment(0, 0), ("Maj droite".into(), false));
        w.press("cmd-z", cx);
        assert_eq!(view.read(cx).session.defy_assignment(0, 0), ("⇧ + D".into(), true));
    });
}

#[gpui_kit::test]
fn native_review_rechecks_mouse_assignments_and_accepts_retries(cx: &mut TestAppContext) {
    use super::native::Value;
    use neuron_devices::razer::mapping::Action;
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let s = &mut studio.session;
            studio.live.as_mut().unwrap().update(s, reading(&["razer:A1111"]));
            s.native = true;
            s.stage(Value::Button(Action::Disabled));
            assert!(s.native_save().is_some());
            cx.notify();
        });
        w.render_frame(cx);
        w.click("save-native", cx);
        for action in [Some(Action::Hypershift), None, Some(Action::Disabled)] {
            view.update(cx, |studio, cx| {
                let s = &mut studio.session;
                let ((_, pos), _, _) = s.draft().unwrap().changes().next().unwrap();
                let mut inv = reading(&["razer:A1111"]);
                let buttons = &mut inv.devices[0].onboard.as_mut().unwrap().buttons;
                if let Some(value) = action.clone() {
                    buttons.iter_mut().find(|b| b.button as usize == pos).unwrap().normal = value;
                } else {
                    buttons.retain(|b| b.button as usize != pos);
                }
                studio.live.as_mut().unwrap().update(s, inv);
                cx.notify();
            });
            w.render_frame(cx);
            let retry = action == Some(Action::Disabled);
            assert_eq!(w.try_find(("native-conflict", 0usize)).is_none(), retry);
            assert_eq!(view.read(cx).session.native_save().is_some(), retry);
        }
        w.click(("remove-native-change", 0usize), cx);
        assert!(view.read(cx).modal.is_none());
        assert!(!view.read(cx).session.native_dirty());
        w.press("cmd-z", cx);
        assert_eq!(view.read(cx).session.native_count(), 1);
    });
}

#[gpui_kit::test]
fn native_review_requires_the_original_connection_and_exact_edits(cx: &mut TestAppContext) {
    use super::native::Value;
    use neuron_devices::razer::mapping::Action;
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let s = &mut studio.session;
            studio.live.as_mut().unwrap().update(s, reading(&["razer:A1111"]));
            s.native = true;
            s.stage(Value::Button(Action::Disabled));
            cx.notify();
        });
        w.render_frame(cx);
        for reconnect in [true, false] {
            w.click("save-native", cx);
            view.update(cx, |studio, cx| {
                let s = &mut studio.session;
                if reconnect {
                    s.units[s.slot].reading.as_mut().unwrap().address = "1532:00ab@42".into();
                } else {
                    s.stage(Value::Button(Action::Hypershift));
                }
                assert!(s.native_save().is_some());
                cx.notify();
            });
            w.render_frame(cx);
            w.press("enter", cx);
            assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
            assert!(w.try_find(("remove-native-change", 0usize)).is_none());
            w.press("escape", cx);
        }
    });
}

#[gpui_kit::test]
fn native_review_never_follows_the_tartarus_to_another_ready_draft(cx: &mut TestAppContext) {
    use super::{editor::Op, native::Value};
    use neuron_devices::razer::mapping::Action;
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let s = &mut studio.session;
            for number in [8, 1] {
                let mut inv = reading(&["1532:02eb"]);
                inv.devices[0].keymaps.as_mut().unwrap().active = number;
                studio.live.as_mut().unwrap().update(s, inv);
                s.native = true;
                s.select(s.controls().iter().position(|c| c.id.0 == "key_2").unwrap());
                s.stage(Value::Button(Action::Disabled));
            }
            cx.notify();
        });
        w.render_frame(cx);
        w.click("save-native", cx);
        view.update(cx, |studio, cx| {
            let mut inv = reading(&["1532:02eb"]);
            inv.devices[0].keymaps.as_mut().unwrap().active = 8;
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            assert!(studio.session.native_save().is_some());
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.try_find(("remove-native-change", 0usize)).is_none());
        w.press("enter", cx);
        w.click("confirm-op", cx);
        assert!(matches!(view.read(cx).modal, Some(Op::SaveNative(_))));
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
        assert_eq!(view.read(cx).session.native_drafts().count(), 2);
    });
}

#[gpui_kit::test]
fn native_drafts_show_the_exact_defy_key_and_layer_without_losing_undo(cx: &mut TestAppContext) {
    use super::native::Value;
    use neuron_core::Key;
    use neuron_devices::defy::KeymapKey;
    with_studio(cx, 1060., 680., |view, w, cx| {
        let pos = view.update(cx, |studio, cx| {
            studio.prepare_live();
            let s = &mut studio.session;
            studio.live.as_mut().unwrap().update(s, reading(&["35ef:0012", "razer:A1111"]));
            s.native = true;
            s.stage(Value::Key(KeymapKey::Keys { keys: vec![Key::F17] }));
            s.preview_layer(1);
            s.select(s.controls().len() - 1);
            s.stage(Value::Key(KeymapKey::Keys { keys: vec![Key::F18] }));
            let pos = s.control().position;
            s.preview_layer(0);
            s.select(0);
            s.select_slot(1);
            s.native = false;
            cx.notify();
            pos
        });
        w.render_frame(cx);
        w.click("native-drafts", cx);
        w.click(("native-draft", 0usize), cx);
        w.click(("show-native-change", 1usize), cx);
        w.render_frame(cx);
        let studio = view.read(cx);
        let s = &studio.session;
        assert!(studio.modal.is_none() && studio.list && s.native);
        assert_eq!(s.unit().id.0, "35ef:0012");
        assert_eq!(s.active_layer(), 1);
        assert_eq!(s.control().position, pos);
        assert!(studio.control_selected(s.selected));
        assert!(w.find(("input", s.selected)).visible());
        assert_eq!(s.native_count(), 2);
        w.press("enter", cx);
        assert!(view.read(cx).popup.is_some());
        w.press("escape", cx);
        w.press("cmd-z", cx);
        assert_eq!(view.read(cx).session.native_count(), 1);
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn native_drafts_show_a_sparse_mouse_preview_on_the_original_unit(cx: &mut TestAppContext) {
    use super::{native::Value, razer::Load, snapshots::razer_buttons};
    use neuron_devices::razer::mapping::Action;
    with_studio(cx, 1060., 680., |view, w, cx| {
        let id = "razer:A1111";
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, reading(&[id, "razer:B2222"]));
            studio.select_native_profile(1, cx);
            let s = &mut studio.session;
            let Load::Pending(token) = s.native_profiles().unwrap().shown().state else { panic!() };
            s.finish_preview(&id.into(), 3, token, Ok(razer_buttons(3)));
            s.native = true;
            s.preview_layer(1);
            s.select(s.controls().iter().position(|c| c.id.0 == "dpi_cycle").unwrap());
            s.stage(Value::Button(Action::Disabled));
            s.preview_layer(0);
            s.select(0);
            studio.select_native_profile(0, cx);
            studio.session.select_slot(1);
            let live = studio.live.as_mut().unwrap();
            live.update(&mut studio.session, reading(&["razer:B2222"]));
            live.update(&mut studio.session, reading(&["razer:B2222", id]));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("native-drafts", cx);
        w.click(("native-draft", 0usize), cx);
        w.click(("show-native-change", 0usize), cx);
        view.update(cx, |studio, cx| {
            let s = &mut studio.session;
            assert_eq!(s.unit().id.0, id);
            assert_eq!(s.native_profiles().unwrap().active, 1);
            assert_eq!(s.native_number(), Some(3));
            assert!(s.controls().is_empty());
            let Load::Pending(token) = s.native_profiles().unwrap().shown().state else { panic!() };
            s.finish_preview(&id.into(), 3, token, Ok(razer_buttons(3)));
            cx.notify();
        });
        w.render_frame(cx);
        let studio = view.read(cx);
        let s = &studio.session;
        assert!(s.native && studio.control_selected(s.selected));
        assert_eq!(s.active_layer(), 1);
        assert_eq!(s.control().id.0, "dpi_cycle");
        assert_eq!(s.native_change(s.selected), Some(&Value::Button(Action::Disabled)));
        assert!(studio.live.as_ref().unwrap().test_command.is_none());
        w.click("save-native", cx);
        assert!(w.try_find(("show-native-change", 0usize)).is_none());
        assert!(w.find(("remove-native-change", 0usize)).visible());
    });
}

#[gpui_kit::test]
fn native_drafts_wait_for_inventory_changes_before_showing_a_key(cx: &mut TestAppContext) {
    use super::native::Value;
    use neuron_devices::razer::mapping::Action;
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let s = &mut studio.session;
            studio.live.as_mut().unwrap().update(s, reading(&["1532:02eb"]));
            s.native = true;
            s.select(s.controls().iter().position(|c| c.id.0 == "key_2").unwrap());
            s.stage(Value::Button(Action::Disabled));
            s.native = false;
            cx.notify();
        });
        w.render_frame(cx);
        w.click("native-drafts", cx);
        w.click(("native-draft", 0usize), cx);
        assert!(w.find(("show-native-change", 0usize)).visible());
        view.update(cx, |studio, cx| {
            studio.live.as_mut().unwrap().busy = true;
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.try_find(("show-native-change", 0usize)).is_none());
        view.update(cx, |studio, cx| {
            studio.live.as_mut().unwrap().busy = false;
            studio.inventory_changed(cx);
        });
        w.render_frame(cx);
        assert!(w.try_find(("show-native-change", 0usize)).is_none());
        assert!(w.find(("native-change", 0usize)).visible());
        assert!(!view.read(cx).session.native);
        assert_eq!(view.read(cx).session.native_count(), 1);
    });
}

#[gpui_kit::test]
fn native_drafts_discard_only_the_chosen_keymap_and_keep_the_active_history(cx: &mut TestAppContext) {
    use super::{editor::Op, native::Value};
    use neuron_devices::razer::mapping::Action;

    with_studio(cx, 1060., 680., |view, w, cx| {
        assert!(w.try_find("native-drafts").is_none());
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let s = &mut studio.session;
            for number in [8, 1] {
                let mut inv = reading(&["1532:02eb"]);
                inv.devices[0].keymaps.as_mut().unwrap().active = number;
                studio.live.as_mut().unwrap().update(s, inv);
                s.native = true;
                s.select(s.controls().iter().position(|c| c.id.0 == "key_2").unwrap());
                s.stage(Value::Button(Action::Disabled));
            }
            assert_eq!(s.native_drafts().count(), 2);
            s.select(s.controls().iter().position(|c| c.id.0 == "key_3").unwrap());
            cx.notify();
        });
        w.render_frame(cx);
        w.click("native-drafts", cx);
        w.click(("native-draft", 0usize), cx);
        w.click(("show-native-change", 0usize), cx);
        let s = &view.read(cx).session;
        assert_eq!(s.control().id.0, "key_2");
        assert_eq!(s.target().unwrap().2, Some(1));
        w.click("native-drafts", cx);
        w.click(("native-draft", 1usize), cx);
        assert!(matches!(&view.read(cx).modal, Some(Op::DiscardNative { target: (_, 1, Some(8)), .. })));
        assert!(w.find(("native-change", 0usize)).visible());
        assert!(w.try_find(("show-native-change", 0usize)).is_none());
        w.press("enter", cx);
        w.press("escape", cx);
        assert!(view.read(cx).modal == Some(Op::NativeDrafts));
        assert_eq!(view.read(cx).session.native_drafts().count(), 2);
        w.click(("native-draft", 1usize), cx);
        w.click("confirm-op", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.keymaps().unwrap().active, 1);
        assert_eq!(s.native_count(), 1);
        assert_eq!(s.native_drafts().count(), 1);
        assert!(w.try_find(("native-draft", 1usize)).is_none());
        w.press("escape", cx);
        w.press("cmd-z", cx);
        assert!(w.try_find("native-drafts").is_none());
        w.press("cmd-shift-z", cx);
        assert!(w.find("native-drafts").visible());
        assert_eq!(view.read(cx).session.native_count(), 1);
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn native_drafts_review_a_disconnected_defy_without_switching_or_scanning(cx: &mut TestAppContext) {
    use super::{editor::Op, native::Value};
    use neuron_core::Key;
    use neuron_devices::defy::KeymapKey;
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let live = studio.live.as_mut().unwrap();
            let s = &mut studio.session;
            live.update(s, reading(&["35ef:0012", "razer:A1111"]));
            s.native = true;
            for layer in [0, 1] {
                s.preview_layer(layer);
                s.stage(Value::Key(KeymapKey::Keys { keys: vec![Key::F17] }));
            }
            assert_eq!(s.native_count(), 2);
            s.select_slot(1);
            live.update(s, reading(&["razer:A1111"]));
            s.native = false;
            cx.notify();
        });
        w.render_frame(cx);
        w.click("native-drafts", cx);
        assert!(w.try_find(("native-draft", 1usize)).is_none());
        w.click(("native-draft", 0usize), cx);
        assert!(matches!(&view.read(cx).modal, Some(Op::DiscardNative { target: (_, 0, None), .. })));
        assert!(w.find(("native-change", 1usize)).visible());
        assert!(w.try_find(("show-native-change", 1usize)).is_none());
        w.click("cancel-op", cx);
        w.click(("native-draft", 0usize), cx);
        w.click("confirm-op", cx);
        let studio = view.read(cx);
        assert!(studio.modal.is_none());
        assert!(!studio.session.native_dirty() && !studio.session.native);
        assert_eq!(studio.session.unit().id.0, "razer:A1111");
        let live = studio.live.as_ref().unwrap();
        assert!(live.test_command.is_none() && live.next_read.is_none());
        assert!(w.try_find("native-drafts").is_none());
    });
}

#[gpui_kit::test]
fn native_drafts_discard_refocuses_the_remaining_offboard_binding(cx: &mut TestAppContext) {
    use neuron_core::{Action, Key, Layer, Signal};
    use neuron_devices::defy::KeymapKey;
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&["35ef:0012"]);
            inv.devices[0].layer_keys[1][0] = Some(Signal::Key(Key::F17));
            inv.devices[0].layer_codes[1][0] = Key::F17.usage();
            inv.profiles[0].1.layers =
                vec![Layer::new("base", "Base").bind("35ef:0012", "key:f17", Action::Disabled).bind(
                    "35ef:0012",
                    "key:f18",
                    Action::Disabled,
                )];
            inv.originals = inv.profiles.iter().cloned().collect();
            let s = &mut studio.session;
            studio.live.as_mut().unwrap().update(s, inv);
            s.native = true;
            s.select(0);
            s.stage(super::native::Value::Key(KeymapKey::Disabled));
            s.native = false;
            assert_eq!(s.offboard_keys(), [Key::F17, Key::F18]);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("offboard", cx);
        assert_eq!(view.read(cx).offboard_key(), Some(Key::F17));
        w.click("native-drafts", cx);
        w.click(("native-draft", 0usize), cx);
        w.click("confirm-op", cx);
        assert_eq!(view.read(cx).session.offboard_keys(), [Key::F18]);
        assert_eq!(view.read(cx).offboard_key(), Some(Key::F18));
        w.press("enter", cx);
        assert_eq!(view.read(cx).offboard_key(), Some(Key::F18));
    });
}

#[gpui_kit::test]
fn native_drafts_menu_confirmation_keeps_the_original_mouse_target(cx: &mut TestAppContext) {
    use super::{editor::Op, native::Value};
    use neuron_devices::razer::mapping::Action;
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let s = &mut studio.session;
            studio.live.as_mut().unwrap().update(s, reading(&["razer:A1111", "razer:B2222"]));
            s.native = true;
            for i in [1, 0] {
                s.select_slot(i);
                s.stage(Value::Button(Action::Disabled));
            }
            assert_eq!(s.native_drafts().count(), 2);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("manage-native", cx);
        w.click("op-undo-2", cx);
        assert!(matches!(&view.read(cx).modal, Some(Op::DiscardNative { from_list: false, .. })));
        view.update(cx, |studio, cx| {
            studio.session.select_slot(1);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("confirm-op", cx);
        let studio = view.read(cx);
        assert!(studio.modal.is_none());
        assert_eq!(studio.session.native_drafts().count(), 1);
        assert_eq!(studio.session.unit().id.0, "razer:B2222");
        assert_eq!(studio.session.native_count(), 1);
        let live = studio.live.as_ref().unwrap();
        assert!(live.test_command.is_none() && live.next_read.is_none());
    });
}

#[gpui_kit::test]
fn tartarus_keymaps_refresh_in_place_without_moving_a_draft(cx: &mut TestAppContext) {
    use super::{editor::Op, live::InventoryRead, native::Value};
    use neuron_devices::razer::mapping::Action;
    use neuron_runtime::HardwareCommand;

    with_studio(cx, 1060., 680., |view, w, cx| {
        let scan = |number| {
            let mut inv = reading(&["1532:02eb"]);
            inv.devices[0].keymaps.as_mut().unwrap().active = number;
            inv
        };
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, scan(8));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("native", cx);
        view.update(cx, |studio, cx| {
            let s = &mut studio.session;
            s.select(s.controls().iter().position(|c| c.id.0 == "key_2").unwrap());
            s.stage(Value::Button(Action::Disabled));
            assert_eq!(s.native_count(), 1);
            cx.notify();
        });
        w.click("keymaps", cx);
        w.click("refresh-keymaps", cx);
        assert!(w.try_find("refresh-keymaps").is_none());
        view.update(cx, |studio, cx| {
            assert!(matches!(studio.modal, Some(Op::ReadingKeymaps(_))));
            assert!(studio.live.as_ref().unwrap().busy);
            studio.finish_keymaps(Ok(scan(1)), cx);
            assert!(studio.modal == Some(Op::TartarusKeymaps));
            let s = &studio.session;
            assert_eq!(s.keymaps().unwrap().active, 1);
            assert!(s.native_dirty() && s.native_save().is_none());
        });
        w.render_frame(cx);
        w.press("cmd-r", cx);
        view.update(cx, |studio, cx| {
            assert!(matches!(studio.modal, Some(Op::ReadingKeymaps(_))));
            studio.finish_keymaps(Ok(scan(8)), cx);
            assert!(matches!(studio.session.native_save(), Some(HardwareCommand::Buttons { keymap: Some(8), .. })));
        });
        w.render_frame(cx);
        w.press("cmd-r", cx);
        w.press("escape", cx);
        view.update(cx, |studio, cx| {
            studio.finish_keymaps(Ok(scan(1)), cx);
            assert!(studio.modal.is_none());
            assert_eq!(studio.session.native_count(), 1);
            let live = studio.live.as_ref().unwrap();
            assert!(!live.busy && live.next_read == Some(InventoryRead::Cached));
            assert!(live.test_command.is_none());
            assert_eq!(live.test_scans, 0);
        });
    });
}

#[gpui_kit::test]
fn tartarus_keymaps_refresh_handles_busy_stale_and_failed_reads(cx: &mut TestAppContext) {
    use super::{editor::Op, live::InventoryRead};
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let live = studio.live.as_mut().unwrap();
            live.update(&mut studio.session, reading(&["1532:02eb"]));
            live.busy = true;
            cx.notify();
        });
        w.render_frame(cx);
        w.click("keymaps", cx);
        assert!(w.try_find("refresh-keymaps").is_none());
        w.press("cmd-r", cx);
        view.update(cx, |studio, cx| {
            assert!(studio.modal == Some(Op::TartarusKeymaps));
            let live = studio.live.as_mut().unwrap();
            assert!(live.busy);
            live.busy = false;
            live.docs.epoch = 7;
            cx.notify();
        });
        w.render_frame(cx);
        w.click("refresh-keymaps", cx);
        view.update(cx, |studio, cx| {
            assert!(studio.modal == Some(Op::ReadingKeymaps(7)));
            studio.live.as_mut().unwrap().docs.epoch += 1;
            let mut outdated = reading(&["1532:02eb"]);
            outdated.devices[0].keymaps.as_mut().unwrap().active = 2;
            studio.finish_keymaps(Ok(outdated), cx);
            assert_eq!(studio.session.keymaps().unwrap().active, 8);
            assert!(studio.modal == Some(Op::TartarusKeymaps));
            let live = studio.live.as_ref().unwrap();
            assert!(!live.busy && live.next_read == Some(InventoryRead::Cached));
        });
        w.render_frame(cx);
        w.press("cmd-r", cx);
        view.update(cx, |studio, cx| {
            assert!(studio.modal == Some(Op::ReadingKeymaps(8)));
            studio.finish_keymaps(Err("Lecture refusée"), cx);
            assert!(studio.modal == Some(Op::Error("Lecture refusée".into())));
            assert!(!studio.live.as_ref().unwrap().busy);
            assert_eq!(studio.session.keymaps().unwrap().active, 8);
        });
    });
}

#[gpui_kit::test]
fn tartarus_keymaps_refresh_requires_a_port_and_rejects_a_replacement(cx: &mut TestAppContext) {
    use super::editor::Op;
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&["1532:02eb"]);
            inv.devices[0].location = None;
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("keymaps", cx);
        assert!(w.try_find("refresh-keymaps").is_none());
        w.press("cmd-r", cx);
        assert!(!view.read(cx).live.as_ref().unwrap().busy);
        w.press("escape", cx);
        view.update(cx, |studio, cx| {
            studio.live.as_mut().unwrap().update(&mut studio.session, reading(&["1532:02eb"]));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("keymaps", cx);
        w.press("cmd-r", cx);
        view.update(cx, |studio, cx| {
            assert!(matches!(studio.modal, Some(Op::ReadingKeymaps(_))));
            let mut inv = reading(&["1532:02eb"]);
            inv.devices[0].id = "razer:REPLACEMENT".into();
            studio.finish_keymaps(Ok(inv), cx);
            assert!(matches!(studio.modal, Some(Op::Error(_))));
            assert!(!studio.session.device_ready());
            assert!(!studio.live.as_ref().unwrap().busy);
        });
    });
}

#[gpui_kit::test]
fn tartarus_keymaps_keep_native_edits_on_their_original_selection(cx: &mut TestAppContext) {
    use neuron_devices::razer::mapping::Action;
    use neuron_runtime::HardwareCommand;
    with_studio(cx, 1060., 680., |view, w, cx| {
        let scan = |number: Option<u8>| {
            let mut inv = reading(&["1532:02eb"]);
            let maps = &mut inv.devices[0].keymaps;
            if let Some(n) = number {
                maps.as_mut().unwrap().active = n;
            } else {
                *maps = None;
            }
            inv
        };
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, scan(Some(8)));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("keymaps", cx);
        for i in 1..=8usize {
            assert!(w.find(("keymap", i)).visible());
        }
        w.click("compare-sticks", cx);
        let first = view.read(cx).live.as_ref().unwrap().preview_token;
        w.press("escape", cx);
        w.click("keymaps", cx);
        w.click("compare-sticks", cx);
        view.update(cx, |studio,cx| {
            let token = studio.live.as_ref().unwrap().preview_token;
            studio.finish_comparison(first,Err("stale".into()),cx);
            assert!(matches!(studio.modal,Some(super::editor::Op::TartarusSticks(super::keymaps::Comparison::Loading(n))) if n == token));
            studio.finish_comparison(token,Ok(super::snapshots::sticks()),cx);
            assert!(studio.live.as_ref().unwrap().test_command.is_none());
            assert_eq!(studio.session.keymaps().unwrap().active,8);
            assert!(!studio.session.native_dirty());
        });
        w.render_frame(cx);
        for n in 1..=4usize {
            assert!(w.find(("stick-profile", n)).visible());
        }
        w.click("back-keymaps", cx);
        assert!(w.find("bind-stick").visible());
        w.click("bind-stick", cx);
        assert_eq!(view.read(cx).session.control().id.0, "stick_click");
        assert!(view.read(cx).popup.is_some());
        w.press("escape", cx);
        w.click("native", cx);
        view.update(cx, |studio, cx| {
            let live = studio.live.as_mut().unwrap();
            let s = &mut studio.session;
            s.select(s.controls().iter().position(|c| c.id.0 == "key_2").unwrap());
            s.stage(super::native::Value::Button(Action::Disabled));
            assert!(matches!(s.native_save(), Some(HardwareCommand::Buttons { slot: 1, keymap: Some(8), .. })));
            live.update(s, scan(Some(1)));
            assert_eq!(s.native_count(), 0);
            assert!(s.native_dirty());
            assert!(s.native_save().is_none());
            live.update(s, scan(None));
            assert!(s.keypad_blocked().is_some() && s.target().is_none());
            live.update(s, scan(Some(8)));
            assert_eq!(s.native_count(), 1);
            s.undo_native(false);
            assert!(!s.native_dirty());
            cx.notify();
        });
        w.click("native-profiles", cx);
        w.click(("option", 1usize), cx);
        assert!(view.read(cx).session.keypad_blocked().is_some());
        assert!(view.read(cx).session.target().is_none());
    });
}

#[gpui_kit::test]
fn keypad_slots_follow_the_active_profile_until_selected_and_survive_sleep(cx: &mut TestAppContext) {
    use super::{razer::Load, snapshots::razer_buttons};
    with_studio(cx, 1060., 680., |view, w, cx| {
        let a = "razer:TESTPAD";
        let scan = |active, asleep| {
            let mut inv = reading(&[a]);
            let pad = &mut inv.devices[0];
            pad.connection = "1532:02eb".into();
            pad.kind = Some(neuron_runtime::DeviceKind::Keypad);
            pad.dpi = None;
            pad.dpi_stages.clear();
            pad.name = "Tartarus V2 Pro".into();
            pad.asleep = asleep;
            if asleep {
                pad.onboard = None;
            } else {
                pad.onboard.as_mut().unwrap().active = active;
            }
            inv
        };
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let live = studio.live.as_mut().unwrap();
            live.update(&mut studio.session, scan(1, false));
            live.update(&mut studio.session, scan(5, false));
            assert_eq!(studio.session.native_profiles().unwrap().shown().number, 5);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("native", cx);
        w.click("native-profiles", cx);
        w.click(("option", 1usize), cx);
        view.update(cx, |studio, cx| {
            let s = &mut studio.session;
            let Load::Pending(token) = s.native_profiles().unwrap().shown().state else { panic!() };
            s.finish_preview(&a.into(), 3, token, Ok(razer_buttons(3)));
            let i = s.controls().iter().position(|c| c.position == 4).unwrap();
            assert_eq!(s.visible_label(i), "←");
            let live = studio.live.as_mut().unwrap();
            live.update(s, scan(0, true));
            assert_eq!(s.visible_label(i), "←");
            assert_eq!(s.native_profiles().unwrap().shown().number, 3);
            live.update(s, scan(1, false));
            assert_eq!(s.native_profiles().unwrap().shown().number, 3);
            assert!(s.controls().is_empty());
            studio.load_preview(cx);
            assert!(matches!(studio.session.native_profiles().unwrap().shown().state, Load::Pending(_)));
            cx.notify();
        });
    });
}

#[gpui_kit::test]
fn native_profile_name_composition_waits_for_a_separate_confirmation(cx: &mut TestAppContext) {
    use gpui_kit::EntityInputHandler;
    use neuron_runtime::HardwareCommand as Cmd;
    with_studio(cx, 980., 620., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, reading(&["razer:B2222"]));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("native", cx);
        w.click("manage-native", cx);
        w.click("op-pen-line", cx);
        w.press("cmd-a", cx);
        let field = view.read(cx).draft_name.clone();
        field.update(cx, |f, cx| f.replace_and_mark_text_in_range(None, "é", None, w, cx));
        assert!(field.read(cx).is_composing());
        w.press("enter", cx);
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
        assert!(w.find("confirm-op").visible());
        assert!(field.read(cx).is_composing());
        assert_eq!(field.read(cx).value().as_str(), "é");
        field.update(cx, |f, cx| f.unmark_text(w, cx));
        w.press("cmd-a", cx);
        w.input("Été", cx);
        w.press("enter", cx);
        assert!(matches!(&view.read(cx).live.as_ref().unwrap().test_command,
            Some(Cmd::Rename { slot: 1, name }) if name == "Été"));
    });
}

#[gpui_kit::test]
fn device_name_composition_keeps_the_dialog_and_preview_on_escape(cx: &mut TestAppContext) {
    use gpui_kit::EntityInputHandler;
    with_studio(cx, 980., 620., |view, w, cx| {
        w.click("native-profiles", cx);
        w.click(("option", 1usize), cx);
        w.click("device-settings", cx);
        w.click("rename-device", cx);
        let field = view.read(cx).draft_name.clone();
        field.update(cx, |f, cx| f.replace_and_mark_text_in_range(None, "é", None, w, cx));
        assert!(field.read(cx).is_composing());
        w.press("shift-escape", cx);
        assert!(w.find("draft-name").visible());
        assert!(field.read(cx).is_composing());
        hold_key("escape", w, cx);
        assert!(w.try_find("confirm-op").is_some());
        assert!(!field.read(cx).is_composing());
        assert_eq!(field.read(cx).value().as_str(), "é");
        w.press("escape", cx);
        assert!(view.read(cx).modal.is_none());
        let s = &view.read(cx).session;
        assert!(s.device_names.is_empty());
        assert_eq!(s.native_number(), Some(2));
        assert_eq!(s.native_profiles().unwrap().active, 1);
    });
}

#[gpui_kit::test]
fn device_name_in_demo_keeps_the_preview_and_can_be_reset(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.click("native-profiles", cx);
        w.click(("option", 1usize), cx);
        w.click("device-settings", cx);
        w.click("rename-device", cx);
        w.input("Salon", cx);
        w.press("escape", cx);
        assert!(view.read(cx).session.device_names.is_empty());
        w.click("device-settings", cx);
        w.click("rename-device", cx);
        w.input("  Razer blanche  ", cx);
        w.press("enter", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.unit().name, "Razer blanche");
        assert_eq!(s.native_number(), Some(2));
        assert_eq!(s.native_profiles().unwrap().active, 1);
        assert_eq!(super::Library::Devices.results(s, "blanche basilisk"), [0]);
        w.click("device-settings", cx);
        w.click("rename-device", cx);
        w.press("cmd-a", cx);
        w.press("backspace", cx);
        w.click("confirm-op", cx);
        assert_eq!(view.read(cx).session.unit().name, "Basilisk V3 Pro");
        assert!(view.read(cx).session.device_names.is_empty());
        w.click(("unit", 1usize), cx);
        w.click("device-settings", cx);
        assert!(w.find("rename-device").visible());
    });
}

#[gpui_kit::test]
fn device_name_follows_the_unit_across_scans_without_a_hardware_command(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!(
        "neuron-device-names-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let config = neuron_io::config::Config::new(dir.clone());
    let mut settings = neuron_io::config::Settings { paused: true, ..Default::default() };
    settings.units.met("razer:A1111", "1532:00ab", Some(1));
    settings.units.met("razer:B2222", "1532:00ab", Some(2));
    settings.units.met("razer:C3333", "1532:00aa", None);
    settings.device_names.insert("1532:00aa".into(), "Câble".into());
    config.save_settings(&settings).unwrap();
    let (events, _rx) = async_channel::unbounded();
    let app = super::background::engine(dir.clone(), events, Default::default(), Default::default());
    assert!(app.routing.set_device_name("1532:00ab@2", "Port").is_err());
    assert!(app.routing.set_device_name("1532:00ab", "Récepteur").is_err());
    assert_eq!(app.reader().cached().device_names["razer:C3333"], "Câble");
    app.routing.set_device_name("razer:C3333", "").unwrap();
    assert!(app.reader().cached().device_names.is_empty());
    let (window, view) = mount(cx, 1060., 680.);
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let live = studio.live.as_mut().unwrap();
            live.reader = Some(app.reader());
            live.update(&mut studio.session, reading(&["razer:A1111", "razer:B2222"]));
            cx.notify();
        });
        w.render_frame(cx);
        w.click(("unit", 1usize), cx);
        assert_eq!(view.read(cx).session.unit().name, "Basilisk V3 Pro · 2222");
        w.click("device-settings", cx);
        w.click("rename-device", cx);
        assert!(view.read(cx).draft_name.read(cx).value().is_empty());
        w.input("Bureau", cx);
        w.click("confirm-op", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let saved = config.load_settings();
    assert_eq!(saved.device_names, [("razer:B2222".into(), "Bureau".into())].into());
    cx.update_window(window, |_, w, cx| {
        let studio = view.read(cx);
        assert_eq!(studio.session.units[0].name, "Basilisk V3 Pro");
        assert_eq!(studio.session.unit().name, "Bureau");
        assert!(!studio.dirty(0) && !studio.session.native_dirty());
        assert!(studio.live.as_ref().unwrap().test_command.is_none());
        view.update(cx, |studio, cx| {
            let mut inv = reading(&["razer:B2222", "razer:A1111", "1532:00ab@3"]);
            inv.devices[0].asleep = true;
            inv.devices[0].serial = None;
            inv.devices[0].location = Some(2);
            inv.units = saved.units;
            inv.device_names = saved.device_names;
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(view.read(cx).session.unit().name, "Bureau");
        w.click("rename-device", cx);
        w.press("cmd-a", cx);
        w.press("backspace", cx);
        w.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(view.read(cx).session.unit().name, "Basilisk V3 Pro · 2222");
        w.click(("unit", 2usize), cx);
        assert!(w.try_find("rename-device").is_none() && w.try_find("device-settings").is_none());
    })
    .unwrap();
    assert!(config.load_settings().device_names.is_empty());
    assert!(app.routing.paused() && !app.routing.running());
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui_kit::test]
fn device_name_requires_the_serial_or_the_exact_receiver_port(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&["razer:A1111"]);
            inv.units.met("razer:B2222", "1532:00ab", Some(2));
            inv.units.met("razer:A1111", "1532:00ab", Some(1));
            // A lone silent receiver on a new port inherits the last seen serial.
            let d = &mut inv.devices[0];
            d.location = Some(3);
            d.serial = None;
            d.asleep = true;
            assert_eq!(inv.units.on(&d.connection, d.location), Some(d.id.as_str()));
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.try_find("rename-device").is_none());
        view.update(cx, |studio, cx| {
            let mut inv = reading(&["razer:A1111"]);
            inv.devices[0].location = Some(3);
            inv.devices[0].serial = None;
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("device-settings", cx);
        assert!(w.try_find("rename-device").is_none());
        assert!(w.try_find("automatic-switching").is_none());
        w.press("escape", cx);
        view.update(cx, |studio, cx| {
            studio.live.as_mut().unwrap().update(&mut studio.session, reading(&["razer:B2222"]));
            cx.notify();
        });
        w.render_frame(cx);
        w.click(("unit", 0usize), cx);
        w.click("device-settings", cx);
        w.click("rename-device", cx);
        assert_eq!(view.read(cx).session.unit().id.0, "razer:B2222");
    });
}

#[gpui_kit::test]
fn device_status_tracks_live_settings_independently_of_the_preview(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        let status = |cx: &App| view.read(cx).session.unit().reading.as_ref().unwrap().status_parts().join(" · ");
        w.click("native-profiles", cx);
        w.click(("option", 1usize), cx);
        assert_eq!(view.read(cx).session.native_number(), Some(2));
        assert_eq!(status(cx), "Actif · Profil 1 · 1600 DPI · HyperSpeed · 86 % · 1000 Hz");
        w.click("device-settings", cx);
        w.click("dpi-up", cx);
        w.click("dpi-up", cx);
        w.click("dpi-up", cx);
        assert!(status(cx).starts_with("Actif · Profil 1 · 6400 DPI"));
        w.click("dpi-down", cx);
        w.press("escape", cx);
        assert!(w.try_find("dpi-down").is_none());
        assert!(status(cx).starts_with("Actif · Profil 1 · 3200 DPI"));
        w.click("device-settings", cx);
        w.press("down", cx);
        w.press("enter", cx);
        assert!(view.read(cx).switcher.is_none());
        assert!(status(cx).starts_with("Actif · Profil 2 · "));
        assert_eq!(view.read(cx).session.native_number(), Some(2));
    });
}

#[gpui_kit::test]
fn direct_dpi_changes_current_sensitivity_without_editing_demo_presets(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.click("native-profiles", cx);
        w.click(("option", 1usize), cx);
        w.click("device-settings", cx);
        w.click("dpi-edit", cx);
        assert_eq!(w.find(("dpi-stage", 3usize)).label(), Some("Palier 3 actif · 1600 DPI"));
        assert_eq!(w.find(("dpi-stage", 5usize)).label(), Some("Palier 5 · 6400 DPI"));
        w.press("enter", cx);
        assert!(view.read(cx).modal.is_some());
        w.input("2400", cx);
        w.press("escape", cx);
        assert_eq!(view.read(cx).session.unit().reading.as_ref().unwrap().dpi, Some(1600));
        w.click("device-settings", cx);
        w.click("dpi-edit", cx);
        w.input("2400", cx);
        assert_eq!(w.find(("dpi-stage", 3usize)).label(), Some("Palier 3 actif · 1600 DPI"));
        for invalid in ["50", "2451", "30050", "2400x"] {
            w.press("cmd-a", cx);
            w.input(invalid, cx);
            assert_eq!(w.find("dpi-error").label(), Some("À corriger · X et Y"));
            w.press("enter", cx);
            w.click("confirm-op", cx);
            assert!(view.read(cx).modal.is_some());
        }
        w.press("cmd-a", cx);
        w.input("2 400", cx);
        assert!(w.try_find("dpi-error").is_none());
        w.press("enter", cx);
        assert!(view.read(cx).modal.is_none());
        let s = &view.read(cx).session;
        let r = s.unit().reading.as_ref().unwrap();
        assert_eq!((r.active, r.stage, r.dpi, r.live_dpi_y), (Some(1), Some(3), Some(2400), Some(2400)));
        assert_eq!(r.stages, [400, 800, 1600, 3200, 6400]);
        assert_eq!(s.native_number(), Some(2));
        assert!(!s.native_dirty());
        w.click("device-settings", cx);
        w.click("dpi-up", cx);
        assert_eq!(view.read(cx).session.unit().reading.as_ref().unwrap().dpi, Some(3200));
        w.click("dpi-down", cx);
        assert_eq!(view.read(cx).session.unit().reading.as_ref().unwrap().dpi, Some(1600));
        w.click("dpi-edit", cx);
        w.input("2400", cx);
        w.click("confirm-op", cx);
        assert_eq!(view.read(cx).session.unit().reading.as_ref().unwrap().dpi, Some(2400));
        w.click("device-settings", cx);
        w.click(("option", 1usize), cx);
        let r = view.read(cx).session.unit().reading.as_ref().unwrap();
        assert_eq!((r.active, r.dpi), (Some(2), Some(1600)));
    });
}

#[gpui_kit::test]
fn direct_dpi_keeps_atypical_readings_but_requires_both_axes_for_a_change(cx: &mut TestAppContext) {
    with_studio(cx, 980., 620., |view, w, cx| {
        view.update(cx, |studio, cx| {
            let r = studio.session.units[0].reading.as_mut().unwrap();
            r.live_dpi_y = Some(35_000);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("device-settings", cx);
        w.click("dpi-edit", cx);
        assert_eq!(w.find("dpi-error").label(), Some("À corriger · Y"));
        assert_eq!(w.find(("dpi-stage", 3usize)).label(), Some("Palier 3 actif · 1600 DPI"));
        assert!(w.find("confirm-op").bounds().bottom() <= px(620.));
        w.input("2400", cx);
        w.click("confirm-op", cx);
        let Some(super::editor::Op::Sensitivity(draft)) = &view.read(cx).modal else { panic!() };
        assert_eq!(draft.axes.values(cx), Some((2400, 35_000)));
        assert_eq!(view.read(cx).session.unit().reading.as_ref().unwrap().dpi, Some(1600));
        w.click("dpi-axes", cx);
        assert!(w.try_find("dpi-error").is_none());
        w.click("dpi-axes", cx);
        w.input("abc", cx);
        assert_eq!(w.find("dpi-error").label(), Some("À corriger · Y"));
    });
}

#[gpui_kit::test]
fn direct_dpi_rejects_a_stale_dialog(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, reading(&["razer:B2222"]));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("device-settings", cx);
        w.click("dpi-edit", cx);
        w.input("2400", cx);
        view.update(cx, |studio, cx| {
            let mut inv = reading(&["razer:B2222"]);
            inv.devices[0].dpi_stage = Some(3);
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        w.click("confirm-op", cx);
        assert!(view.read(cx).modal.is_some());
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn direct_dpi_can_undo_a_link_until_the_shared_value_changes(cx: &mut TestAppContext) {
    with_studio(cx, 980., 620., |view, w, cx| {
        let y_text = |cx: &App| {
            let Some(super::editor::Op::Sensitivity(draft)) = &view.read(cx).modal else { panic!() };
            draft.axes.y.as_ref().unwrap().read(cx).value()
        };
        w.click("device-settings", cx);
        w.click("dpi-edit", cx);
        w.click("dpi-axes", cx);
        w.input("1 25x", cx);
        w.click("dpi-axes", cx);
        assert!(w.try_find("dpi-error").is_none());
        w.click("dpi-axes", cx);
        assert_eq!(y_text(cx).as_str(), "1 25x");
        assert_eq!(w.find("dpi-error").label(), Some("À corriger · Y"));
        w.click("dpi-axes", cx);
        w.input("2400", cx);
        w.click("dpi-axes", cx);
        assert_eq!(y_text(cx).as_str(), "2400");
        w.press("escape", cx);
        w.click("device-settings", cx);
        w.click("dpi-edit", cx);
        w.click("dpi-axes", cx);
        assert_eq!(y_text(cx).as_str(), "1600");
    });
}

#[gpui_kit::test]
fn direct_dpi_splits_the_draft_and_links_to_x_only_on_confirmation(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        let open = |w: &mut Window, cx: &mut App| {
            w.click("device-settings", cx);
            w.click("dpi-edit", cx);
            assert!(w.find("dpi-axes").visible());
        };
        let current = |cx: &App| {
            let r = view.read(cx).session.unit().reading.as_ref().unwrap();
            (r.dpi, r.live_dpi_y)
        };
        open(w, cx);
        w.input("2 400", cx);
        w.click("dpi-axes", cx);
        let Some(super::editor::Op::Sensitivity(draft)) = &view.read(cx).modal else { panic!() };
        assert_eq!(draft.axes.values(cx), Some((2400, 2400)));
        w.input("1251", cx);
        w.press("enter", cx);
        w.click("confirm-op", cx);
        assert!(view.read(cx).modal.is_some());
        assert_eq!(current(cx), (Some(1600), Some(1600)));
        w.press("cmd-a", cx);
        w.input("1250", cx);
        w.press("enter", cx);
        assert_eq!(current(cx), (Some(2400), Some(1250)));
        open(w, cx);
        w.click("dpi-axes", cx);
        w.press("escape", cx);
        assert_eq!(current(cx), (Some(2400), Some(1250)));
        open(w, cx);
        w.click("dpi-axes", cx);
        w.click("confirm-op", cx);
        assert_eq!(current(cx), (Some(2400), Some(2400)));
        assert!(!view.read(cx).session.native_dirty());
    });
}

#[gpui_kit::test]
fn direct_dpi_table_tracks_the_stage_independently_of_current_axes(cx: &mut TestAppContext) {
    with_studio(cx, 980., 620., |view, w, cx| {
        view.update(cx, |studio, cx| {
            let s = &mut studio.session;
            let r = s.units[s.slot].reading.as_mut().unwrap();
            r.live_stage_y[3] = 1250;
            cx.notify();
        });
        w.render_frame(cx);
        w.click("device-settings", cx);
        w.click("dpi-up", cx);
        w.click("dpi-edit", cx);
        assert_eq!(w.find(("dpi-stage", 4usize)).label(), Some("Palier 4 actif · X 3200, Y 1250 DPI"));
        assert_eq!(w.find(("dpi-stage", 3usize)).label(), Some("Palier 3 · X 1600, Y 1600 DPI"));
        let Some(super::editor::Op::Sensitivity(draft)) = &view.read(cx).modal else { panic!() };
        assert_eq!(draft.axes.values(cx), Some((3200, 1250)));
        w.input("2400", cx);
        w.click("confirm-op", cx);
        w.click("device-settings", cx);
        w.click("dpi-edit", cx);
        let Some(super::editor::Op::Sensitivity(draft)) = &view.read(cx).modal else { panic!() };
        assert_eq!(draft.axes.values(cx), Some((2400, 1250)));
        assert_eq!(w.find(("dpi-stage", 4usize)).label(), Some("Palier 4 actif · X 3200, Y 1250 DPI"));
        assert!(w.find("confirm-op").visible());
    });
}

#[gpui_kit::test]
fn direct_dpi_preserves_distinct_axes_and_requires_live_stages(cx: &mut TestAppContext) {
    use neuron_runtime::HardwareCommand as Cmd;
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&["razer:B2222"]);
            inv.devices[0].live_dpi_y = Some(800);
            inv.devices[0].dpi_stage = Some(1);
            inv.devices[0].dpi_stages = vec![1600];
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("device-settings", cx);
        w.click("dpi-edit", cx);
        // A shorter or longer Y list must never be paired with the current X readings.
        assert!(w.try_find(("dpi-stage", 1usize)).is_none());
        assert!(w.find("confirm-op").visible());
        w.input("2400", cx);
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
        w.click("confirm-op", cx);
        view.update(cx, |studio, cx| {
            let Some(Cmd::SetDpi(change)) = studio.live.as_mut().unwrap().test_command.take() else { panic!() };
            assert_eq!((change.profile, change.stage), (1, 1));
            assert_eq!(change.before, (1600, 800));
            assert_eq!(change.after, (2400, 800));
            let mut inv = reading(&["razer:B2222"]);
            inv.devices[0].live_dpi_y = None;
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("device-settings", cx);
        assert!(w.try_find("dpi-edit").is_none());
        assert!(w.find("dpi-up").visible());
    });
}

#[gpui_kit::test]
fn dpi_only_settings_and_read_only_bluetooth(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        let id = "razer:B2222";
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&[id]);
            inv.devices[0].onboard = None;
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("device-settings", cx);
        assert!(w.try_find(("option", 0usize)).is_none());
        w.press("enter", cx);
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
        w.click("dpi-down", cx);
        view.update(cx, |studio, cx| {
            let cmd = studio.live.as_mut().unwrap().test_command.take().unwrap();
            studio.complete_command(id.into(), cmd, Err("Déconnecté".into()), reading(&[]), cx);
            assert!(studio.switcher.is_none());
            studio.close_op(w, cx);
            let mut inv = reading(&[id]);
            inv.devices[0].bluetooth = true;
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("device-settings", cx);
        assert!(w.try_find("dpi-up").is_none());
        assert!(w.try_find("dpi-edit").is_none());
        assert!(w.find(("option", 0usize)).visible());
        let parts = view.read(cx).session.unit().reading.as_ref().unwrap().status_parts();
        assert_eq!(parts.iter().filter(|v| v.ends_with(" DPI")).count(), 1);
    });
}

#[gpui_kit::test]
fn active_profile_without_accessibility_shows_the_permission_action(cx: &mut TestAppContext) {
    use neuron_runtime::changes::HostStatus;
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let live = studio.live.as_mut().unwrap();
            live.update(&mut studio.session, reading(&["razer:B2222"]));
            assert!(live.docs.active(studio.session.profile));
            live.host = HostStatus::NeedsAccess;
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.find("routing-access").visible());
        assert!(w.try_find("profile-state").is_none());
        view.update(cx, |studio, cx| {
            studio.live.as_mut().unwrap().host = HostStatus::Active;
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.try_find("routing-access").is_none());
        assert!(w.find("profile-state").visible());
    });
}

#[gpui_kit::test]
fn live_controls_and_new_profile_do_not_activate_the_edit_target(cx: &mut TestAppContext) {
    use neuron_runtime::HardwareCommand as Cmd;
    with_studio(cx, 1060., 680., |view, w, cx| {
        let id = "razer:B2222";
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, reading(&[id]));
            cx.notify();
        });
        w.render_frame(cx);
        let take = |cx: &mut App| view.update(cx, |s, _| s.live.as_mut().unwrap().test_command.take());
        assert!(w.try_find("dpi-up").is_none());
        w.click("device-settings", cx);
        assert!(take(cx).is_none());
        w.click("dpi-up", cx);
        assert!(matches!(take(cx), Some(Cmd::Dpi(neuron_core::DpiStep::Up))));
        w.click(("option", 1usize), cx);
        assert!(matches!(take(cx), Some(Cmd::Activate { from: 1, to: 3 })));
        assert!(!view.read(cx).session.native);
        w.click("native", cx);
        w.click("native-profiles", cx);
        w.click("add-slot", cx);
        assert!(take(cx).is_none());
        w.press("escape", cx);
        w.click("manage-native", cx);
        w.click("op-plus", cx);
        w.click("confirm-op", cx);
        assert!(matches!(take(cx), Some(Cmd::Create)));
        view.update(cx, |studio, cx| {
            let mut inv = reading(&[id]);
            inv.devices[0].onboard.as_mut().unwrap().profiles = vec![1, 2, 3, 5];
            studio.complete_command(id.into(), Cmd::Create, Ok(Some(2)), inv, cx);
            let token = studio.live.as_ref().unwrap().preview_token;
            studio.session.finish_preview(&id.into(), 2, token, Ok(super::snapshots::razer_buttons(2)));
        });
        w.render_frame(cx);
        assert_eq!(view.read(cx).session.native_number(), Some(2));
        assert_eq!(view.read(cx).session.native_profiles().unwrap().active, 1);
        assert!(take(cx).is_none());
        w.click("device-settings", cx);
        w.click(("option", 1usize), cx);
        assert!(matches!(take(cx), Some(Cmd::Activate { from: 1, to: 2 })));
        w.click("manage-native", cx);
        w.click("op-trash", cx);
        w.press("enter", cx);
        assert!(take(cx).is_none());
        w.click("confirm-op", cx);
        assert!(matches!(take(cx), Some(Cmd::Delete(2))));
    });
}

#[gpui_kit::test]
fn prepare_signal_stages_only_the_previewed_button_and_layer(cx: &mut TestAppContext) {
    use super::{editor::Op, razer::Load, snapshots::razer_buttons};
    use neuron_core::{Key, Signal};
    use neuron_devices::razer::mapping::Action as R;
    use neuron_runtime::HardwareCommand;
    with_studio(cx, 1060., 680., |view, w, cx| {
        let id = "razer:A1111";
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, reading(&[id]));
            studio.select_native_profile(1, cx);
            let s = &mut studio.session;
            let Load::Pending(token) = s.native_profiles().unwrap().shown().state else { panic!() };
            assert!(s.suggested_button().is_none());
            s.finish_preview(&id.into(), 3, token, Ok(razer_buttons(3)));
            s.preview_layer(1);
            s.selected = s.controls().iter().position(|c| c.id.0 == "dpi_cycle").unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        assert!(w.find("prepare-signal").visible());
        w.press("escape", cx);
        assert_eq!(view.read(cx).session.native_count(), 0);
        w.press("enter", cx);
        w.click("prepare-signal", cx);
        let s = &view.read(cx).session;
        assert!(s.native);
        assert_eq!(s.native_profiles().unwrap().active, 1);
        assert_eq!(s.signal(s.selected), Some(Signal::Key(Key::F17)));
        assert_eq!(s.native_count(), 1);
        assert!(!view.read(cx).dirty(0));
        w.press("cmd-z", cx);
        assert_eq!(view.read(cx).session.native_count(), 0);
        w.press("cmd-shift-z", cx);
        w.click("neuron", cx);
        assert!(view.read(cx).session.can_edit());
        w.click("native", cx);
        w.click("save-native", cx);
        assert!(matches!(view.read(cx).modal, Some(Op::SaveNative(_))));
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
        w.click("confirm-op", cx);
        let Some(HardwareCommand::Buttons { slot, changes, keymap: None }) =
            &view.read(cx).live.as_ref().unwrap().test_command
        else {
            panic!("expected a simulated write")
        };
        assert_eq!((*slot, changes.len()), (3, 1));
        assert_eq!(changes[0].button, 96);
        assert!(changes[0].hypershift);
        assert_eq!(changes[0].was, R::Dpi { step: 0 });
        assert_eq!(changes[0].action, R::Key { modifiers: 0, key: Key::F17 });
    });
}

#[gpui_kit::test]
fn prepare_signal_respects_other_controls_drafts_and_availability(cx: &mut TestAppContext) {
    use super::{live::State, native::Value};
    use neuron_core::Key;
    use neuron_devices::razer::mapping::Action as R;
    with_studio(cx, 1060., 680., |view, _, cx| {
        view.update(cx, |studio, _| {
            studio.prepare_live();
            let mut inv = reading(&["razer:A1111", "1532:00e8", "1532:02eb"]);
            let buttons = &mut inv.devices[0].onboard.as_mut().unwrap().buttons;
            buttons.iter_mut().find(|b| b.button == 1).unwrap().normal = R::Disabled;
            buttons.iter_mut().find(|b| b.button == 9).unwrap().normal = R::Disabled;
            buttons.iter_mut().find(|b| b.button == 15).unwrap().normal = R::Unknown { kind: 0xff, data: vec![] };
            buttons.iter_mut().find(|b| b.button == 4).unwrap().hypershift = R::Key { modifiers: 2, key: Key::F17 };
            let s = &mut studio.session;
            studio.live.as_mut().unwrap().update(s, inv);
            let select = |s: &mut super::Session, id: &str| {
                s.selected = s.controls().iter().position(|c| c.id.0 == id).unwrap();
            };
            for id in ["left_click", "wheel_up", "profile_button", "forward", "dpi_cycle", "trigger"] {
                select(s, id);
                assert!(s.suggested_button().is_none(), "{id}");
            }
            select(s, "scroll_mode");
            assert!(s.suggested_button().is_some());
            s.native = true;
            s.stage(Value::Button(R::Disabled));
            s.native = false;
            assert!(s.suggested_button().is_none());
            s.undo_native(false);
            select(s, "forward");
            s.native = true;
            s.stage(Value::Button(R::Key { modifiers: 0, key: Key::F18 }));
            s.native = false;
            select(s, "scroll_mode");
            assert!(s.suggested_button().is_none());
            s.undo_native(false);
            assert!(s.suggested_button().is_some());
            s.test_mode(true);
            assert!(s.suggested_button().is_none());
            s.test_mode(false);
            s.units[s.slot].reading.as_mut().unwrap().status = State::Sleeping;
            assert!(s.suggested_button().is_none());

            // The Naga's two-button plate already sends button 5.
            s.select_slot(1);
            select(s, "forward");
            assert!(s.suggested_button().is_none());
            select(s, "ring_click");
            let suggestion = s.suggested_button().unwrap();
            assert_eq!(suggestion.action, R::Key { modifiers: 0, key: Key::F19 });
            assert!(suggestion.note.unwrap().contains("n’activera plus Hypershift"));
            // Button number 1 on a keypad is a key, not the primary mouse button.
            s.select_slot(2);
            s.preview_layer(1);
            select(s, "key_1");
            let suggestion = s.suggested_button().unwrap();
            assert_eq!(suggestion.action, R::Key { modifiers: 0, key: Key::from_name("grave").unwrap() });
            assert!(suggestion.note.unwrap().contains("même action"));
            s.preview_layer(0);
            s.native = true;
            s.stage(Value::Button(R::Disabled));
            s.native = false;
            s.preview_layer(1);
            assert!(s.suggested_button().unwrap().note.is_none());
        });
    });
}

#[gpui_kit::test]
fn razer_layer_rows_follow_one_button_in_a_sparse_preview_and_keep_undo(cx: &mut TestAppContext) {
    use super::{native::Value, razer::Load, snapshots::razer_buttons};
    use neuron_devices::razer::mapping::Action;
    with_studio(cx, 1060., 680., |view, w, cx| {
        let id = "razer:A1111";
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, reading(&[id]));
            studio.select_native_profile(1, cx);
            let s = &mut studio.session;
            s.native = true;
            let Load::Pending(token) = s.native_profiles().unwrap().shown().state else { panic!() };
            assert!(s.razer_layer_assignments().is_none());
            s.finish_preview(&id.into(), 3, token, Ok(razer_buttons(3)));
            s.select(s.controls().iter().position(|c| c.position == 4).unwrap());
            assert_eq!(s.razer_layer_assignments().unwrap(), [("←".into(), false), ("Q".into(), false)]);
            s.stage(Value::Button(Action::DpiClutch { x: 1200, y: 2400 }));
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        let anchor = view.read(cx).popup.unwrap();
        w.input("media", cx);
        w.click(("razer-layer", 1usize), cx);
        let studio = view.read(cx);
        assert_eq!(studio.popup, Some(anchor));
        assert!(studio.action_search.read(cx).value().is_empty());
        assert_eq!(studio.session.active_layer(), 1);
        assert_eq!(studio.session.control().position, 4);
        w.input("hypershift", cx);
        assert_eq!(view.read(cx).action_search.read(cx).value().as_ref(), "hypershift");
        assert!(w.try_find("native-cpu").is_none());
        w.click(("razer-layer", 0usize), cx);
        w.input("hypershift", cx);
        assert!(w.find("native-cpu").visible());
        w.click(("razer-layer", 1usize), cx);
        w.click("native-circle-slash", cx);
        w.click("apply", cx);
        w.press("enter", cx);
        w.click(("razer-layer", 0usize), cx);
        let s = &view.read(cx).session;
        assert_eq!(s.native_profiles().unwrap().active, 1);
        assert_eq!(s.native_number(), Some(3));
        assert_eq!(s.active_layer(), 0);
        assert_eq!(s.control().position, 4);
        assert_eq!(
            s.razer_layer_assignments().unwrap(),
            [("1200 × 2400 DPI".into(), true), ("Désactivé".into(), true)]
        );
        w.press("escape", cx);
        w.press("cmd-z", cx);
        let studio = view.read(cx);
        assert_eq!(
            studio.session.razer_layer_assignments().unwrap(),
            [("1200 × 2400 DPI".into(), true), ("Q".into(), false)]
        );
        assert!(studio.live.as_ref().unwrap().test_command.is_none());
        w.click("neuron", cx);
        w.press("enter", cx);
        assert!(w.try_find(("razer-layer", 0usize)).is_none());
    });
}

#[gpui_kit::test]
fn razer_layer_rows_distinguish_similar_commands(cx: &mut TestAppContext) {
    use super::native::Value;
    use neuron_core::{Key, MediaKey};
    use neuron_devices::razer::mapping::Action;
    with_studio(cx, 1060., 680., |view, _, cx| {
        view.update(cx, |studio, _| {
            studio.prepare_live();
            let mut inv = reading(&["razer:A1111"]);
            let buttons = &mut inv.devices[0].onboard.as_mut().unwrap().buttons;
            buttons.iter_mut().find(|b| b.button == 4).unwrap().hypershift =
                Action::Media { media: MediaKey::PreviousTrack };
            let s = &mut studio.session;
            studio.live.as_mut().unwrap().update(s, inv);
            s.native = true;
            s.select(s.controls().iter().position(|c| c.position == 4).unwrap());
            assert_eq!(
                s.razer_layer_assignments().unwrap(),
                [("Précédent".into(), false), ("Piste précédente".into(), false)]
            );
            s.stage(Value::Button(Action::Key { modifiers: 2, key: Key::D }));
            s.preview_layer(1);
            s.stage(Value::Button(Action::Key { modifiers: 32, key: Key(0) }));
            assert_eq!(s.razer_layer_assignments().unwrap(), [("⇧ + D".into(), true), ("Maj droite".into(), true)]);
        });
    });
}

#[gpui_kit::test]
fn tartarus_key_points_are_explicit_and_follow_the_demo_layer(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.session.units.push(super::demo::tartarus());
            cx.notify();
        });
        w.render_frame(cx);
        w.click(("unit", 2usize), cx);
        w.click(("tile", 22usize), cx);
        assert!(w.try_find("read-key-points").is_none());
        w.press("escape", cx);
        w.click("native", cx);
        w.click(("tile", 22usize), cx);
        assert!(w.try_find("key-points").is_none());
        assert_eq!(w.find("read-key-points").label(), Some("Lire les seuils · Profil 1 · Disposition 2 · Standard"));
        w.click("read-key-points", cx);
        assert_eq!(w.find("key-points").label(), Some("Valeurs brutes · Démo · Activation 76 · Relâchement 70"));
        w.click(("razer-layer", 1usize), cx);
        assert!(w.try_find("key-points").is_none());
        w.click("read-key-points", cx);
        assert_eq!(
            w.find("point-comparison").label(),
            Some("Valeurs brutes · Démo · Activation / Relâchement · Standard 76 / 70 · Hypershift 127 / 121")
        );
        w.click(("razer-layer", 0usize), cx);
        assert!(w.try_find("point-comparison").is_none());
        assert_eq!(w.find("read-key-points").label(), Some("Lire et comparer · Profil 1 · Disposition 2 · Standard"));
        w.click("read-key-points", cx);
        assert!(w.find("point-comparison").label().unwrap().ends_with("Standard 76 / 70 · Hypershift 127 / 121"));
        w.click(("razer-layer", 1usize), cx);
        w.click(("razer-layer", 0usize), cx);
        assert!(w.find("read-key-points").label().unwrap().starts_with("Lire les seuils"));
        w.press("escape", cx);
        w.click(("tile", 22usize), cx);
        assert!(w.try_find("key-points").is_none());
        assert!(w.try_find("point-comparison").is_none());
        assert!(w.find("read-key-points").label().unwrap().starts_with("Lire les seuils"));
        w.press("escape", cx);
        w.click(("tile", 27usize), cx);
        w.click("read-key-points", cx);
        assert!(w.find("key-points").label().unwrap().contains("Aucun seuil"));
        let studio = view.read(cx);
        assert!(studio.live.is_none());
        assert!(!studio.session.native_dirty());
    });
}

#[gpui_kit::test]
fn tartarus_key_points_drop_stale_replies_and_keep_drafts(cx: &mut TestAppContext) {
    use super::{native::Value, snapshots::identify_pad};
    use neuron_devices::razer::mapping::Action;
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&["1532:02eb"]);
            identify_pad(&mut inv.devices[0]);
            let s = &mut studio.session;
            studio.live.as_mut().unwrap().update(s, inv);
            s.native = true;
            s.select(22);
            s.stage(Value::Button(Action::Disabled));
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).session.control().position, 0x31);
        assert!(view.read(cx).key_points.is_none());
        let token = |cx: &App| view.read(cx).live.as_ref().unwrap().preview_token;
        w.click("read-key-points", cx);
        let first = token(cx);
        assert!(w.try_find("read-key-points").is_none());
        w.click(("razer-layer", 1usize), cx);
        w.click(("razer-layer", 0usize), cx);
        w.click("read-key-points", cx);
        let second = token(cx);
        assert_ne!(first, second);
        view.update(cx, |studio, cx| studio.finish_key_points(first, Ok(Some([76, 70])), cx));
        w.render_frame(cx);
        assert!(w.try_find("key-points").is_none());
        view.update(cx, |studio, cx| studio.finish_key_points(second, Ok(Some([0, 255])), cx));
        w.render_frame(cx);
        assert_eq!(w.find("key-points").label(), Some("Valeurs brutes · Activation 0 · Relâchement 255"));
        w.click("read-key-points", cx);
        assert!(w.try_find("key-points").is_none());
        let third = token(cx);
        view.update(cx, |studio, cx| studio.finish_key_points(third, Err("timeout".into()), cx));
        w.render_frame(cx);
        assert_eq!(
            w.find("key-points").label(),
            Some("Lecture impossible. Ferme ce panneau, actualise avec ⌘R puis réessaie.")
        );
        w.click("read-key-points", cx);
        let fourth = token(cx);
        view.update(cx, |studio, cx| {
            studio.inventory_changed(cx);
            studio.finish_key_points(fourth, Ok(Some([76, 70])), cx);
        });
        w.render_frame(cx);
        assert!(w.try_find("key-points").is_none());
        assert!(w.try_find("read-key-points").is_none());
        let studio = view.read(cx);
        assert!(studio.key_points.is_none());
        assert_eq!(studio.session.native_count(), 1);
        assert_eq!(studio.session.native_number(), Some(1));
        assert_eq!(studio.session.keymaps().unwrap().active, 2);
        assert!(studio.live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn tartarus_key_points_compare_only_two_explicit_reads_on_one_target(cx: &mut TestAppContext) {
    with_studio(cx, 980., 620., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&["1532:02eb"]);
            super::snapshots::identify_pad(&mut inv.devices[0]);
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            studio.session.native = true;
            studio.session.select(22);
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        let token = |cx: &App| view.read(cx).live.as_ref().unwrap().preview_token;
        w.click("read-key-points", cx);
        let first = token(cx);
        view.update(cx, |s, cx| s.finish_key_points(first, Ok(Some([0, 255])), cx));
        w.render_frame(cx);
        w.click(("razer-layer", 1usize), cx);
        assert_eq!(token(cx), first);
        assert!(w.try_find("point-comparison").is_none());
        w.click("read-key-points", cx);
        let second = token(cx);
        assert_eq!(second, first + 1);
        view.update(cx, |s, cx| s.finish_key_points(second, Ok(Some([127, 121])), cx));
        w.render_frame(cx);
        let comparison = w.find("point-comparison");
        assert_eq!(
            comparison.label(),
            Some("Valeurs brutes · Activation / Relâchement · Standard 0 / 255 · Hypershift 127 / 121")
        );
        assert!(comparison.bounds().bottom() <= w.viewport_size().height);
        w.click(("razer-layer", 0usize), cx);
        w.click("read-key-points", cx);
        let failed = token(cx);
        view.update(cx, |s, cx| s.finish_key_points(failed, Err("timeout".into()), cx));
        w.render_frame(cx);
        assert!(w.try_find("point-comparison").is_none());
        assert!(w.find("key-points").label().unwrap().starts_with("Lecture impossible"));
        w.click("read-key-points", cx);
        let third = token(cx);
        view.update(cx, |s, cx| {
            s.session.units[0].reading.as_mut().unwrap().address.push('1');
            s.finish_key_points(third, Ok(Some([1, 2])), cx);
        });
        w.render_frame(cx);
        assert!(w.try_find("point-comparison").is_none());
        assert!(view.read(cx).key_points.is_none());
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn razer_layer_rows_respect_the_keypad_map_and_deferred_refresh(cx: &mut TestAppContext) {
    use super::native::Value;
    use neuron_devices::razer::mapping::Action;
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let live = studio.live.as_mut().unwrap();
            let s = &mut studio.session;
            live.update(s, reading(&["1532:02eb"]));
            s.native = true;
            s.select(s.controls().iter().position(|c| c.id.0 == "stick_up").unwrap());
            assert!(s.razer_layer_assignments().is_none());
            s.select(s.controls().iter().position(|c| c.id.0 == "key_2").unwrap());
            s.stage(Value::Button(Action::Disabled));
            assert!(s.razer_layer_assignments().unwrap()[0].1);
            let mut inv = reading(&["1532:02eb"]);
            inv.devices[0].keymaps.as_mut().unwrap().active = 1;
            live.update(s, inv);
            assert!(!s.razer_layer_assignments().unwrap()[0].1);
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        w.click(("razer-layer", 1usize), cx);
        view.update(cx, |studio, cx| studio.inventory_changed(cx));
        w.render_frame(cx);
        w.click(("razer-layer", 0usize), cx);
        let studio = view.read(cx);
        let s = &studio.session;
        assert_eq!(s.active_layer(), 1);
        assert_eq!(s.control().id.0, "key_2");
        assert_eq!(s.target().unwrap().2, Some(1));
        assert_eq!(s.native_count(), 0);
        assert_eq!(s.native_drafts().count(), 1);
        assert!(studio.live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn write_only_confirmed_razer_buttons_in_original_slot(cx: &mut TestAppContext) {
    use neuron_devices::razer::mapping::Action as R;
    use neuron_runtime::HardwareCommand as Cmd;
    with_studio(cx, 1060., 680., |view, w, cx| {
        let id = "razer:B2222";
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, reading(&[id, "razer:A1111"]));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("native", cx);
        w.press("enter", cx);
        w.click("native-circle-slash", cx);
        w.click("apply", cx);
        assert_eq!(view.read(cx).session.native_count(), 1);
        assert!(!view.read(cx).dirty(0));
        w.click(("layer", 1usize), cx);
        w.press("enter", cx);
        w.click("record-native", cx);
        w.press("shift-e", cx);
        w.click("apply", cx);
        assert_eq!(view.read(cx).session.native_count(), 2);
        w.press("cmd-z", cx);
        assert_eq!(view.read(cx).session.native_count(), 1);
        w.press("cmd-shift-z", cx);
        w.click("native-profiles", cx);
        w.click(("option", 1usize), cx);
        assert_eq!(view.read(cx).session.native_count(), 0);
        w.click("native-profiles", cx);
        w.click(("option", 0usize), cx);
        view.update(cx, |studio, cx| {
            let mut inv = reading(&["razer:A1111", id]);
            inv.devices[1].onboard.as_mut().unwrap().buttons.iter_mut().find(|b| b.button == 4).unwrap().normal =
                R::MouseButton { button: 5 };
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        w.press("cmd-w", cx);
        assert!(matches!(view.read(cx).modal, Some(super::editor::Op::Quit(None))));
        w.press("escape", cx);
        w.press("cmd-s", cx);
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
        assert!(w.find(("native-conflict", 0usize)).visible());
        assert!(w.try_find(("native-conflict", 1usize)).is_none());
        w.click("confirm-op", cx);
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
        w.press("escape", cx);
        // The original assignment is back. A later change can still race the device-side check.
        view.update(cx, |studio, cx| {
            studio.live.as_mut().unwrap().update(&mut studio.session, reading(&["razer:A1111", id]));
            assert_eq!(studio.session.native_count(), 2);
            cx.notify();
        });
        w.render_frame(cx);
        w.press("cmd-s", cx);
        assert!(w.try_find(("native-conflict", 0usize)).is_none());
        w.click("confirm-op", cx);
        view.update(cx, |studio, cx| {
            let cmd = studio.live.as_mut().unwrap().test_command.take().unwrap();
            let Cmd::Buttons { slot, changes, keymap: None } = &cmd else { panic!() };
            assert_eq!((*slot, changes.len()), (1, 2));
            assert_eq!(changes[0].was, R::MouseButton { button: 4 });
            assert_eq!(changes[0].action, R::Disabled);
            assert!(changes[1].hypershift);
            assert_eq!(changes[1].action, R::Key { key: neuron_core::Key::E, modifiers: 2 });
            studio.complete_command(id.into(), cmd.clone(), Err("conflict".into()), reading(&[id]), cx);
            assert_eq!(studio.session.native_count(), 2);
            studio.modal = None;
            studio.complete_command(id.into(), cmd, Ok(None), reading(&[id]), cx);
            assert_eq!(studio.session.native_count(), 0);
        });
    });
}

#[gpui_kit::test]
fn native_search_uses_defy_positions_and_the_current_layer_draft(cx: &mut TestAppContext) {
    use super::{Library, native::Value};
    use neuron_core::Key;
    use neuron_devices::defy::KeymapKey;
    with_studio(cx, 940., 660., |view, w, cx| {
        let (first, last) = view.update(cx, |studio, cx| {
            studio.prepare_live();
            let s = &mut studio.session;
            studio.live.as_mut().unwrap().update(s, reading(&["35ef:0012"]));
            s.native = true;
            s.preview_layer(0);
            let last = s.controls().iter().position(|c| c.position == 70).unwrap();
            let first = s.controls().iter().position(|c| c.position == 1).unwrap();
            for index in [last, first] {
                s.select(index);
                s.stage(Value::Key(KeymapKey::Keys { keys: vec![Key::F17] }));
            }
            s.select(0);
            let keys = Library::Keys;
            assert_eq!(keys.results(s, "brouillon f17"), [first, last]);
            assert_eq!(keys.results(s, "touche 71"), [last]);
            assert_eq!(keys.results(s, "e").len(), 1);
            let exact = keys.results(s, "f1")[0];
            assert_eq!(s.native_label(exact), "F1");
            assert_eq!(s.list_name(last), "Touche 71");
            s.preview_layer(1);
            assert!(keys.results(s, "brouillon").is_empty());
            s.preview_layer(0);
            cx.notify();
            (first, last)
        });
        w.render_frame(cx);
        w.click("find-native", cx);
        w.input("f17", cx);
        assert!(w.find(("option", first)).visible());
        w.press("down", cx);
        w.press("enter", cx);
        w.render_frame(cx);
        let studio = view.read(cx);
        let s = &studio.session;
        assert!(studio.list && studio.control_selected(last));
        assert!(w.find(("input", last)).visible());
        assert_eq!(s.active_layer(), 0);
        assert_eq!(s.unit().reading.as_ref().unwrap().active, Some(2));
        assert_eq!(s.native_count(), 2);
        w.press("cmd-f", cx);
        w.input("touche 2", cx);
        w.press("escape", cx);
        assert!(view.read(cx).control_selected(last));
        w.press("cmd-z", cx);
        assert_eq!(Library::Keys.results(&view.read(cx).session, "brouillon"), [last]);
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn native_search_separates_letters_from_labels_and_ranks_filtered_assignments(cx: &mut TestAppContext) {
    use super::{Library, native::Value};
    use neuron_core::{Key, LayerMode};
    use neuron_devices::defy::KeymapKey;
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, reading(&["35ef:0012"]));
            let s = &mut studio.session;
            s.native = true;
            s.preview_layer(0);
            let search = Library::Keys;
            let d = s.controls().iter().position(|c| c.signal == Some(neuron_core::Signal::Key(Key::D))).unwrap();
            assert_eq!(search.results(s, "d"), [d]);
            s.select(d);
            s.stage(Value::Key(KeymapKey::Layer { layer: 2, mode: LayerMode::MoveTo }));
            assert!(search.results(s, "d").is_empty());
            assert!(search.results(s, "brouillon a").is_empty());
            assert_eq!(search.results(s, "aller à"), [d]);
            s.stage(Value::Key(KeymapKey::Keys { keys: vec![Key::from_name("left_gui").unwrap(), Key::D] }));
            assert_eq!(search.results(s, "d"), [d]);
            for (index, key) in [(0, Key::F17), (1, Key::from_name("f1").unwrap())] {
                s.select(index);
                s.stage(Value::Key(KeymapKey::Keys { keys: vec![key] }));
            }
            s.select(0);
            assert_eq!(search.results(s, "f1 brouillon"), [1, 0]);
            cx.notify();
        });
        w.render_frame(cx);
        w.press("cmd-f", cx);
        w.input("brouillon f1", cx);
        w.press("enter", cx);
        assert!(view.read(cx).control_selected(1));
    });
}

#[gpui_kit::test]
fn native_search_finds_split_dpi_and_preserves_a_mouse_preview(cx: &mut TestAppContext) {
    use super::{Library, native::Value, razer::Load, snapshots::razer_buttons};
    use neuron_devices::razer::mapping::Action;
    with_studio(cx, 1060., 680., |view, w, cx| {
        let id = "razer:A1111";
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, reading(&[id]));
            studio.session.native = true;
            studio.select_native_profile(1, cx);
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.try_find("find-native").is_none());
        let index = view.update(cx, |studio, cx| {
            let s = &mut studio.session;
            let Load::Pending(token) = s.native_profiles().unwrap().shown().state else { panic!() };
            s.finish_preview(&id.into(), 3, token, Ok(razer_buttons(3)));
            s.preview_layer(1);
            let index = s.controls().iter().position(|c| c.id.0 == "trigger").unwrap();
            s.select(index);
            s.stage(Value::Button(Action::DpiClutch { x: 1200, y: 2400 }));
            s.select(0);
            assert_eq!(Library::Keys.results(s, "gachette 1200"), [index]);
            cx.notify();
            index
        });
        w.render_frame(cx);
        w.press("cmd-f", cx);
        w.input("2400 dpi brouillon", cx);
        w.click(("option", index), cx);
        let studio = view.read(cx);
        let s = &studio.session;
        assert!(studio.control_selected(index));
        assert_eq!(s.native_number(), Some(3));
        assert_eq!(s.native_profiles().unwrap().active, 1);
        assert_eq!(s.active_layer(), 1);
        assert!(studio.live.as_ref().unwrap().test_command.is_none());
        w.press("enter", cx);
        assert!(view.read(cx).popup.is_some());
    });
}

#[gpui_kit::test]
fn native_search_stops_on_a_pending_keypad_refresh(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, reading(&["1532:02eb"]));
            studio.session.native = true;
            studio.session.select(0);
            cx.notify();
        });
        w.render_frame(cx);
        w.press("cmd-f", cx);
        w.input("touche 2", cx);
        assert!(view.read(cx).switcher.is_some());
        view.update(cx, |studio, cx| studio.inventory_changed(cx));
        w.render_frame(cx);
        w.press("enter", cx);
        let studio = view.read(cx);
        assert_eq!(studio.session.selected, 0);
        assert!(studio.switcher.is_some());
        assert!(!studio.session.native_dirty());
        assert!(studio.live.as_ref().unwrap().test_command.is_none());
        w.press("escape", cx);
        assert!(view.read(cx).switcher.is_none());
        assert!(w.try_find("find-native").is_none());
    });
}

#[gpui_kit::test]
fn defy_key_layers_filter_one_position_and_preview_without_activation(cx: &mut TestAppContext) {
    use super::native::Value;
    use neuron_core::Key;
    use neuron_devices::defy::{KeymapKey as K, TRANSPARENT};
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&["35ef:0012"]);
            inv.devices[0].layer_codes[0][70] = TRANSPARENT;
            inv.layer_names.insert("35ef:0012".into(), [(1, "Écriture".into())].into());
            let s = &mut studio.session;
            studio.live.as_mut().unwrap().update(s, inv);
            s.native = true;
            s.preview_layer(0);
            let index = s.controls().iter().position(|c| c.position == 70).unwrap();
            assert_ne!(index, 70);
            s.select(index);
            s.stage(Value::Key(K::Keys { keys: vec![Key::F17] }));
            s.preview_layer(1);
            s.select(0);
            s.stage(Value::Key(K::Disabled));
            assert_eq!(super::Library::KeyLayers(s.control().position).results(s, "active brouillon"), [1]);
            s.select(index);
            assert_eq!(s.defy_assignment(0, 70), ("F17".into(), true));
            assert!(!s.defy_assignment(1, 70).1);
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        w.click("key-layers", cx);
        w.input("brouillon", cx);
        assert!(w.find(("option", 0usize)).visible());
        assert!(w.try_find(("option", 1usize)).is_none());
        w.press("escape", cx);
        assert_eq!(view.read(cx).session.active_layer(), 1);
        w.press("enter", cx);
        w.press("cmd-shift-l", cx);
        w.input("ecriture f17", cx);
        w.press("enter", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.active_layer(), 0);
        assert_eq!(s.unit().reading.as_ref().unwrap().active, Some(2));
        assert_eq!(s.control().position, 70);
        assert_eq!(s.native_label(s.selected), "F17");
        assert_eq!(s.native_count(), 2);
        w.click("key-layers", cx);
        w.input("active", cx);
        assert!(w.try_find(("option", 0usize)).is_none());
        assert!(w.find(("option", 1usize)).visible());
        w.press("escape", cx);
        w.press("cmd-z", cx);
        w.press("cmd-z", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.defy_assignment(0, 70), ("Transparent".into(), false));
        assert!(!s.native_dirty());
        w.press("enter", cx);
        w.click("key-layers", cx);
        w.click(("option", 1usize), cx);
        let studio = view.read(cx);
        assert_eq!(studio.session.active_layer(), 1);
        assert_eq!(studio.session.control().position, 70);
        assert!(studio.live.as_ref().unwrap().test_command.is_none());
        w.press("escape", cx);
        w.click("neuron", cx);
        w.press("enter", cx);
        assert!(w.try_find("key-layers").is_none());
    });
}

#[gpui_kit::test]
fn defy_key_layers_match_status_and_number_separately_from_assignments(cx: &mut TestAppContext) {
    use super::{Library::KeyLayers, native::Value};
    use neuron_devices::defy::KeymapKey;
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&["35ef:0012"]);
            inv.devices[0].layer_codes[0][70] = KeymapKey::Disabled.code().unwrap();
            inv.devices[0].layer_codes[0][0] = neuron_core::Key::from_name("f12").unwrap().usage();
            inv.layer_names.insert("35ef:0012".into(), [(1, "Brouillon".into()), (2, "Écriture".into())].into());
            let s = &mut studio.session;
            studio.live.as_mut().unwrap().update(s, inv);
            s.native = true;
            s.preview_layer(0);
            s.select(s.controls().iter().position(|c| c.position == 70).unwrap());
            assert_eq!(KeyLayers(70).results(s, "désactivé"), [0]);
            assert!(KeyLayers(70).results(s, "activ").contains(&1));
            assert_eq!(KeyLayers(70).results(s, "active"), [1]);
            assert_eq!(KeyLayers(0).results(s, "couche 2"), [1]);
            assert_eq!(KeyLayers(0).results(s, "F12"), [0]);
            assert!(KeyLayers(0).results(s, "couche 1 couche 2").is_empty());
            assert!(KeyLayers(70).results(s, "couche 1 d").is_empty());
            assert!(KeyLayers(0).results(s, "brouillon").is_empty());
            assert_eq!(KeyLayers(0).results(s, "active couche 2 ecriture"), [1]);
            s.stage(Value::Key(KeymapKey::Transparent));
            assert_eq!(KeyLayers(70).results(s, "brouillon couche 1"), [0]);
            assert!(KeyLayers(70).results(s, "active brouillon").is_empty());
            cx.notify();
        });
        w.render_frame(cx);
        w.press("cmd-z", cx);
        w.press("enter", cx);
        w.click("key-layers", cx);
        w.input("active", cx);
        assert!(w.try_find(("option", 0usize)).is_none());
        w.press("enter", cx);
        let studio = view.read(cx);
        assert_eq!(studio.session.active_layer(), 1);
        assert_eq!(studio.session.control().position, 70);
        assert!(!studio.session.native_dirty());
        assert!(studio.live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn defy_key_layers_reject_a_stale_row_after_an_inventory_event(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let s = &mut studio.session;
            studio.live.as_mut().unwrap().update(s, reading(&["35ef:0012"]));
            s.native = true;
            s.preview_layer(0);
            s.select(0);
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        w.click("key-layers", cx);
        w.input("active", cx);
        assert!(w.find(("option", 1usize)).visible());
        view.update(cx, |studio, cx| {
            studio.inventory_changed(cx);
            // A click can be dispatched before the old rows have been redrawn.
            studio.choose(super::Library::KeyLayers(0), 1, w, cx);
        });
        w.render_frame(cx);
        assert!(w.try_find(("option", 1usize)).is_none());
        w.press("enter", cx);
        let studio = view.read(cx);
        assert!(studio.switcher.is_some() && studio.popup.is_none());
        assert_eq!(studio.session.active_layer(), 0);
        assert!(!studio.session.native_dirty());
        assert!(studio.live.as_ref().unwrap().test_command.is_none());
        w.press("escape", cx);
        assert!(view.read(cx).switcher.is_none());
    });
}

#[gpui_kit::test]
fn defy_key_layers_label_preserved_special_keys_and_missing_readings(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&["35ef:0012"]);
            inv.devices[0].layer_codes[0][..4].copy_from_slice(&[49211, 49153, 17152, 42000]);
            inv.devices[0].layer_codes[1].clear();
            let s = &mut studio.session;
            studio.live.as_mut().unwrap().update(s, inv);
            s.native = true;
            s.preview_layer(0);
            for (i, label) in
                ["Double fonction · 49211", "À usage unique · 49153", "Effet lumineux · 17152", "Spécial · 42000"]
                    .into_iter()
                    .enumerate()
            {
                assert_eq!(s.defy_assignment(0, i), (label.to_owned(), false));
                assert_eq!(s.native_label(i), label);
            }
            s.select(0);
            assert_eq!(s.defy_assignment(1, 0), ("Non lu".into(), false));
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        w.click("key-layers", cx);
        w.input("double fonction", cx);
        assert!(w.find(("option", 0usize)).visible());
        assert!(w.try_find(("option", 1usize)).is_none());
        w.press("cmd-a", cx);
        w.input("non lu", cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).session.active_layer(), 1);
        assert_eq!(view.read(cx).session.native_label(0), "Non lu");
        assert!(!view.read(cx).can_inspect());
        assert!(!view.read(cx).session.native_dirty());
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn defy_activation_and_keymap_edits_use_distinct_numbering(cx: &mut TestAppContext) {
    use neuron_devices::defy::{KeymapKey as K, TRANSPARENT};
    use neuron_runtime::HardwareCommand as Cmd;
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&["35ef:0012"]);
            inv.devices[0].layer_codes[0][0] = TRANSPARENT;
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            studio.session.select(0);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("native", cx);
        w.click("native-layers", cx);
        w.click(("option", 0usize), cx);
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
        w.click("device-settings", cx);
        w.click(("option", 0usize), cx);
        assert!(matches!(view.read(cx).live.as_ref().unwrap().test_command, Some(Cmd::Activate { from: 2, to: 1 })));
        w.press("enter", cx);
        w.click("native-layer-action", cx);
        w.click(("native-mode", 1usize), cx);
        w.click(("native-choice", 1usize), cx);
        w.click("apply", cx);
        w.click("native-layers", cx);
        w.click(("option", 1usize), cx);
        w.press("enter", cx);
        w.click("native-rotate-ccw", cx);
        w.click("apply", cx);
        w.click("save-native", cx);
        w.click("confirm-op", cx);
        let Some(Cmd::Keys(keys)) = &view.read(cx).live.as_ref().unwrap().test_command else { panic!() };
        assert_eq!(keys.len(), 2);
        assert_eq!((keys[0].layer, keys[0].position), (1, 0));
        assert_eq!(keys[0].was, K::Transparent);
        assert_eq!(keys[0].key, K::Layer { layer: 2, mode: neuron_core::LayerMode::Hold });
        assert_eq!(keys[1].layer, 2);
        assert_eq!(keys[1].key, K::Transparent);
    });
}

#[gpui_kit::test]
fn activating_another_slot_keeps_the_edited_button_and_undo_log(cx: &mut TestAppContext) {
    use neuron_runtime::HardwareCommand as Cmd;
    with_studio(cx, 1060., 680., |view, w, cx| {
        let id = "razer:B2222";
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, reading(&[id]));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("native", cx);
        w.click("list", cx);
        view.update(cx, |studio, cx| {
            let s = &mut studio.session;
            s.select(s.controls().iter().position(|c| c.id.0 == "profile_button").unwrap());
            assert!(s.native_editable());
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        w.click("native-circle-slash", cx);
        w.click("apply", cx);
        w.click("device-settings", cx);
        w.click(("option", 1usize), cx);
        view.update(cx, |studio, cx| {
            let command = studio.live.as_mut().unwrap().test_command.take().unwrap();
            assert!(matches!(command, Cmd::Activate { from: 1, to: 3 }));
            let mut inv = reading(&[id]);
            let o = inv.devices[0].onboard.as_mut().unwrap();
            o.active = 3;
            o.buttons = super::snapshots::razer_buttons(3);
            studio.complete_command(id.into(), command, Ok(None), inv, cx);
            let token = studio.live.as_ref().unwrap().preview_token;
            let s = &mut studio.session;
            s.finish_preview(&id.into(), 1, token, Ok(super::snapshots::razer_buttons(1)));
            assert_eq!(s.native_number(), Some(1));
            assert_eq!(s.native_profiles().unwrap().active, 3);
            assert!(!s.can_delete_slot());
            let Some(Cmd::Buttons { slot: 1, changes, keymap: None }) = s.native_save() else { panic!() };
            assert_eq!(changes[0].button, 14);
            cx.notify();
        });
        w.render_frame(cx);
        w.press("cmd-z", cx);
        assert!(view.read(cx).session.can_delete_slot());
        w.click("manage-native", cx);
        w.click("op-pen-line", cx);
        w.input(" bis", cx);
        w.press("enter", cx);
        assert!(
            matches!(&view.read(cx).live.as_ref().unwrap().test_command, Some(Cmd::Rename {slot:1,name}) if name.ends_with("bis"))
        );
    });
}

#[gpui_kit::test]
fn device_rail_and_global_profile_stay_visible_with_independent_drafts(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        let ids = ["razer:A1111", "razer:B2222", "35ef:0012"];
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, reading(&ids));
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.find("profiles").visible());
        assert!(w.find(("unit", 0usize)).visible());
        w.press("enter", cx);
        w.click("kind-circle-slash", cx);
        w.click("apply", cx);
        assert!(view.read(cx).dirty(0));
        w.click("native", cx);
        assert!(w.find("profiles").visible());
        for id in ["manage-profile", "new-profile", "manage-layers", "save"] {
            assert!(w.try_find(id).is_none());
        }
        assert!(w.try_find(("profile", 0usize)).is_none());
        w.click(("unit", 1usize), cx);
        w.click(("layer", 1usize), cx);
        w.press("enter", cx);
        w.click("record-native", cx);
        w.press("shift-r", cx);
        w.click("apply", cx);
        assert_eq!(view.read(cx).session.native_count(), 1);
        w.click(("unit", 2usize), cx);
        assert_eq!(view.read(cx).session.unit().id.0, ids[2]);
        assert_eq!(view.read(cx).session.native_count(), 0);
        w.click(("unit", 1usize), cx);
        w.click("neuron", cx);
        assert!(w.find("profiles").visible());
        assert!(w.find("manage-native").visible());
        assert!(w.find(("unit", 1usize)).visible());
        assert_eq!(view.read(cx).session.layer, 0);
        assert!(view.read(cx).dirty(0));
        w.press("cmd-z", cx);
        assert!(!view.read(cx).dirty(0));
        assert!(view.read(cx).session.native_dirty());
        w.click("native", cx);
        w.click(("unit", 1usize), cx);
        assert_eq!(view.read(cx).session.active_layer(), 1);
        assert_eq!(view.read(cx).session.native_count(), 1);
        w.press("cmd-z", cx);
        assert!(!view.read(cx).session.native_dirty());
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn unavailable_devices_and_empty_libraries_never_cross_workspaces(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, reading(&[]));
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.try_find("native").is_none());
        w.press("cmd-shift-l", cx);
        assert!(view.read(cx).switcher.is_none() && view.read(cx).modal.is_none());
        view.update(cx, |studio, cx| {
            let mut inv = reading(&["razer:A1111", "razer:B2222"]);
            inv.devices[1].asleep = true;
            inv.devices[1].onboard = None;
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("native", cx);
        w.click(("unit", 1usize), cx);
        assert!(view.read(cx).session.native);
        assert!(!view.read(cx).session.native_editable());
        assert!(w.try_find("manage-profile").is_none());
        assert!(w.try_find("manage-native").is_none());
        assert!(w.try_find("device-settings").is_none());
        w.press("cmd-n", cx);
        w.press("cmd-s", cx);
        assert!(view.read(cx).modal.is_none());
        w.click(("unit", 0usize), cx);
        assert!(w.find("native-profiles").visible());
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
        w.click("neuron", cx);
        assert!(w.find("profiles").visible());
    });
}

#[gpui_kit::test]
fn device_search_reveals_the_selected_unit_in_a_long_list(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.session.expand_demo();
            cx.notify();
        });
        w.render_frame(cx);
        w.click("native", cx);
        w.press("cmd-d", cx);
        w.input("Razer 8", cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).session.slot, 14);
        assert!(w.find(("unit", 14usize)).visible());
        w.click("device-settings", cx);
        w.click("rename-device", cx);
        w.input("Partagée", cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).session.unit().name, "Partagée");
        w.click("device-settings", cx);
        w.click("rename-device", cx);
        w.press("cmd-a", cx);
        w.press("backspace", cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).session.unit().name, "Poste 8 · Basilisk V3 Pro");
        w.click("neuron", cx);
        w.click("native", cx);
        assert!(w.find(("unit", 14usize)).visible());
    });
}

#[gpui_kit::test]
fn the_same_signal_is_shared_across_slots_while_hypershift_can_send_another(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        let index = |id: &str, cx: &App| view.read(cx).session.controls().iter().position(|c| c.id.0 == id).unwrap();
        let wheel = index("wheel_click", cx);
        let forward = index("forward", cx);
        assert!(view.read(cx).popup.is_none());
        assert_eq!(view.read(cx).session.visible_label(wheel), "R");
        w.click(("tag", wheel), cx);
        assert!(view.read(cx).popup.is_some());
        w.click("record", cx);
        w.press("q", cx);
        w.click("apply", cx);
        w.click("native-profiles", cx);
        w.click(("option", 1usize), cx);
        let s = &view.read(cx).session;
        assert!(!s.native);
        assert_eq!(s.visible_label(forward), "Q");
        assert_eq!(s.visible_label(wheel), "Clic molette");
        w.click(("layer", 1usize), cx);
        assert_eq!(view.read(cx).session.visible_label(wheel), "M");
        w.click("native", cx);
        assert_eq!(view.read(cx).session.visible_label(wheel), "F14");
        w.click(("tag", wheel), cx);
        w.click("native-keyboard", cx);
        w.input("f13", cx);
        w.click(("choice", 104usize), cx);
        w.click("apply", cx);
        w.click("neuron", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.visible_label(wheel), "Q");
        assert_eq!(s.native_profiles().unwrap().active, 1);
        assert_eq!(s.native_number(), Some(2));
        assert_eq!(s.unit().native_layer, 1);
        let bindings = &s.profile().layers[0].devices[&s.unit().id];
        assert!(!bindings.contains_key(&"wheel_click".into()));
        assert!(bindings.contains_key(&"key:f13".into()));
        assert!(bindings.contains_key(&"key:f14".into()));
        w.click("native", cx);
        w.press("cmd-z", cx);
        w.click("neuron", cx);
        assert_eq!(view.read(cx).session.visible_label(wheel), "M");
        w.click("activity", cx);
        w.click(("tag", wheel), cx);
        assert_eq!(view.read(cx).session.trace.as_ref().unwrap()[3], "M");
        assert!(w.try_find("device-settings").is_none());
        assert!(w.try_find("dpi-up").is_none());
        w.click("done", cx);
        w.press("cmd-z", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.native_number(), Some(1));
        assert_eq!(s.visible_label(wheel), "R");
    });
}

#[gpui_kit::test]
fn switching_targets_keeps_neuron_and_native_layers_independent(cx: &mut TestAppContext) {
    with_studio(cx, 1260., 800., |view, w, cx| {
        w.click("native", cx);
        w.click(("layer", 1usize), cx);
        w.click("layers", cx);
        w.click(("option", 2usize), cx);
        assert!(view.read(cx).session.native);
        w.click(("unit", 1usize), cx);
        w.click("native-layers", cx);
        w.click(("option", 1usize), cx);
        w.click("neuron", cx);
        assert_eq!(view.read(cx).session.layer, 2);
        w.click(("unit", 0usize), cx);
        assert_eq!(view.read(cx).session.unit().native_layer, 1);
        w.click("layers", cx);
        w.click(("option", 0usize), cx);
        w.click(("layer", 0usize), cx);
        w.click("native", cx);
        w.click("activity", cx);
        let t = view.read(cx).session.controls().iter().position(|c| c.id.0 == "trigger").unwrap();
        w.click(("tag", t), cx);
        assert!(view.read(cx).session.held.is_some());
        w.click(("unit", 1usize), cx);
        assert_eq!(view.read(cx).session.layer, 1);
        w.click("release", cx);
        assert_eq!(view.read(cx).session.layer, 0);
        w.click("done", cx);
        assert!(view.read(cx).session.native);
        assert_eq!(view.read(cx).session.unit().native_layer, 1);
    });
}

#[gpui_kit::test]
fn startup_error_offers_retry_without_an_editor_or_a_device_service(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.startup = Some(super::startup::Startup::Error("Le port local est déjà utilisé.".into()));
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.find("retry-start").visible());
        assert!(view.read(cx).live.is_none());
        assert!(view.read(cx).menu.is_none());
    });
}

#[gpui_kit::test]
fn permissions_and_trial_are_separate_from_the_live_editor(cx: &mut TestAppContext) {
    use super::startup::Startup;
    with_studio(cx, 1060., 680., |view, w, cx| {
        for state in [Startup::Monitoring, Startup::Accessibility, Startup::Ready, Startup::Paused] {
            let needs_access = matches!(state, Startup::Monitoring | Startup::Accessibility);
            view.update(cx, |studio, cx| {
                studio.startup = Some(state);
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.find("retry-start").visible());
            if needs_access {
                assert!(w.find("privacy-settings").visible());
            }
            assert!(view.read(cx).live.is_none());
            assert!(view.read(cx).menu.is_none());
        }
    });
}

#[gpui_kit::test]
fn dedicated_controls_select_the_real_model_inputs_and_pause_uses_the_menu(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        let (tx, rx) = async_channel::unbounded();
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let live = studio.live.as_mut().unwrap();
            live.update(&mut studio.session, reading(&["1532:00e8", "1532:0244", "1532:02eb"]));
            live.host = neuron_runtime::changes::HostStatus::Active;
            studio.menu = Some(tx);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("routing-toggle", cx);
        assert!(matches!(rx.try_recv(),Ok(super::background::Event::Menu(id)) if id=="pause"));
        for (n, id) in [(12usize, "side_12"), (6, "plate6_6"), (2, "plate2_2")] {
            w.click(("plate", n), cx);
            let i = view.read(cx).session.controls().iter().position(|c| c.id.0 == id).unwrap();
            w.click((if n == 6 { "tag" } else { "tile" }, i), cx);
            assert_eq!(view.read(cx).session.control().id.0, id);
            assert!(view.read(cx).popup.is_some());
            w.press("escape", cx);
        }
        w.click(("plate", 0usize), cx);
        for (location, id) in [
            ("face", "left_click"),
            ("face", "right_click"),
            ("face", "ring_click"),
            ("tag", "wheel_up"),
            ("tag", "profile_button"),
        ] {
            let i = view.read(cx).session.controls().iter().position(|c| c.id.0 == id).unwrap();
            w.click((location, i), cx);
            assert_eq!(view.read(cx).session.control().id.0, id);
            assert!(view.read(cx).popup.is_some());
            w.press("escape", cx);
        }
        w.click("native", cx);
        w.click(("unit", 1usize), cx);
        assert!(!view.read(cx).session.native);
        w.click(("tile", 0usize), cx);
        assert_eq!(view.read(cx).session.control().id.0, "key_01");
        assert!(view.read(cx).session.can_edit());
        w.press("escape", cx);
        for id in ["wheel_up", "wheel_click", "wheel_down"] {
            let i = view.read(cx).session.controls().iter().position(|c| c.id.0 == id).unwrap();
            for location in ["tile", "detail"] {
                w.click((location, i), cx);
                assert_eq!(view.read(cx).session.control().id.0, id);
                assert!(view.read(cx).popup.is_some());
                w.press("escape", cx);
            }
        }
        w.click(("unit", 2usize), cx);
        w.click("native", cx);
        w.click(("tile", 26usize), cx);
        assert_eq!(view.read(cx).session.control().id.0, "key_27");
        assert!(view.read(cx).session.native_editable());
        w.press("escape", cx);
        w.click("neuron", cx);
        for (unit, controls) in [
            (1usize, &["dpad_up", "dpad_down", "dpad_left", "dpad_right"][..]),
            (2, &["stick_up", "stick_down", "stick_left", "stick_right", "stick_click"]),
        ] {
            w.click(("unit", unit), cx);
            for &id in controls {
                let i = view.read(cx).session.controls().iter().position(|c| c.id.0 == id).unwrap();
                assert!(w.try_find(("tile", i)).is_none());
                w.click(("detail", i), cx);
                assert_eq!(view.read(cx).session.control().id.0, id);
                assert!(view.read(cx).popup.is_some());
                w.press("escape", cx);
            }
        }
    });
}

#[gpui_kit::test]
fn native_mouse_clutch_validates_reopens_and_undoes_only_the_draft(cx: &mut TestAppContext) {
    use super::native::Value;
    use neuron_devices::razer::mapping::Action as R;
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.click("native", cx);
        let open = |w: &mut Window, cx: &mut App| {
            w.press("enter", cx);
            w.click("native-cpu", cx);
            w.click(("native-choice", 6usize), cx);
            assert!(w.find("apply").visible());
        };
        open(w, cx);
        w.press("escape", cx);
        assert!(view.read(cx).picker.is_none());
        assert!(!view.read(cx).session.native_dirty());
        open(w, cx);
        w.press("enter", cx);
        assert!(view.read(cx).picker.is_none());
        let s = &view.read(cx).session;
        assert_eq!(s.native_change(s.selected), Some(&Value::Button(R::DpiClutch { x: 400, y: 400 })));
        w.press("cmd-z", cx);
        open(w, cx);
        let picker = view.read(cx).picker.as_ref().unwrap();
        assert_eq!(picker.clutch.as_ref().unwrap().values(cx), Some((400, 400)));
        for invalid in ["99", "30001", "12a00"] {
            w.press("cmd-a", cx);
            w.input(invalid, cx);
            w.press("enter", cx);
            w.click("apply", cx);
            assert!(view.read(cx).picker.is_some());
            assert!(!view.read(cx).session.native_dirty());
        }
        w.press("cmd-a", cx);
        w.input("1 250", cx);
        w.press("enter", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.native_change(s.selected), Some(&Value::Button(R::DpiClutch { x: 1250, y: 1250 })));
        open(w, cx);
        assert_eq!(view.read(cx).picker.as_ref().unwrap().clutch.as_ref().unwrap().values(cx), Some((1250, 1250)));
        w.input("800", cx);
        w.press("escape", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.native_label(s.selected), "1250 DPI");
        w.press("cmd-z", cx);
        assert!(!view.read(cx).session.native_dirty());
        open(w, cx);
        w.input("0", cx);
        w.click(("native-choice", 8usize), cx);
        w.press("enter", cx);
        let s = &view.read(cx).session;
        assert_eq!(
            s.native_change(s.selected),
            Some(&Value::Button(R::SideScroll { direction: 0x68, interval: 0x14 }))
        );
    });
}

#[gpui_kit::test]
fn native_mouse_clutch_splits_and_links_axes_in_the_draft(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.click("native", cx);
        let open = |w: &mut Window, cx: &mut App| {
            w.press("enter", cx);
            w.click("native-cpu", cx);
            w.click(("native-choice", 6usize), cx);
            assert!(w.find("dpi-axes").visible());
        };
        let label = |cx: &App| {
            let s = &view.read(cx).session;
            s.native_label(s.selected)
        };
        open(w, cx);
        w.input("1250", cx);
        w.click("dpi-axes", cx);
        w.input("99", cx);
        w.press("enter", cx);
        assert!(!view.read(cx).session.native_dirty());
        w.press("cmd-a", cx);
        w.input("925", cx);
        w.click("dpi-axes", cx);
        w.click("dpi-axes", cx);
        w.click("apply", cx);
        assert_eq!(label(cx), "1250 × 925 DPI");
        open(w, cx);
        w.click("dpi-axes", cx);
        w.press("escape", cx);
        assert_eq!(label(cx), "1250 × 925 DPI");
        open(w, cx);
        w.click("dpi-axes", cx);
        w.input("1300", cx);
        w.click("dpi-axes", cx);
        w.click("apply", cx);
        assert_eq!(label(cx), "1300 DPI");
        w.press("cmd-z", cx);
        assert_eq!(label(cx), "1250 × 925 DPI");
        open(w, cx);
        w.click("dpi-axes", cx);
        w.press("enter", cx);
        assert_eq!(label(cx), "1250 DPI");
        w.press("cmd-z", cx);
        assert_eq!(label(cx), "1250 × 925 DPI");
        w.press("cmd-z", cx);
        assert!(!view.read(cx).session.native_dirty());
    });
}

#[gpui_kit::test]
fn native_mouse_keeps_separate_axes_and_repeating_scroll_interval(cx: &mut TestAppContext) {
    use super::native::Value;
    use neuron_devices::razer::mapping::Action as R;
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&["razer:A1111", "1532:02eb"]);
            let buttons = &mut inv.devices[0].onboard.as_mut().unwrap().buttons;
            let trigger = buttons.iter_mut().find(|b| b.button == 15).unwrap();
            trigger.normal = R::DpiClutch { x: 750, y: 925 };
            trigger.hypershift = R::SideScroll { direction: 0x68, interval: 37 };
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            let s = &mut studio.session;
            s.native = true;
            s.selected = s.controls().iter().position(|c| c.id.0 == "trigger").unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        w.click("native-cpu", cx);
        w.click(("native-choice", 6usize), cx);
        w.input("1000", cx);
        w.click("apply", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.native_label(s.selected), "1000 × 925 DPI");
        view.update(cx, |studio, cx| {
            studio.session.preview_layer(1);
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        w.click("native-cpu", cx);
        w.click(("native-choice", 8usize), cx);
        w.click("apply", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.native_change(s.selected), Some(&Value::Button(R::SideScroll { direction: 0x69, interval: 37 })));
        assert_eq!(s.native_count(), 2);
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
        w.click(("unit", 1usize), cx);
        w.press("enter", cx);
        w.click("native-cpu", cx);
        assert!(w.try_find(("native-choice", 3usize)).is_none());
    });
}

#[gpui_kit::test]
fn stored_defy_actions_and_razer_media_use_the_right_firmware_format(cx: &mut TestAppContext) {
    use super::native::Value;
    use neuron_devices::{defy::KeymapKey, razer::mapping::Action};
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.click("native", cx);
        w.press("enter", cx);
        w.click("native-music-2", cx);
        w.click(("native-choice", 0usize), cx);
        w.click("apply", cx);
        let s = &view.read(cx).session;
        assert!(matches!(s.native_change(s.selected), Some(Value::Button(Action::Media { .. }))));
        w.click(("unit", 1usize), cx);
        w.press("enter", cx);
        w.click("native-cpu", cx);
        w.click(("native-choice", 2usize), cx);
        let preview = w.find(("macro-preview", 1usize));
        assert!(preview.visible());
        assert_eq!(preview.label(), Some("⌘ C, ⌘ ⇥, ⌘ V"));
        w.click(("native-choice", 0usize), cx);
        assert!(w.try_find(("macro-preview", 1usize)).is_none());
        assert_eq!(w.find(("superkey-gesture", 4usize)).label(), Some("Double appui puis maintien · Macro 1"));
        w.click(("native-choice", 2usize), cx);
        assert!(w.try_find(("superkey-gesture", 4usize)).is_none());
        w.click("apply", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.native_change(s.selected), Some(&Value::Key(KeymapKey::Macro { number: 1 })));
    });
}

#[gpui_kit::test]
fn defy_superkey_preview_keeps_gesture_positions_and_only_stages_the_number(cx: &mut TestAppContext) {
    use super::native::Value;
    use neuron_devices::defy::{KeymapKey, superkeys};
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.click("native", cx);
        w.click(("unit", 1usize), cx);
        w.press("enter", cx);
        w.click("native-cpu", cx);
        view.update(cx, |studio, cx| {
            let p = studio.picker.as_mut().unwrap();
            let mut stored = super::demo::stored_actions();
            // Fill the scrollable picker with unassigned superkeys after the two demo slots.
            stored.superkeys.extend(superkeys(&format!("{}0", "1 1 1 1 1 0 ".repeat(6))));
            p.stored = Some(Ok(stored));
            let s = &mut studio.session;
            s.units[s.slot].reading.as_mut().unwrap().layers[2].0 = "Navigation".into();
            assert!(p.superkey_preview(0, s, studio.theme).is_none());
            assert!(p.superkey_preview(9, s, studio.theme).is_none());
            cx.notify();
        });
        w.render_frame(cx);
        w.click(("native-choice", 0usize), cx);
        for (i, label) in [
            "Appui · ⌘ C",
            "Maintien · ⌘ V",
            "Appui puis maintien · ⇧ ⌘ V",
            "Double appui · ⌘ X",
            "Double appui puis maintien · Macro 1",
        ]
        .into_iter()
        .enumerate()
        {
            let gesture = w.find(("superkey-gesture", i));
            assert!(gesture.visible());
            assert_eq!(gesture.label(), Some(label));
        }
        assert!(w.find("apply").bounds().bottom() <= w.viewport_size().height - px(20.));
        w.click(("native-choice", 2usize), cx);
        assert_eq!(w.find("superkey-empty").label(), Some("Aucun geste configuré"));
        assert!(w.try_find(("superkey-gesture", 0usize)).is_none());
        w.click(("native-choice", 1usize), cx);
        assert!(w.try_find("superkey-empty").is_none());
        assert_eq!(w.find(("superkey-gesture", 0usize)).label(), Some("Appui · Esc"));
        assert!(w.try_find(("superkey-gesture", 1usize)).is_none());
        assert_eq!(w.find(("superkey-gesture", 3usize)).label(), Some("Double appui · Aller à · 3 · Navigation"));
        assert!(!view.read(cx).session.native_dirty());
        w.click("apply", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.native_change(s.selected), Some(&Value::Key(KeymapKey::Superkey { number: 2 })));
    });
}

#[gpui_kit::test]
fn angled_faces_follow_the_pointer_and_ignore_empty_corners(cx: &mut TestAppContext) {
    use gpui_kit::point;
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio
                .live
                .as_mut()
                .unwrap()
                .update(&mut studio.session, reading(&["1532:00e8", "1532:0244", "1532:02eb"]));
            cx.notify();
        });
        w.render_frame(cx);
        for (n, prefix) in [(2usize, "plate2_"), (6, "plate6_"), (12, "side_")] {
            w.click(("plate", n), cx);
            for number in 1..=n {
                let id = format!("{prefix}{number}");
                let i = view.read(cx).session.controls().iter().position(|c| c.id.0 == id).unwrap();
                w.hover(("tile", i), cx);
                assert_eq!(view.read(cx).hovered, Some(i), "{id}");
            }
        }
        // The gap between strips 2 and 3 falls inside both rectangular layout boxes.
        let five = view.read(cx).session.controls().iter().position(|c| c.id.0 == "side_5").unwrap();
        let tile = ("tile", five);
        let b = w.find(tile).bounds().size;
        w.click_at(tile, point(b.width * 0.5, b.height * 0.94), cx);
        assert!(view.read(cx).popup.is_none());
        assert_eq!(view.read(cx).hovered, None);
        w.click_at(tile, point(b.width * 0.78, b.height * 0.27), cx);
        assert_eq!(view.read(cx).session.control().id.0, "side_5");
        w.press("escape", cx);
        // The lower left of the thumb key is on the paddle, the upper left is outside it.
        w.click(("unit", 1usize), cx);
        w.click("plus", cx);
        let thumb_key = view.read(cx).session.controls().iter().position(|c| c.id.0 == "thumb_key").unwrap();
        w.hover(("tile", thumb_key), cx);
        assert_eq!(view.read(cx).hovered, Some(thumb_key));
        let thumb = ("tile", 19usize);
        let size = w.find(thumb).bounds().size;
        w.click_at(thumb, point(size.width * 0.2, size.height * 0.2), cx);
        assert!(view.read(cx).popup.is_none());
        assert_eq!(view.read(cx).hovered, None);
        w.click_at(thumb, point(size.width * 0.2, size.height * 0.72), cx);
        assert_eq!(view.read(cx).session.control().id.0, "key_20");
        w.press("escape", cx);
        w.click(("unit", 2usize), cx);
        for id in ["hypershift", "keymap_cycle", "profile_cycle"] {
            let i = view.read(cx).session.controls().iter().position(|c| c.id.0 == id).unwrap();
            w.hover(("tile", i), cx);
            assert_eq!(view.read(cx).hovered, Some(i));
        }
        for i in [22usize, 26] {
            let tile = ("tile", i);
            let size = w.find(tile).bounds().size;
            w.click_at(tile, point(size.width * 0.83, size.height * 0.79), cx);
            assert!(view.read(cx).popup.is_none());
            assert_eq!(view.read(cx).hovered, None);
            w.click_at(tile, point(size.width * 0.83, size.height * 0.21), cx);
            assert_eq!(view.read(cx).session.selected, i);
            assert!(view.read(cx).popup.is_some());
            w.press("escape", cx);
        }
    });
}

#[gpui_kit::test]
fn basilisk_thumb_buttons_and_labels_share_controls_across_views(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.click(("plate", 3usize), cx);
        for id in ["trigger", "forward", "back"] {
            let i = view.read(cx).session.controls().iter().position(|c| c.id.0 == id).unwrap();
            for location in ["tile", "tag"] {
                w.hover((location, i), cx);
                assert_eq!(view.read(cx).hovered, Some(i));
                w.click((location, i), cx);
                assert_eq!(view.read(cx).session.control().id.0, id);
                assert!(view.read(cx).popup.is_some());
                w.press("escape", cx);
            }
        }
        w.press("right", cx);
        assert_eq!(view.read(cx).session.control().id.0, "trigger");
        w.press("left", cx);
        w.click(("plate", 0usize), cx);
        assert_eq!(view.read(cx).session.control().id.0, "back");
        for id in ["trigger", "forward", "back", "wheel_up", "wheel_down"] {
            let i = view.read(cx).session.controls().iter().position(|c| c.id.0 == id).unwrap();
            w.click(("tag", i), cx);
            assert_eq!(view.read(cx).session.control().id.0, id);
            w.press("escape", cx);
        }
    });
}

#[gpui_kit::test]
fn regression_wheel_targets_take_priority_over_primary_clicks(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        for zoom in [70, 100, 110] {
            view.update(cx, |s, _| s.zoom = zoom);
            w.render_frame(cx);
            for id in ["tilt_left", "tilt_right", "wheel_click", "wheel_up", "wheel_down"] {
                let i = view.read(cx).session.controls().iter().position(|c| c.id.0 == id).unwrap();
                w.hover(("point", i), cx);
                assert_eq!(view.read(cx).hovered, Some(i), "{id} at {zoom}%");
                w.click(("point", i), cx);
                assert_eq!(view.read(cx).session.control().id.0, id);
                w.press("escape", cx);
            }
        }
        w.click("activity", cx);
        for id in ["tilt_left", "tilt_right"] {
            let i = view.read(cx).session.controls().iter().position(|c| c.id.0 == id).unwrap();
            w.click(("point", i), cx);
            assert_eq!(view.read(cx).session.control().id.0, id);
        }
    });
}

#[gpui_kit::test]
fn regression_defy_overlapping_thumb_boxes_deliver_one_press(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.click("devices", cx);
        w.click(("option", 1usize), cx);
        let index = |p| view.read(cx).session.controls().iter().position(|c| c.position == p).unwrap();
        let (thumb, neighbor) = (index(69), index(66));
        view.update(cx, |s, _| {
            let layer = s.session.profile().layers[1].id.clone();
            s.session.selected = thumb;
            s.session.edit(Some(neuron_core::Action::Layer { mode: neuron_core::LayerMode::Hold, layer }));
        });
        w.click("activity", cx);
        // (600, 549) is on cap 69 and also in the transparent corner of cap 66.
        let key = ("key", neighbor);
        let b = w.find(key).bounds().size;
        let pos = gpui_kit::point(b.width * (14. / 115.), b.height * (108. / 112.));
        w.click_at(key, pos, cx);
        assert_eq!(view.read(cx).session.selected, thumb);
        assert!(view.read(cx).session.held.is_some());
        w.click_at(key, pos, cx);
        assert!(view.read(cx).session.held.is_none());
    });
}

#[gpui_kit::test]
fn naga_search_keeps_preview_until_confirmed_and_follows_the_last_read(cx: &mut TestAppContext) {
    use super::{naga::Area::All, navigation::searchable};
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, _| studio.prepare_live());
        let refresh = |plate, w: &mut Window, cx: &mut App| {
            view.update(cx, |studio, cx| {
                let mut inv = reading(&["1532:00e8"]);
                inv.devices[0].naga_plate_buttons = plate;
                studio.live.as_mut().unwrap().update(&mut studio.session, inv);
                cx.notify();
            });
            w.render_frame(cx);
        };
        refresh(Some(6), w, cx);
        w.click(("plate", 2usize), cx);
        let s = &view.read(cx).session;
        assert!(!s.native);
        let ids = |q| {
            s.naga_results(All, &searchable(q)).into_iter().map(|i| s.controls()[i].id.0.as_str()).collect::<Vec<_>>()
        };
        assert_eq!(ids("aperçu"), ["plate2_1", "plate2_2"]);
        assert_eq!(ids("plaque 2 précédent"), ["plate2_1"]);
        assert_eq!(ids("plaque installée bouton 1"), ["plate6_1"]);
        assert_eq!(ids("plaque 12 bouton 1"), ["side_1"]);
        assert_eq!(ids("plaque 12 bouton").len(), 12);
        assert_eq!(ids("plaque 12 2"), ["side_2"]);
        assert_eq!(ids("bouton 2").len(), 3);
        assert_eq!(ids("plaque").len(), 20);
        assert_eq!(ids("pavé 12").len(), 12);
        assert!(ids("dessus bouton 2").is_empty());
        assert!(ids("plaque 12 installée").is_empty());
        assert!(ids("dessus").contains(&"left_click"));
        w.click("find-native", cx);
        w.click(("naga-filter", 3usize), cx);
        w.press("down", cx);
        w.press("escape", cx);
        assert_eq!(view.read(cx).session.control().id.0, "plate2_1");
        w.press("cmd-f", cx);
        w.input("bouton 1", cx);
        w.click(("naga-filter", 4usize), cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).session.control().id.0, "side_1");
        assert!(!view.read(cx).list);
        refresh(Some(12), w, cx);
        w.press("cmd-f", cx);
        w.input("installée", cx);
        w.press("up", cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).session.control().id.0, "side_12");
        for plate in [Some(0), None] {
            refresh(plate, w, cx);
            let s = &view.read(cx).session;
            assert!(s.naga_results(All, "installee").is_empty());
            assert_eq!(s.naga_results(All, "apercu").len(), 12);
            assert_eq!(s.naga_results(All, "plaque 6").len(), 6);
        }
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn naga_search_preserves_native_drafts_and_distinguishes_duplicate_assignments(cx: &mut TestAppContext) {
    use super::native::Value;
    use neuron_devices::razer::mapping::Action;
    with_studio(cx, 1060., 680., |view, w, cx| {
        let target = view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, reading(&["1532:00e8"]));
            let s = &mut studio.session;
            s.native = true;
            s.preview_layer(1);
            let mut last = 0;
            for id in ["plate2_2", "plate6_3"] {
                last = s.controls().iter().position(|c| c.id.0 == id).unwrap();
                s.select(last);
                s.stage(Value::Button(Action::DpiClutch { x: 1200, y: 2400 }));
            }
            s.select(0);
            cx.notify();
            last
        });
        w.render_frame(cx);
        w.click("list", cx);
        w.press("cmd-f", cx);
        w.input("brouillon 2400", cx);
        w.click(("naga-filter", 3usize), cx);
        w.click(("option", target), cx);
        let studio = view.read(cx);
        assert!(studio.control_selected(target));
        assert!(studio.list);
        assert_eq!(studio.session.active_layer(), 1);
        assert_eq!(studio.session.native_count(), 2);
        w.click("neuron", cx);
        w.press("cmd-f", cx);
        w.input("plaque 6 brouillon", cx);
        assert!(w.find(("option", target)).label().unwrap().contains("Brouillon natif"));
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn naga_plate_refresh_marks_only_the_hardware_and_preserves_the_preview(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |s, _| s.prepare_live());
        let update = |plate: Option<u8>, asleep: bool, connected: bool, w: &mut Window, cx: &mut App| {
            view.update(cx, |s, cx| {
                let mut inv = reading(&["1532:00e8"]);
                inv.devices[0].naga_plate_buttons = plate;
                inv.devices[0].asleep = asleep;
                if !connected {
                    inv.devices.clear();
                }
                s.live.as_mut().unwrap().update(&mut s.session, inv);
                cx.notify();
            });
            w.render_frame(cx);
            let expected = if connected && !asleep { plate } else { None };
            for n in [0usize, 2, 6, 12] {
                let fitted =
                    w.try_find(("plate", n)).is_some_and(|b| b.label().unwrap().starts_with("Plaque installée"));
                assert_eq!(fitted, n != 0 && Some(n as u8) == expected, "plate {n}, expected {expected:?}");
            }
            view.read(cx).session.unit().reading.as_ref().unwrap().status_parts().join(" · ")
        };
        assert!(update(Some(6), false, true, w, cx).contains("Plaque 6 boutons"));
        w.click(("plate", 2usize), cx);
        w.press("right", cx);
        assert!(update(Some(12), false, true, w, cx).contains("Plaque 12 boutons"));
        assert_eq!(view.read(cx).session.control().id.0, "plate2_2");
        assert!(update(Some(0), false, true, w, cx).contains("Aucune plaque"));
        assert!(update(None, false, true, w, cx).contains("Plaque non identifiée"));
        update(Some(2), false, true, w, cx);
        assert!(!update(Some(2), true, true, w, cx).contains("Plaque"));
        update(Some(6), false, true, w, cx);
        assert!(!update(None, false, false, w, cx).contains("Plaque"));
        update(Some(12), false, true, w, cx);
    });
}

#[gpui_kit::test]
fn regression_naga_keys_wrap_within_the_visible_plate(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |s, cx| {
            s.prepare_live();
            s.live.as_mut().unwrap().update(&mut s.session, reading(&["1532:00e8"]));
            cx.notify();
        });
        w.render_frame(cx);
        for (n, prefix) in [(2usize, "plate2_"), (6, "plate6_"), (12, "side_")] {
            w.click(("plate", n), cx);
            for (key, number) in [("left", n), ("right", 1), ("up", n), ("down", 1)] {
                w.press(key, cx);
                assert_eq!(view.read(cx).session.control().id.0, format!("{prefix}{number}"));
            }
            w.click(("plate", 0usize), cx);
            w.press("left", cx);
            assert!(view.read(cx).selected_side().is_none());
        }
    });
}

#[gpui_kit::test]
fn regression_cross_device_undo_restores_a_valid_zoom(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.press("enter", cx);
        w.click("record", cx);
        w.press("shift-e", cx);
        w.click("apply", cx);
        w.click("devices", cx);
        w.click(("option", 1usize), cx);
        for _ in 0..4 {
            w.click("plus", cx);
        }
        assert_eq!(view.read(cx).zoom, 140);
        w.press("cmd-z", cx);
        assert!(view.read(cx).session.unit().kind.is_mouse());
        assert_eq!(view.read(cx).zoom, 100);
        w.click("plus", cx);
        assert_eq!(view.read(cx).zoom, 110);
    });
}

#[gpui_kit::test]
fn regression_naga_overlap_does_not_release_a_held_layer(cx: &mut TestAppContext) {
    use neuron_core::{Action, Layer, LayerMode};
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |s, cx| {
            let mut data = reading(&["1532:00e8"]);
            data.profiles[0].1.layers.push(Layer::new("held", "Held"));
            s.prepare_live();
            s.live.as_mut().unwrap().update(&mut s.session, data);
            s.show_plate(6);
            let session = &mut s.session;
            session.selected = session.controls().iter().position(|c| c.id.0 == "plate6_2").unwrap();
            let layer = session.profile().layers[1].id.clone();
            session.edit(Some(Action::Layer { mode: LayerMode::Hold, layer }));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("activity", cx);
        let tile = ("tile", view.read(cx).session.selected);
        let size = w.find(tile).bounds().size;
        // x=123 on the face of button 2 also falls in the bounding box of button 5.
        let pos = gpui_kit::point(size.width * (11. / 36.), size.height * 0.5);
        w.click_at(tile, pos, cx);
        assert_eq!(view.read(cx).session.control().id.0, "plate6_2");
        assert!(view.read(cx).session.held.is_some());
        w.click_at(tile, pos, cx);
        assert!(view.read(cx).session.held.is_none());
    });
}

#[gpui_kit::test]
fn regression_keyboard_inspector_follows_the_selected_control(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.click(("plate", 3usize), cx);
        let first = view.read(cx).session.selected;
        w.press("tab", cx);
        let next = view.read(cx).session.selected;
        assert_ne!(first, next);
        w.press("shift-tab", cx);
        assert_eq!(first, view.read(cx).session.selected);
        let anchor = w.find(("tag", first)).bounds().center();
        w.press("enter", cx);
        let actual = view.read(cx).popup.unwrap();
        assert!((actual.x - anchor.x).abs() < gpui_kit::px(2.));
        assert!((actual.y - anchor.y).abs() < gpui_kit::px(2.));
    });
}

#[gpui_kit::test]
fn regression_keypad_zoom_keeps_scaling_in_narrow_windows(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |s, cx| {
            s.prepare_live();
            s.live.as_mut().unwrap().update(&mut s.session, reading(&["1532:0244", "1532:02eb"]));
            cx.notify();
        });
        w.render_frame(cx);
        for slot in 0..2usize {
            w.click(("unit", slot), cx);
            let tile = ("tile", 1usize);
            let initial = w.find(tile).bounds().size.width;
            for _ in 0..4 {
                w.click("plus", cx);
            }
            let enlarged = w.find(tile).bounds().size.width;
            assert!((enlarged - initial * 1.4).abs() < gpui_kit::px(2.));
            w.click("reset-zoom", cx);
            assert_eq!(w.find(tile).bounds().size.width, initial);
        }
    });
}

#[gpui_kit::test]
fn assign_multiline_text_preserves_unicode_and_whitespace(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.press("enter", cx);
        w.click("kind-type", cx);
        w.click("apply", cx);
        assert!(view.read(cx).picker.is_some());
        w.input(" Café 🦀", cx);
        w.press("enter", cx);
        w.input("été ", cx);
        w.press("cmd-enter", cx);
        assert!(view.read(cx).picker.is_none());
        let s = &view.read(cx).session;
        let expected = neuron_core::Action::Text { text: " Café 🦀\nété ".into() };
        assert_eq!(s.visible_binding(s.selected), Some(&expected));
        w.press("enter", cx);
        w.click("kind-type", cx);
        w.input("!", cx);
        w.press("escape", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.visible_binding(s.selected), Some(&expected));
        let index = s.selected;
        w.click("activity", cx);
        w.click(("tag", index), cx);
        assert_eq!(view.read(cx).session.trace.as_ref().unwrap()[3], "«  Café 🦀↵été  »");
        w.click("done", cx);
        w.press("cmd-z", cx);
        assert!(!view.read(cx).session.can_undo(false));
    });
}

#[gpui_kit::test]
fn assign_saved_profile_by_id_across_rename_and_removal(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        let inventory = |name: &str| {
            let mut inv = reading(&["razer:B2222"]);
            let mut other = inv.profiles[0].1.clone();
            other.name = name.into();
            inv.originals.insert("p2".into(), other.clone());
            inv.profiles.push(("p2".into(), other));
            inv
        };
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let live = studio.live.as_mut().unwrap();
            live.update(&mut studio.session, inventory("Jeux"));
            live.docs.add(&mut studio.session, "Inédit".into(), false);
            studio.session.select_profile(0);
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        w.click("kind-arrow-left-right", cx);
        assert!(w.try_find(("action", 1usize)).is_none());
        w.input("JEU", cx);
        w.press("enter", cx);
        w.press("enter", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.visible_binding(s.selected), Some(&neuron_core::Action::Profile { profile: "p2".into() }));
        assert_eq!(s.visible_label(s.selected), "Profil · Jeux");
        assert!(view.read(cx).dirty(0));
        view.update(cx, |studio, cx| {
            studio.live.as_mut().unwrap().update(&mut studio.session, inventory("Gaming"));
            cx.notify();
        });
        let s = &view.read(cx).session;
        assert_eq!(s.visible_label(s.selected), "Profil · Gaming");
        view.update(cx, |studio, cx| {
            studio.live.as_mut().unwrap().update(&mut studio.session, reading(&["razer:B2222"]));
            cx.notify();
        });
        let s = &view.read(cx).session;
        assert_eq!(s.visible_label(s.selected), "Profil introuvable · p2");
        w.render_frame(cx);
        w.press("enter", cx);
        w.click("kind-arrow-left-right", cx);
        w.click("apply", cx);
        assert!(view.read(cx).picker.is_some());
        w.press("escape", cx);
        w.press("cmd-z", cx);
        assert!(!view.read(cx).dirty(0));
    });
}

#[gpui_kit::test]
fn profile_target_navigation_filters_accents_and_resets_hidden_choices(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.session.expand_demo();
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        w.click("kind-arrow-left-right", cx);
        w.press("up", cx);
        w.render_frame(cx);
        assert!(w.find(("action", 13usize)).visible());
        w.input("ecri", cx);
        w.click("apply", cx);
        assert!(view.read(cx).picker.is_some());
        w.press("down", cx);
        w.click("apply", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.visible_label(s.selected), "Profil · Écriture");
        assert_eq!(super::defy::action_legend(s.visible_binding(s.selected), &s.visible_label(s.selected)), "Écriture");
        let text = neuron_core::Action::Text { text: "Bonjour".into() };
        assert_eq!(super::defy::action_legend(Some(&text), &s.action_label(&text)), "Bonjour");
    });
}

#[gpui_kit::test]
fn device_command_keeps_target_id_and_never_activates_a_slot(cx: &mut TestAppContext) {
    use neuron_core::{Action, DeviceCommand};
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&["35ef:0012", "razer:A1111", "razer:B2222", "1532:0244", "1532:00ab@1"]);
            inv.device_names.insert("razer:B2222".into(), "Bureau".into());
            inv.devices[2].bluetooth = true;
            inv.devices[2].connection = "068e:00ac".into();
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        w.click("kind-cpu", cx);
        assert!(w.try_find(("target", 3usize)).is_none());
        w.input("BUR basilisk", cx);
        w.press("down", cx);
        w.press("enter", cx);
        assert!(w.try_find(("dpi-step", 0usize)).is_none());
        assert!(w.try_find(("dpi-hold", 0usize)).is_none());
        assert!(w.try_find(("device-profile", 2usize)).is_none());
        w.click(("device-profile", 3usize), cx);
        w.click("apply", cx);
        let s = &view.read(cx).session;
        let expected = Action::Device { device: "razer:B2222".into(), command: DeviceCommand::Profile { profile: 3 } };
        assert_eq!(s.visible_binding(s.selected), Some(&expected));
        assert_eq!(s.visible_label(s.selected), "Création · Bureau");
        assert!(view.read(cx).dirty(0));
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
        view.update(cx, |studio, cx| {
            let mut inv = reading(&["35ef:0012", "razer:A1111"]);
            inv.device_names = studio.session.device_names.clone();
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        // The last reading survives a disconnect, but not a fresh launch.
        assert_eq!(view.read(cx).session.action_label(&expected), "Création · Bureau");
        view.update(cx, |studio, cx| {
            studio.session.units.retain(|u| u.id.0 != "razer:B2222");
            cx.notify();
        });
        assert_eq!(view.read(cx).session.action_label(&expected), "Profil 3 · Appareil déconnecté");
        w.render_frame(cx);
        w.press("enter", cx);
        w.click("kind-cpu", cx);
        w.click("apply", cx);
        assert!(view.read(cx).picker.is_some());
        w.click("change-target", cx);
        w.click(("target", 1usize), cx);
        w.click(("dpi-step", 2usize), cx);
        w.press("escape", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.visible_binding(s.selected), Some(&expected));
        w.press("cmd-z", cx);
        assert!(!view.read(cx).dirty(0));
    });
}

#[gpui_kit::test]
fn device_command_tartarus_actions_preserve_target_and_never_execute_in_tester(cx: &mut TestAppContext) {
    use neuron_core::{Action, DeviceCommand, LocalStick, StickSetting, TartarusAction};
    with_studio(cx, 1060., 680., |view, w, cx| {
        let inventory = || {
            let mut inv = reading(&["razer:B2222", "1532:02eb"]);
            super::snapshots::identify_pad(&mut inv.devices[1]);
            inv
        };
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let s = &mut studio.session;
            studio.live.as_mut().unwrap().update(s, inventory());
            s.selected = s.controls().iter().position(|c| c.id.0 == "forward").unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        w.click("kind-cpu", cx);
        w.input("tartarus", cx);
        w.press("enter", cx);
        assert!(w.find(("profile-step", 1usize)).visible());
        w.click(("pad-tab", 1usize), cx);
        assert!(w.find(("keymap-step", 0usize)).visible());
        w.click(("device-keymap", 3usize), cx);
        view.update(cx, |studio, cx| {
            let mut inv = inventory();
            inv.devices[1].keymaps.as_mut().unwrap().names.retain(|(n, _)| *n != 3);
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        assert!(view.read(cx).picker.is_some());
        assert!(!view.read(cx).dirty(0));
        w.click(("pad-tab", 2usize), cx);
        assert!(w.find(("pad-mode", 3usize)).visible());
        assert!(w.find(("pad-side", 0usize)).visible());
        w.click(("pad-orientation", 2usize), cx);
        w.click("apply", cx);
        let s = &view.read(cx).session;
        let expected =
            |action| Action::Device { device: "razer:TESTPAD".into(), command: DeviceCommand::Tartarus { action } };
        assert_eq!(
            s.visible_binding(s.selected),
            Some(&expected(TartarusAction::Stick { profile: 1, keymap: 2, setting: StickSetting::ToggleOrientation }))
        );
        let index = s.selected;
        w.click("activity", cx);
        view.update(cx, |studio, _| studio.session.select(index));
        let s = &view.read(cx).session;
        assert!(s.trace.as_ref().unwrap()[3].contains("P1 · D2"));
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
        view.update(cx, |studio, cx| studio.switch(Page::Configure, w, cx));
        w.render_frame(cx);
        w.press("enter", cx);
        w.click("kind-cpu", cx);
        assert_eq!(w.find(("pad-tab", 2usize)).selected(), Some(true));
        w.click(("pad-tab", 3usize), cx);
        assert!(w.find(("pad-turn", 4usize)).visible());
        w.click(("pad-route", 2usize), cx);
        w.click("apply", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.visible_binding(index), Some(&expected(TartarusAction::Local { setting: LocalStick::Both })));
        w.press("cmd-z", cx);
        assert!(view.read(cx).session.visible_label(index).contains("P1 · D2"));
    });
}

#[gpui_kit::test]
fn device_command_tartarus_v2_offers_only_reported_profiles(cx: &mut TestAppContext) {
    use neuron_core::{Action, DeviceCommand};
    with_studio(cx, 1060., 680., |view, w, cx| {
        let devices = ["razer:B2222", "1532:0244", "1532:02eb", "1532:00e8"];
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&devices);
            inv.devices[3].asleep = true;
            inv.layer_names.insert("1532:02eb".into(), [(3, "Jeux".into())].into());
            let s = &mut studio.session;
            studio.live.as_mut().unwrap().update(s, inv);
            s.selected = s.controls().iter().position(|c| c.id.0 == "forward").unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        w.click("kind-cpu", cx);
        // The fixed-signal Tartarus Pro and sleeping Naga are not targets.
        assert!(w.find(("target", 1usize)).visible());
        assert!(w.try_find(("target", 2usize)).is_none());
        w.input("tartarus", cx);
        assert!(w.find(("target", 0usize)).visible());
        assert!(w.try_find(("target", 1usize)).is_none());
        w.press("enter", cx);
        for n in 1..=4usize {
            assert!(w.find(("device-profile", n)).visible());
        }
        for id in ["dpi-step", "dpi-hold", "device-mode"] {
            assert!(w.try_find((id, 0usize)).is_none());
        }
        assert!(w.try_find(("device-layer", 1usize)).is_none());
        assert!(w.try_find(("device-macro", 1usize)).is_none());
        w.click(("device-profile", 3usize), cx);
        w.click("apply", cx);
        let s = &view.read(cx).session;
        let expected = Action::Device { device: "1532:02eb".into(), command: DeviceCommand::Profile { profile: 3 } };
        assert_eq!(s.visible_binding(s.selected), Some(&expected));
        assert_eq!(s.visible_label(s.selected), "Jeux · Tartarus V2 Pro");
        let index = s.selected;
        w.click("activity", cx);
        view.update(cx, |studio, _| studio.session.select(index));
        let s = &view.read(cx).session;
        assert_eq!(s.trace.as_ref().unwrap()[3], "Jeux · Tartarus V2 Pro");
        assert_eq!(s.units[2].reading.as_ref().unwrap().active, Some(1));
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());

        // Reopening the assignment after a partial reading must not retarget it by list index.
        view.update(cx, |studio, cx| {
            studio.switch(Page::Configure, w, cx);
            let mut inv = reading(&devices);
            inv.devices[2].onboard.as_mut().unwrap().profiles = vec![1, 2, 4];
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        w.click("kind-cpu", cx);
        assert!(w.try_find(("device-profile", 3usize)).is_none());
        assert!(w.find(("device-profile", 4usize)).visible());
        w.click("apply", cx);
        assert!(view.read(cx).picker.is_some());
        w.press("escape", cx);
        w.press("cmd-z", cx);
        assert!(!view.read(cx).dirty(0));
        view.update(cx, |studio, cx| {
            let mut inv = reading(&devices);
            inv.devices[2].onboard = None;
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        w.click("kind-cpu", cx);
        w.input("tartarus", cx);
        assert!(w.try_find(("target", 0usize)).is_none());
    });
}

#[gpui_kit::test]
fn device_command_dpi_stage_uses_a_number_and_tester_leaves_the_mouse_alone(cx: &mut TestAppContext) {
    use neuron_core::{Action, DeviceCommand};
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.session.select_slot(1);
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        w.click("kind-cpu", cx);
        w.click(("target", 0usize), cx);
        w.click(("dpi-stage", 5usize), cx);
        w.click("apply", cx);
        let s = &view.read(cx).session;
        let index = s.selected;
        assert_eq!(
            s.visible_binding(index),
            Some(&Action::Device { device: super::model::MOUSE.into(), command: DeviceCommand::DpiStage { stage: 5 } })
        );
        w.click("activity", cx);
        view.update(cx, |studio, _| studio.session.select(index));
        let s = &view.read(cx).session;
        assert_eq!(s.trace.as_ref().unwrap()[3], "Palier DPI 5 · Basilisk V3 Pro");
        assert_eq!(s.units[0].reading.as_ref().unwrap().stage, Some(3));
    });
}

#[gpui_kit::test]
fn device_command_held_dpi_validates_and_simulates_locally(cx: &mut TestAppContext) {
    use neuron_core::{Action, DeviceCommand};
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.session.select_slot(1);
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        w.click("kind-cpu", cx);
        w.click(("target", 0usize), cx);
        w.click(("dpi-step", 2usize), cx);
        w.click("apply", cx);
        let s = &view.read(cx).session;
        assert_eq!(
            s.visible_binding(s.selected),
            Some(&Action::Device {
                device: super::model::MOUSE.into(),
                command: DeviceCommand::Dpi { step: neuron_core::DpiStep::Cycle }
            })
        );
        w.press("enter", cx);
        w.click("kind-cpu", cx);
        w.click(("dpi-hold", 0usize), cx);
        w.input("425", cx);
        w.press("enter", cx);
        assert!(view.read(cx).picker.is_some());
        w.press("cmd-a", cx);
        w.input("1x650", cx);
        w.press("enter", cx);
        assert!(view.read(cx).picker.is_some());
        w.press("cmd-a", cx);
        w.input("1\u{202f}650", cx);
        w.press("enter", cx);
        let s = &view.read(cx).session;
        assert_eq!(
            s.visible_binding(s.selected),
            Some(&Action::Device { device: super::model::MOUSE.into(), command: DeviceCommand::DpiHold { dpi: 1650 } })
        );
        let index = s.selected;
        w.click("activity", cx);
        view.update(cx, |studio, _| studio.session.select(index));
        let s = &view.read(cx).session;
        assert!(s.held.is_some());
        assert_eq!(s.trace.as_ref().unwrap()[3], "Maintenir 1650 DPI · Basilisk V3 Pro");
        assert_eq!(s.units[0].reading.as_ref().unwrap().dpi, Some(1600));
        view.update(cx, |studio, _| studio.session.select(index));
        assert!(view.read(cx).session.held.is_none());
    });
}

#[gpui_kit::test]
fn device_command_defy_layers_macros_and_wheel_limits(cx: &mut TestAppContext) {
    use neuron_core::{Action, DeviceCommand, LayerMode, Signal};
    with_studio(cx, 1060., 680., |view, w, cx| {
        let expected = |command| Action::Device { device: super::model::KEYBOARD.into(), command };
        w.press("enter", cx);
        w.click("kind-cpu", cx);
        w.click(("target", 1usize), cx);
        w.click(("device-layer", 2usize), cx);
        w.click("apply", cx);
        let s = &view.read(cx).session;
        assert_eq!(
            s.visible_binding(s.selected),
            Some(&expected(DeviceCommand::Layer { layer: 2, mode: LayerMode::Hold }))
        );
        w.press("enter", cx);
        w.click("kind-cpu", cx);
        w.click(("device-macro", 2usize), cx);
        assert!(w.find(("macro-preview", 2usize)).visible());
        w.click(("device-mode", 1usize), cx);
        w.click("apply", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.visible_binding(s.selected), Some(&expected(DeviceCommand::Macro { number: 2 })));
        w.press("enter", cx);
        w.click("kind-cpu", cx);
        assert!(w.find(("macro-preview", 2usize)).visible());
        w.click("change-target", cx);
        assert!(w.try_find(("macro-preview", 2usize)).is_none());
        w.press("escape", cx);
        view.update(cx, |studio, cx| {
            let s = &mut studio.session;
            s.selected = (0..s.controls().len()).find(|&i| matches!(s.signal(i), Some(Signal::Wheel(_)))).unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        w.click("kind-cpu", cx);
        w.click(("target", 0usize), cx);
        assert!(w.try_find(("dpi-hold", 0usize)).is_none());
        w.click("change-target", cx);
        w.click(("target", 1usize), cx);
        assert!(w.try_find(("device-mode", 0usize)).is_none());
        w.click(("device-layer", 1usize), cx);
        w.click(("device-mode", 2usize), cx);
        w.click("apply", cx);
        let s = &view.read(cx).session;
        assert_eq!(
            s.visible_binding(s.selected),
            Some(&expected(DeviceCommand::Layer { layer: 1, mode: LayerMode::MoveTo }))
        );
    });
}

#[gpui_kit::test]
fn macro_preview_keeps_empty_slots_and_limits_long_sequences(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.press("enter", cx);
        w.click("kind-cpu", cx);
        w.click(("target", 1usize), cx);
        view.update(cx, |studio, cx| {
            let p = studio.picker.as_mut().unwrap();
            // Empty slot, Shift held over A and B, seven single taps, then 50 taps.
            let map = format!("0 6 225 8 4 8 5 7 225 0 {}{}0 0", "8 4 0 ".repeat(7), "8 5 ".repeat(50));
            let macros = neuron_devices::defy::macros(&map);
            p.stored = Some(Ok(neuron_runtime::StoredActions { superkeys: vec![], macros }));
            assert!(p.macro_preview(0, studio.theme).is_none());
            assert!(p.macro_preview(11, studio.theme).is_none());
            cx.notify();
        });
        w.render_frame(cx);
        w.click(("device-macro", 1usize), cx);
        assert_eq!(w.find(("macro-preview", 1usize)).label(), Some("Aucune touche à afficher"));
        w.click(("device-macro", 2usize), cx);
        assert_eq!(w.find(("macro-preview", 2usize)).label(), Some("⇧ A, ⇧ B"));
        w.click(("device-macro", 10usize), cx);
        let preview = w.find(("macro-preview", 10usize)).bounds();
        assert!(w.find(("device-macro", 10usize)).visible());
        assert!(preview.size.height <= px(60.) && preview.size.height > px(30.), "{preview:?}");
        assert!(w.find("apply").bounds().bottom() <= w.viewport_size().height);
        w.click(("device-layer", 1usize), cx);
        assert!(w.try_find(("macro-preview", 10usize)).is_none());
    });
}

#[gpui_kit::test]
fn script_completion_keeps_the_action_draft_until_validation(cx: &mut TestAppContext) {
    let (handle, view) = mount(cx, 1060., 680.);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.press("enter", cx);
        w.click("kind-file-code", cx);
        w.click(("script-prefix", 0usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("completion-menu").visible());
        w.press("escape", cx);
        w.render_frame(cx);
        assert!(w.try_find("completion-menu").is_none());
        assert!(view.read(cx).picker.is_some());
        w.input("hud.text('Été 🎮 ' + event.", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("completion-menu").visible());
        w.input("re", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.press("down", cx);
        w.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(!view.read(cx).session.can_undo(false));
        w.input(")", cx);
        w.press("cmd-enter", cx);
        let s = &view.read(cx).session;
        let code = "neuron.hud.text('Été 🎮 ' + event.release)".into();
        assert_eq!(s.visible_binding(s.selected), Some(&neuron_core::Action::Script { code }));
        w.press("cmd-z", cx);
        assert!(!view.read(cx).session.can_undo(false));
    })
    .unwrap();
}

#[gpui_kit::test]
fn script_completion_in_modules_preserves_surrounding_code(cx: &mut TestAppContext) {
    let (handle, view) = mount(cx, 1060., 680.);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("scripts", cx);
        w.press("cmd-a", cx);
        w.input("export function show() {\n  neuron.hud.te", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("completion-menu").visible());
        w.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.press("cmd-z", cx);
        w.press("cmd-a", cx);
        w.press("cmd-c", cx);
        assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), "export function show() {\n  neuron.hud.te}");
        w.press("cmd-shift-z", cx);
        w.input("('Voilà')\n}", cx);
        w.press("cmd-enter", cx);
        assert!(view.read(cx).modules.dirty(cx));
        w.press("cmd-a", cx);
        w.press("cmd-c", cx);
        let code = cx.read_from_clipboard().and_then(|item| item.text()).unwrap();
        assert_eq!(code, "export function show() {\n  neuron.hud.text('Voilà')\n}");
        w.press("cmd-s", cx);
        assert!(!view.read(cx).modules.dirty(cx));
        w.input("neuron.p", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("completion-menu").visible());
        w.input(";", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.try_find("completion-menu").is_none());
        w.press("backspace", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("completion-menu").visible());
    })
    .unwrap();
}

#[gpui_kit::test]
fn script_picker_checks_syntax_and_simulates_without_executing(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.press("enter", cx);
        w.click("kind-file-code", cx);
        w.input("   ", cx);
        w.click("apply", cx);
        assert!(view.read(cx).picker.is_some());
        w.press("cmd-a", cx);
        w.input("const x =", cx);
        w.press("cmd-enter", cx);
        assert!(view.read(cx).picker.is_some());
        assert!(!view.read(cx).session.can_undo(false));
        w.press("cmd-a", cx);
        w.input("// Précision", cx);
        w.press("enter", cx);
        w.click(("script-prefix", 2usize), cx);
        w.input("precision(event)", cx);
        w.press("cmd-f", cx);
        assert!(view.read(cx).picker.as_ref().unwrap().searching_script(cx));
        w.press("escape", cx);
        assert!(!view.read(cx).picker.as_ref().unwrap().searching_script(cx));
        w.press("cmd-enter", cx);
        assert!(view.read(cx).picker.is_none());
        let s = &view.read(cx).session;
        let index = s.selected;
        let expected = neuron_core::Action::Script { code: "// Précision\nprecision.precision(event)".into() };
        assert_eq!(s.visible_binding(index), Some(&expected));
        assert_eq!(s.visible_label(index), "Script · Précision");
        assert_eq!(super::defy::action_legend(Some(&expected), &s.visible_label(index)), "Précision");
        w.click("activity", cx);
        w.click(("tag", index), cx);
        let s = &view.read(cx).session;
        assert_eq!(s.trace.as_ref().unwrap()[3], "Script · Précision");
        assert!(s.held.is_none());
        w.click("done", cx);
        w.press("cmd-z", cx);
        assert!(!view.read(cx).session.can_undo(false));
    });
}

#[gpui_kit::test]
fn script_edit_preserves_saved_code_and_draft_history(cx: &mut TestAppContext) {
    use neuron_core::Action;
    with_studio(cx, 1060., 680., |view, w, cx| {
        let old = Action::Script { code: "  chars.next(event, \"éèêë\")\n  ".into() };
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&["razer:B2222"]);
            inv.profiles[0].1.layers[0] =
                neuron_core::Layer::new("base", "Base").bind("razer:B2222", "button:4", old.clone());
            inv.originals = inv.profiles.iter().cloned().collect();
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        let s = &view.read(cx).session;
        let index = s.selected;
        assert_eq!(s.visible_label(index), "Script · chars.next");
        w.press("enter", cx);
        w.click("kind-file-code", cx);
        w.click("apply", cx);
        assert_eq!(view.read(cx).session.visible_binding(index), Some(&old));
        assert!(!view.read(cx).dirty(0));
        w.press("enter", cx);
        w.click("kind-file-code", cx);
        w.press("cmd-a", cx);
        w.input("return 42", cx);
        w.press("escape", cx);
        assert_eq!(view.read(cx).session.visible_binding(index), Some(&old));
        w.press("enter", cx);
        w.click("kind-file-code", cx);
        w.press("cmd-a", cx);
        w.click(("script-prefix", 0usize), cx);
        w.input("hud.text(event.input)", cx);
        w.click("apply", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.visible_binding(index), Some(&Action::Script { code: "neuron.hud.text(event.input)".into() }));
        assert!(view.read(cx).dirty(0));
        w.press("cmd-z", cx);
        assert_eq!(view.read(cx).session.visible_binding(index), Some(&old));
        assert!(!view.read(cx).dirty(0));
    });
}

#[gpui_kit::test]
fn global_shortcuts_capture_scope_and_save_independently_of_native_drafts(cx: &mut TestAppContext) {
    use neuron_core::{Action, Key, Modifiers, Trigger};
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.click("native", cx);
        w.press("enter", cx);
        w.click("native-circle-slash", cx);
        w.click("apply", cx);
        let selected = view.read(cx).session.selected;
        w.click("shortcuts", cx);
        w.click("shortcut-add", cx);
        w.click("shortcut-capture", cx);
        assert!(view.read(cx).recording());
        w.press("escape", cx);
        assert!(!view.read(cx).recording());
        w.click("shortcut-capture", cx);
        w.press("shift-e", cx);
        w.click("apply", cx);
        assert_eq!(view.read(cx).shortcut_edit().unwrap().combo, Some((Key::E, Modifiers::SHIFT)));
        w.click("shortcut-profiles", cx);
        w.click(("scope", 0usize), cx);
        w.click(("scope", 1usize), cx);
        w.click("shortcut-back", cx);
        w.click("shortcut-devices", cx);
        w.click(("scope", 1usize), cx);
        w.click("shortcut-back", cx);
        w.click("shortcut-action", cx);
        w.click("shortcut-type", cx);
        w.input("Bonjour", cx);
        w.press("cmd-enter", cx);
        assert_eq!(view.read(cx).demo_shortcuts.shortcuts.len(), 2);
        w.click("shortcut-save", cx);
        let studio = view.read(cx);
        let item = &studio.demo_shortcuts.shortcuts[2];
        assert_eq!(item.key, Key::E);
        assert_eq!(item.modifiers, Modifiers::SHIFT);
        assert_eq!(item.on, Trigger::Press);
        assert_eq!(item.action, Action::Text { text: "Bonjour".into() });
        assert_eq!(item.profiles, Some(vec!["Bureau".into(), "Création".into()]));
        assert_eq!(item.devices, Some(vec![studio.session.units[1].id.clone()]));
        w.press("escape", cx);
        let s = &view.read(cx).session;
        assert!(s.native && s.native_dirty());
        assert_eq!(s.selected, selected);
        assert!(!s.can_undo(false));
        w.click("shortcuts", cx);
        w.input("bonjour", cx);
        assert!(w.try_find(("shortcut", 0usize)).is_none());
        w.click(("shortcut", 2usize), cx);
        w.click(("shortcut-on", 1usize), cx);
        w.click("shortcut-save", cx);
        let item = &view.read(cx).demo_shortcuts.shortcuts[2];
        assert_eq!(item.on, Trigger::Release);
        assert_eq!(item.modifiers, Modifiers::NONE);
        w.click(("shortcut", 2usize), cx);
        w.click("shortcut-remove", cx);
        w.press("escape", cx);
        assert_eq!(view.read(cx).demo_shortcuts.shortcuts.len(), 3);
        w.click("shortcut-remove", cx);
        w.click("shortcut-save", cx);
        assert_eq!(view.read(cx).demo_shortcuts.shortcuts.len(), 2);
    });
}

#[gpui_kit::test]
fn global_shortcuts_search_every_selected_profile_and_device(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, _| {
            studio.session.device_names.insert("razer:PRIVATE".into(), "Atelier".into());
            studio.session.units[0].reading.as_mut().unwrap().status = super::live::State::Disconnected;
            let item = &mut studio.demo_shortcuts.shortcuts[1];
            item.profiles = Some(vec!["Gaming".into(), "Création".into(), "missing-profile".into()]);
            item.devices = Some(vec![
                studio.session.units[0].id.clone(),
                studio.session.units[1].id.clone(),
                neuron_core::DeviceId("razer:PRIVATE".into()),
                neuron_core::DeviceId("razer:UNKNOWN".into()),
            ]);
        });
        w.click("shortcuts", cx);
        let compact = w.find(("shortcut", 1usize));
        assert!(compact.label().unwrap().ends_with("3 profils  ·  4 appareils"));
        for (query, found) in [
            ("missing-profile", false),
            ("private", false),
            ("unknown", false),
            ("atelier deconnecte", true),
            ("profil indisponible deconnecte", true),
            ("3 profils", true),
            ("gaming basilisk", true),
            ("creation f13", false),
            ("DEFY creation double", true),
        ] {
            w.press("cmd-a", cx);
            w.input(query, cx);
            w.render_frame(cx);
            assert!(w.try_find(("shortcut", 0usize)).is_none(), "{query}");
            assert_eq!(w.try_find(("shortcut", 1usize)).is_some(), found, "{query}");
        }
        let expanded = w.find(("shortcut", 1usize));
        let label = expanded.label().unwrap();
        assert!(label.contains("Gaming, Création, Profil indisponible"));
        assert!(label.contains("Basilisk V3 Pro (déconnecté), Defy, Atelier (déconnecté), Appareil déconnecté"));
        w.click(("shortcut", 1usize), cx);
        w.click("shortcut-devices", cx);
        assert_eq!(w.find(("scope", 2usize)).label(), Some("Atelier (déconnecté)"));
        w.click("shortcut-back", cx);
        w.click(("shortcut-on", 1usize), cx);
        w.click("shortcut-save", cx);
        let items = &view.read(cx).demo_shortcuts.shortcuts;
        assert_eq!(items[0].on, neuron_core::Trigger::Press);
        assert_eq!(items[1].on, neuron_core::Trigger::Release);
    });
}

#[gpui_kit::test]
fn global_shortcuts_held_escape_only_closes_the_picker(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.click("shortcuts", cx);
        w.click("shortcut-add", cx);
        w.click(("shortcut-on", 2usize), cx);
        w.click("shortcut-capture", cx);
        assert!(view.read(cx).recording());
        hold_key("escape", w, cx);
        assert!(view.read(cx).picker.is_none());
        assert_eq!(view.read(cx).shortcut_edit().unwrap().on, neuron_core::Trigger::Double);
        w.click("shortcuts-close", cx);
        assert!(view.read(cx).shortcut_edit().is_none());
        assert!(view.read(cx).shortcuts.is_some());
    });
}

#[gpui_kit::test]
fn global_shortcuts_conflicts_and_holds_are_checked_before_saving(cx: &mut TestAppContext) {
    use neuron_core::{Key, Trigger};
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.click("shortcuts", cx);
        w.click(("shortcut", 0usize), cx);
        w.click(("shortcut-on", 2usize), cx);
        w.press("cmd-s", cx);
        assert!(view.read(cx).shortcut_edit().is_some());
        assert_eq!(view.read(cx).demo_shortcuts.shortcuts[0].on, Trigger::Press);
        w.click("shortcut-action", cx);
        assert!(w.try_find(("mode", 1usize)).is_none());
        w.press("escape", cx);
        w.press("escape", cx);
        w.click("shortcut-add", cx);
        w.click(("shortcut-on", 2usize), cx);
        w.click("shortcut-key", cx);
        assert!(w.try_find(("mod", 0usize)).is_none());
        w.input("maj", cx);
        w.click(("choice", Key::LEFT_SHIFT.usage() as usize), cx);
        w.click("apply", cx);
        w.click("shortcut-action", cx);
        w.click("shortcut-music-2", cx);
        w.click(("action", 0usize), cx);
        w.click("apply", cx);
        w.click("shortcut-save", cx);
        assert_eq!(view.read(cx).demo_shortcuts.shortcuts.len(), 2);
        assert!(view.read(cx).shortcut_edit().is_some());
        w.click("shortcut-devices", cx);
        w.click(("scope", 0usize), cx);
        w.click("shortcut-back", cx);
        w.press("cmd-s", cx);
        let item = &view.read(cx).demo_shortcuts.shortcuts[2];
        assert_eq!(item.on, Trigger::Double);
        assert_eq!(item.key, Key::LEFT_SHIFT);
    });
}

#[gpui_kit::test]
fn global_shortcuts_work_without_a_device_or_profile(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.session.profiles.clear();
            studio.session.saved_profiles.clear();
            studio.session.units.clear();
            studio.demo_shortcuts.shortcuts.clear();
            cx.notify();
        });
        w.render_frame(cx);
        w.click("shortcuts", cx);
        w.click("shortcut-add", cx);
        w.click("shortcut-capture", cx);
        w.press("e", cx);
        w.click("apply", cx);
        w.click("shortcut-action", cx);
        for id in ["shortcut-arrow-left-right", "shortcut-layers", "shortcut-cpu"] {
            w.click(id, cx);
            w.press("escape", cx);
        }
        w.click("shortcut-file-code", cx);
        w.input("if (", cx);
        w.click("apply", cx);
        assert!(view.read(cx).picker.is_some());
        w.press("escape", cx);
        w.click("shortcut-keyboard", cx);
        w.input("f13", cx);
        w.click(("choice", 104usize), cx);
        w.click("apply", cx);
        w.click("shortcut-save", cx);
        assert_eq!(
            view.read(cx).demo_shortcuts.shortcuts[0].action,
            neuron_core::Action::keys(&[neuron_core::Key(104)])
        );
    });
}

#[gpui_kit::test]
fn global_shortcuts_save_to_an_isolated_catalogue_and_protect_external_edits(cx: &mut TestAppContext) {
    use std::fs;
    let dir = std::env::temp_dir().join(format!(
        "neuron-shortcuts-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let (tx, _rx) = async_channel::unbounded();
    let app = super::background::engine(dir.clone(), tx, Default::default(), Default::default());
    let config = neuron_io::config::Config::new(dir.clone());
    let (window, view) = mount(cx, 1060., 680.);
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |studio, cx| {
            studio.start_live(app.reader(), w, cx);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("shortcuts", cx);
        w.click("shortcut-add", cx);
        w.click("shortcut-capture", cx);
        w.press("shift-e", cx);
        w.click("apply", cx);
        w.click("shortcut-action", cx);
        w.click("shortcut-circle-slash", cx);
        assert!(config.load_shortcuts().unwrap().shortcuts.is_empty());
        w.click("shortcut-save", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let saved = config.load_shortcuts().unwrap();
    assert_eq!(saved.shortcuts.len(), 1);
    assert_eq!(saved, app.routing.shortcuts().unwrap());
    assert!(!app.routing.running());
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.click(("shortcut", 0usize), cx);
        w.click(("shortcut-on", 1usize), cx);
        app.routing.save_shortcuts(Default::default()).unwrap();
        w.click("shortcut-save", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(config.load_shortcuts().unwrap().shortcuts.is_empty());
    cx.update_window(window, |_, w, cx| {
        assert!(view.read(cx).shortcut_edit().is_some());
        w.press("escape", cx);
        w.press("escape", cx);
        fs::write(dir.join("shortcuts.json"), "broken").unwrap();
        let (events, _rx) = async_channel::unbounded();
        let other = super::background::engine(dir.clone(), events, Default::default(), Default::default());
        view.update(cx, |studio, _| studio.live.as_mut().unwrap().reader = Some(other.reader()));
        w.click("shortcuts", cx);
        assert!(w.try_find("shortcut-add").is_none());
        assert_eq!(fs::read_to_string(dir.join("shortcuts.json")).unwrap(), "broken");
    })
    .unwrap();
    fs::remove_dir_all(dir).unwrap();
}

#[gpui_kit::test]
fn script_library_keeps_drafts_between_modules_and_checks_before_saving(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.click("scripts", cx);
        assert_eq!(view.read(cx).modules.name(), "precision");
        w.click("module-new", cx);
        for invalid in ["../other", "neuron", "return", "Promise", "Math", "JSON", "Precision"] {
            w.press("cmd-a", cx);
            w.input(invalid, cx);
            w.press("enter", cx);
            assert!(view.read(cx).modal.is_some());
        }
        w.press("cmd-a", cx);
        w.input("tools", cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).modules.name(), "tools");
        w.press("cmd-a", cx);
        w.input("export const item =", cx);
        w.press("cmd-s", cx);
        assert_eq!(view.read(cx).modules.demo_names(), ["precision"]);
        w.click(("module", 1usize), cx);
        w.press("cmd-a", cx);
        w.click(("module-example", 1usize), cx);
        w.click("sliders-horizontal", cx);
        assert!(view.read(cx).modules.dirty(cx));
        w.click("scripts", cx);
        w.click("undo-2", cx);
        w.click("confirm-op", cx);
        assert!(view.read(cx).modules.dirty(cx));
        w.click(("module", 0usize), cx);
        w.press("cmd-s", cx);
        assert_eq!(view.read(cx).modules.demo_names(), ["precision"]);
        w.press("cmd-a", cx);
        w.input("throw new Error('inert'); export function hello() {}", cx);
        w.press("cmd-enter", cx);
        assert!(view.read(cx).modules.dirty(cx));
        w.click("module-save", cx);
        assert!(!view.read(cx).modules.dirty(cx));
        assert_eq!(view.read(cx).modules.demo_names(), ["tools", "precision"]);
        w.click("trash", cx);
        w.press("escape", cx);
        assert_eq!(view.read(cx).modules.name(), "tools");
        w.click("trash", cx);
        w.click("confirm-op", cx);
        assert_eq!(view.read(cx).modules.demo_names(), ["precision"]);
        w.click("trash", cx);
        w.click("confirm-op", cx);
        w.click("sliders-horizontal", cx);
        w.click("scripts", cx);
        assert!(view.read(cx).modules.demo_names().is_empty());
        assert!(w.find("module-new").visible());
    });
}

#[gpui_kit::test]
fn script_library_writes_only_explicitly_and_rejects_stale_saves_and_deletes(cx: &mut TestAppContext) {
    use std::fs;
    let dir = std::env::temp_dir().join(format!(
        "neuron-modules-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let config = neuron_io::config::Config::new(dir.clone());
    config.save_settings(&neuron_io::config::Settings { paused: true, ..Default::default() }).unwrap();
    let (events, _rx) = async_channel::unbounded();
    let app = super::background::engine(dir.clone(), events, Default::default(), Default::default());
    let (window, view) = mount(cx, 1060., 680.);
    let step = |cx: &mut TestAppContext, action: &dyn Fn(&mut Window, &mut App)| {
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            action(w, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    step(cx, &|w, cx| {
        view.update(cx, |studio, cx| {
            studio.start_live(app.reader(), w, cx);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("scripts", cx);
    });
    let code = "export const version = 1;";
    step(cx, &|w, cx| {
        w.press("cmd-n", cx);
        w.input("helpers", cx);
        w.click("confirm-op", cx);
        w.press("cmd-a", cx);
        w.input(code, cx);
        w.click("module-check", cx);
        assert!(config.load_scripts().unwrap().is_empty());
        w.press("cmd-s", cx);
    });
    assert_eq!(config.read_script("helpers").unwrap(), code);
    step(cx, &|w, cx| {
        w.press("cmd-a", cx);
        w.input("export const version = 2;", cx);
        w.click("module-save", cx);
    });
    assert_eq!(config.read_script("helpers").unwrap(), "export const version = 2;");
    step(cx, &|w, cx| w.press("cmd-r", cx));
    step(cx, &|w, cx| {
        // Refreshing unchanged files retains the editor's undo history.
        w.press("cmd-z", cx);
        assert!(view.read(cx).modules.dirty(cx));
        w.press("cmd-shift-z", cx);
        assert!(!view.read(cx).modules.dirty(cx));
    });
    config.save_script("helpers", "// external").unwrap();
    step(cx, &|w, cx| {
        w.press("cmd-a", cx);
        w.input(code, cx);
        w.press("cmd-s", cx);
    });
    step(cx, &|w, cx| {
        assert!(
            matches!(&view.read(cx).modal, Some(super::editor::Op::Error(e)) if e.contains("Abandonner le brouillon"))
        );
        w.press("escape", cx);
        assert!(view.read(cx).modules.dirty(cx));
        view.update(cx, |studio, cx| assert!(!studio.allow_close(w, cx)));
        w.render_frame(cx);
        w.click("cancel-op", cx);
        w.click("trash", cx);
        w.click("confirm-op", cx);
    });
    assert_eq!(config.read_script("helpers").unwrap(), "// external");
    step(cx, &|w, cx| {
        assert!(matches!(view.read(cx).modal, Some(super::editor::Op::Error(_))));
        w.press("escape", cx);
        w.click("undo-2", cx);
        w.click("confirm-op", cx);
    });
    step(cx, &|w, cx| {
        assert!(!view.read(cx).modules.dirty(cx));
        w.click("trash", cx);
        w.click("confirm-op", cx);
    });
    let deleted = app.routing.change_script_if_current("helpers", code, Some(code)).unwrap_err();
    assert!(deleted.contains("supprimé") && deleted.contains("Abandonner le brouillon"));
    assert!(config.load_scripts().unwrap().is_empty());
    assert!(app.routing.paused());
    assert!(!app.routing.running());
    fs::remove_dir_all(dir).unwrap();
}

#[gpui_kit::test]
fn script_console_can_copy_and_clear_without_disturbing_a_draft(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.click("scripts", cx);
        // One keystroke is a single undo step, regardless of editor grouping.
        w.input("x", cx);
        assert!(view.read(cx).modules.dirty(cx));
        let focus = w.focused(cx);
        let output = view.read(cx).modules.console.clone();
        output.push("one", false);
        output.push("second\nline", true);
        w.click("script-console", cx);
        assert_eq!(w.focused(cx), focus, "toggle");
        w.click(("console-copy", 1usize), cx);
        assert_eq!(w.focused(cx), focus, "copy");
        assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("second\nline"));
        w.click("eraser", cx);
        assert_eq!(w.focused(cx), focus, "clear");
        assert!(w.try_find(("console-copy", 0usize)).is_none());
        assert!(view.read(cx).modules.dirty(cx));
        w.press("cmd-z", cx);
        assert!(!view.read(cx).modules.dirty(cx));
        w.click("trash", cx);
        w.click("confirm-op", cx);
        assert!(view.read(cx).modules.demo_names().is_empty());
        output.push("shortcut", false);
        w.click("script-console", cx);
        w.click("script-console", cx);
        assert!(w.find(("console-copy", 2usize)).visible());
    });
}

#[gpui_kit::test]
fn module_preview_runs_the_unsaved_draft_without_touching_live_errors(cx: &mut TestAppContext) {
    let (window, view) = mount(cx, 1060., 680.);
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.click("scripts", cx);
        w.click("module-new", cx);
        w.input("messages", cx);
        w.press("enter", cx);
        view.update(cx, |studio, _| {
            studio.modules.runtime_error = Some("live".into());
        });
        w.click("module-check", cx);
        assert!(!view.read(cx).modules.console_open);
        w.click("module-preview", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.click(("console-copy", 0usize), cx);
        assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("HUD · Bonjour"));
        w.click("module-call", cx);
        w.press("cmd-a", cx);
        w.input("messages.absente(event)", cx);
        w.press("enter", cx);
        w.click(("module", 1usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        let library = &view.read(cx).modules;
        assert_eq!(library.name(), "precision");
        assert!(library.dirty(cx));
        assert_eq!(library.demo_names(), ["precision"]);
        assert_eq!(library.runtime_error.as_deref(), Some("live"));
        w.click(("console-copy", 3usize), cx);
        let message = cx.read_from_clipboard().and_then(|item| item.text()).unwrap();
        assert!(message.contains("messages.js") && message.contains("not a function"), "{message}");
    })
    .unwrap();
}

#[gpui_kit::test]
fn automatic_switching_in_demo_keeps_preview_and_activation_independent(cx: &mut TestAppContext) {
    use neuron_io::config::{OnStart, OnStop, Switching};
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.click("native-profiles", cx);
        w.click(("option", 1usize), cx);
        w.click("device-settings", cx);
        w.click("automatic-switching", cx);
        w.click(("routing-start", 2usize), cx);
        w.press("escape", cx);
        assert_eq!(view.read(cx).session.unit().switching, Switching::default());

        w.click("device-settings", cx);
        w.click("automatic-switching", cx);
        w.press("up", cx);
        w.press("right", cx);
        w.press("down", cx);
        w.press("enter", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.unit().switching, Switching { start: OnStart::Profile(2), stop: OnStop::Keep });
        assert_eq!(s.native_number(), Some(2));
        assert_eq!(s.native_profiles().unwrap().active, 1);

        w.click(("unit", 1usize), cx);
        w.click("device-settings", cx);
        assert!(w.find("automatic-switching").visible());
        w.click("automatic-switching", cx);
        assert!(w.find("confirm-op").visible());
        w.click(("routing-start", 10usize), cx);
        w.click(("routing-stop", 3usize), cx);
        w.click("confirm-op", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.unit().switching, Switching { start: OnStart::Profile(10), stop: OnStop::Profile(3) });
        assert_eq!(s.native_number(), Some(1));
        assert_eq!(s.unit().reading.as_ref().unwrap().active, Some(1));
        assert_eq!(s.units[0].switching.start, OnStart::Profile(2));
    });
}

#[gpui_kit::test]
fn automatic_switching_keeps_the_choices_after_a_failed_save(cx: &mut TestAppContext) {
    use super::editor::Op;
    use neuron_io::config::{OnStart, OnStop};
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, reading(&["razer:A1111"]));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("device-settings", cx);
        w.click("automatic-switching", cx);
        let studio = view.read(cx);
        let Some(Op::Automatic(draft)) = &studio.modal else { panic!() };
        assert!(!draft.hint(&studio.session, false).contains("rétablit"));
        w.click(("routing-start", 3usize), cx);
        w.click(("routing-stop", 5usize), cx);
        w.click("confirm-op", cx);
        let studio = view.read(cx);
        let Some(Op::Automatic(draft)) = &studio.modal else { panic!() };
        assert!(draft.error.is_some());
        assert_eq!(draft.rule.start, OnStart::Profile(3));
        assert_eq!(draft.rule.stop, OnStop::Profile(5));
        assert_eq!(studio.session.unit().switching, Default::default());
        w.press("escape", cx);
    });
}

#[gpui_kit::test]
fn automatic_switching_saves_only_the_selected_unit_and_preserves_a_missing_slot(cx: &mut TestAppContext) {
    use neuron_io::config::{Config, OnStart, OnStop, Settings, Switching};
    let dir = std::env::temp_dir().join(format!(
        "neuron-switching-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let config = Config::new(dir.clone());
    let mut settings = Settings { paused: true, ..Default::default() };
    let other = Switching { start: OnStart::Profile(1), stop: OnStop::Keep };
    let saved = Switching { start: OnStart::Profile(4), stop: OnStop::Previous };
    settings.units.met("razer:A1111", "1532:00ab", Some(1));
    settings.units.met("razer:B2222", "1532:00ab", Some(2));
    settings.devices.insert("razer:A1111".into(), other);
    settings.devices.insert("razer:B2222".into(), saved);
    settings.devices.insert("1532:00ab".into(), other);
    settings.units.met("razer:C3333", "1532:00aa", None);
    settings.devices.insert("1532:00aa".into(), other);
    config.save_settings(&settings).unwrap();
    let (events, _rx) = async_channel::unbounded();
    let app = super::background::engine(dir.clone(), events, Default::default(), Default::default());
    assert!(app.routing.set_device_switching("1532:00ab", saved).is_err());
    assert!(app.routing.set_device_switching("1532:00ab@2", saved).is_err());
    assert_eq!(app.reader().cached().switching["razer:C3333"], other);
    app.routing.set_device_switching("razer:C3333", Switching::default()).unwrap();
    settings.devices.remove("1532:00aa");
    assert_eq!(app.reader().cached().switching, settings.devices);
    let inventory = || {
        let cached = app.reader().cached();
        let mut inv = reading(&["razer:A1111", "razer:B2222"]);
        inv.switching = cached.switching;
        inv.units = cached.units;
        inv
    };
    let (window, view) = mount(cx, 1060., 680.);
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let live = studio.live.as_mut().unwrap();
            live.reader = Some(app.reader());
            live.update(&mut studio.session, inventory());
            cx.notify();
        });
        w.render_frame(cx);
        w.click(("unit", 1usize), cx);
        view.update(cx, |studio, cx| {
            let s = &mut studio.session;
            studio.live.as_mut().unwrap().docs.change(s, |s| s.profiles[0].name = "Draft".into());
            s.native = true;
            s.selected = s.controls().iter().position(|c| c.id.0 == "back").unwrap();
            s.stage(super::native::Value::Button(neuron_devices::razer::mapping::Action::Disabled));
            s.native = false;
            cx.notify();
        });
        w.render_frame(cx);
        w.click("device-settings", cx);
        w.click("automatic-switching", cx);
        let studio = view.read(cx);
        let Some(super::editor::Op::Automatic(draft)) = &studio.modal else { panic!() };
        assert!(draft.hint(&studio.session, false).contains("connexion partagée"));
        assert!(w.find("missing-start").visible());
        assert!(w.try_find(("routing-start", 2usize)).is_none());
        w.click(("routing-stop", 5usize), cx);
        assert_eq!(config.load_settings().devices, settings.devices);
        w.click("confirm-op", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let changed = Switching { start: OnStart::Profile(4), stop: OnStop::Profile(5) };
    assert_eq!(config.load_settings().devices["razer:B2222"], changed);
    cx.update_window(window, |_, w, cx| {
        assert_eq!(view.read(cx).session.unit().switching, changed);
        // Tests skip the live reader. Replay its cache merge with the same synthetic devices.
        view.update(cx, |studio, cx| {
            studio.live.as_mut().unwrap().update(&mut studio.session, inventory());
            cx.notify();
        });
        let studio = view.read(cx);
        assert_eq!(studio.session.unit().switching, changed);
        assert_eq!(studio.session.native_profiles().unwrap().active, 1);
        assert!(studio.dirty(0) && studio.session.native_dirty());
        assert_eq!(studio.session.profiles[0].name, "Draft");
        assert_eq!(studio.session.native_count(), 1);
        assert!(studio.live.as_ref().unwrap().test_command.is_none());
        w.render_frame(cx);
        w.click("device-settings", cx);
        w.click("automatic-switching", cx);
        w.click(("routing-start", 0usize), cx);
        w.click("routing-previous", cx);
        w.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    settings.devices.remove("razer:B2222");
    assert_eq!(config.load_settings().devices, settings.devices);
    assert_eq!(app.routing.device_switching(), config.load_settings().devices);
    assert!(app.routing.paused() && !app.routing.running());
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui_kit::test]
fn application_links_move_only_on_confirm_and_leave_drafts_and_pause_intact(cx: &mut TestAppContext) {
    use neuron_io::config::{AppProfile, Config, Settings};
    let dir = std::env::temp_dir().join(format!(
        "neuron-apps-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let config = Config::new(dir.clone());
    let mut settings = Settings { paused: true, ..Default::default() };
    settings.applications.insert("app.mail".into(), AppProfile { name: "Mail".into(), profile: "default".into() });
    config.save_settings(&settings).unwrap();
    let (events, _rx) = async_channel::unbounded();
    let app = super::background::engine(dir.clone(), events, Default::default(), Default::default());
    let office = app.routing.create_profile("Office").unwrap();
    let (window, view) = mount(cx, 1060., 680.);
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |studio, cx| {
            studio.start_live(app.reader(), w, cx);
            let live = studio.live.as_mut().unwrap();
            live.update(&mut studio.session, reading(&["razer:B2222"]));
            live.busy = true; // An inventory scan started before the dialog opened.
            live.docs.change(&mut studio.session, |s| s.profiles[0].name = "Draft".into());
            cx.notify();
        });
        w.render_frame(cx);
        w.click("profiles", cx);
        w.click("manage-profile", cx);
        w.click("link-applications", cx);
        w.click(("application", 0usize), cx);
        w.press("escape", cx);
        assert_eq!(config.load_settings().applications, settings.applications);
        w.click("profiles", cx);
        w.click("manage-profile", cx);
        w.click("link-applications", cx);
        w.press("space", cx);
        w.press("space", cx);
        w.press("enter", cx);
        assert!(view.read(cx).modal.is_some());
        w.press("down", cx);
        w.press("space", cx);
        w.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(config.load_settings().applications["app.mail"].profile, office);
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert!(view.read(cx).live.as_ref().unwrap().next_read == Some(super::live::InventoryRead::Cached));
        assert!(view.read(cx).dirty(0));
        assert_eq!(view.read(cx).session.profile().name, "Draft");
        w.click("profiles", cx);
        w.click("manage-profile", cx);
        w.click("link-applications", cx);
        w.click(("application", 0usize), cx);
        w.click("confirm-op", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(config.load_settings().applications.is_empty());
    cx.update_window(window, |_, _, cx| {
        view.update(cx, |studio, cx| {
            assert!(studio.live.as_ref().unwrap().docs.epoch > 0);
            studio.finish_inventory(0, app.reader().profile_store(), reading(&["razer:STALE"]), cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, _, cx| {
        let studio = view.read(cx);
        let live = studio.live.as_ref().unwrap();
        assert!(!live.busy && live.next_read.is_none());
        assert!(studio.session.units.iter().all(|u| u.id.0 != "razer:STALE"));
        assert_eq!(studio.session.profile().name, "Draft");
        assert!(studio.session.saved_profiles.contains_key("default"));
    })
    .unwrap();
    assert!(app.routing.paused() && !app.routing.running());
    assert_eq!(app.routing.snapshot().active.as_deref(), Some("default"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui_kit::test]
fn preferences_keep_the_draft_and_share_the_quick_theme(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.click("native", cx);
        w.press("enter", cx);
        w.click("native-circle-slash", cx);
        w.click("apply", cx);
        assert!(view.read(cx).session.native_dirty());
        w.click("preferences", cx);
        w.press("enter", cx);
        assert!(!view.read(cx).preferences.light);
        w.click(("appearance", 1usize), cx);
        w.click("notice-profile", cx);
        w.press("down", cx);
        w.press("space", cx);
        w.press("escape", cx);
        let p = &view.read(cx).preferences;
        assert!(p.light && p.profiles && p.layers);
        w.click("moon", cx);
        w.press("cmd-,", cx);
        assert!(w.find("notice-layer").visible());
        w.press("up", cx);
        w.press("enter", cx);
        w.click("x", cx);
        let p = &view.read(cx).preferences;
        assert!(!p.light && p.profiles && !p.layers);
        assert!(view.read(cx).session.native_dirty());
    });
}

#[gpui_kit::test]
fn preferences_restore_focus_to_the_script_field_that_opened_them(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.click("scripts", cx);
        w.input("x", cx);
        let editor = w.focused(cx).unwrap();
        w.press("cmd-,", cx);
        assert!(w.find("notice-profile").visible());
        w.press("space", cx);
        assert!(!view.read(cx).preferences.light);
        w.press("escape", cx);
        assert_eq!(w.focused(cx), Some(editor));
        w.press("cmd-z", cx);
        assert!(!view.read(cx).modules.dirty(cx));

        w.click("module-call", cx);
        w.press("cmd-,", cx);
        w.click("x", cx);
        assert!(view.read(cx).modules.call_focused(w, cx));
    });
}

#[gpui_kit::test]
fn inventory_waits_for_the_editor_then_merges_the_latest_cache_once(cx: &mut TestAppContext) {
    use super::{
        background::Event,
        live::{InventoryRead, State},
    };
    let dir = std::env::temp_dir().join(format!(
        "neuron-inventory-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let (events, _rx) = async_channel::unbounded();
    let app = super::background::engine(dir.clone(), events, Default::default(), Default::default());
    let (menu, updates) = async_channel::unbounded();
    let (window, view) = mount(cx, 1060., 680.);
    let mouse = "razer:B2222";
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |studio, cx| {
            studio.start_live(app.reader(), w, cx);
            studio.menu = Some(menu.clone());
            let live = studio.live.as_mut().unwrap();
            let s = &mut studio.session;
            live.update(s, reading(&["35ef:0012", mouse, "1532:00e8", "1532:0244", "1532:02eb"]));
            s.select_slot(1);
            live.docs.change(s, |s| s.profiles[0].name = "Draft".into());
            s.native = true;
            s.selected = s.controls().iter().position(|c| c.id.0 == "back").unwrap();
            s.stage(super::native::Value::Button(neuron_devices::razer::mapping::Action::Disabled));
            live.busy = true;
            cx.notify();
        });
        w.render_frame(cx);
        w.press("cmd-d", cx);
        view.update(cx, |studio, cx| {
            assert!(studio.switcher.is_some());
            // A scan started before the device chooser opened, and finishes while it is open.
            studio.finish_inventory(0, app.reader().profile_store(), reading(&["razer:STALE"]), cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, w, cx| {
        let studio = view.read(cx);
        let live = studio.live.as_ref().unwrap();
        assert!(live.next_read == Some(InventoryRead::Cached));
        assert_eq!(live.test_scans, 1); // Initial request only.
        assert_eq!(studio.session.units.len(), 5);
        assert!(studio.session.device_ready());
        assert!(updates.is_empty());
        // The isolated reader has no connected devices. Its latest catalogue must win.
        app.routing.create_profile("Latest").unwrap();
        w.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, w, cx| {
        let studio = view.read(cx);
        assert!(studio.live.as_ref().unwrap().next_read.is_none());
        assert!(matches!(updates.try_recv(), Ok(Event::Inventory)));
        assert!(updates.is_empty());
        let s = &studio.session;
        assert_eq!(s.units.len(), 5);
        assert!(s.units.iter().all(|u| u.reading.as_ref().unwrap().status == State::Disconnected));
        assert_eq!(s.unit().id.0, mouse);
        assert_eq!(s.profile().name, "Draft");
        assert!(s.native_dirty() && studio.dirty(s.profile));
        assert!(s.profiles.iter().any(|p| p.name == "Latest"));
        w.press("cmd-,", cx);
        view.update(cx, |studio, cx| {
            for _ in 0..10 {
                studio.inventory_changed(cx);
            }
        });
    })
    .unwrap();
    cx.run_until_parked();
    assert!(updates.is_empty());
    cx.update_window(window, |_, w, cx| w.press("escape", cx)).unwrap();
    cx.run_until_parked();
    assert!(matches!(updates.try_recv(), Ok(Event::Inventory)));
    assert!(updates.is_empty());
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |studio, _| {
            let live = studio.live.as_mut().unwrap();
            assert_eq!(live.test_scans, 1); // Neither overlay requested another scan.
            live.busy = true;
        });
        w.press("cmd-r", cx);
        w.press("cmd-r", cx);
        view.update(cx, |studio, cx| {
            studio.inventory_changed(cx);
            let live = studio.live.as_ref().unwrap();
            assert_eq!(live.test_scans, 1);
            assert!(live.next_read == Some(InventoryRead::Scan));
            studio.finish_inventory(0, app.reader().profile_store(), reading(&["razer:STALE"]), cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, _, cx| {
        let live = view.read(cx).live.as_ref().unwrap();
        assert_eq!(live.test_scans, 2);
        assert!(live.next_read.is_none());
    })
    .unwrap();
    assert!(updates.is_empty());
    assert!(!app.routing.running());
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui_kit::test]
fn configuration_backup_retries_without_saving_a_draft_or_starting_routing(cx: &mut TestAppContext) {
    use neuron_io::config::{Config, Settings};
    let dir = std::env::temp_dir().join(format!(
        "neuron-backup-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let config = Config::new(dir.clone());
    config.save_settings(&Settings { paused: true, ..Default::default() }).unwrap();
    let (events, _rx) = async_channel::unbounded();
    let app = super::background::engine(dir.clone(), events, Default::default(), Default::default());
    let saved = config.load_profile("default").unwrap();
    let (window, view) = mount(cx, 1060., 680.);
    let backups = dir.join("backups");
    std::fs::write(&backups, b"do not replace").unwrap();
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |studio, cx| {
            studio.start_live(app.reader(), w, cx);
            let live = studio.live.as_mut().unwrap();
            live.update(&mut studio.session, app.reader().cached());
            live.docs.change(&mut studio.session, |s| s.profiles[0].name = "Draft".into());
            cx.notify();
        });
        w.render_frame(cx);
        w.press("cmd-,", cx);
        assert!(w.find("config-backup").visible());
        w.press("up", cx);
        w.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(std::fs::read(&backups).unwrap(), b"do not replace");
    std::fs::remove_file(&backups).unwrap();
    cx.update_window(window, |_, w, cx| {
        assert!(matches!(view.read(cx).preferences.backup, Some(Err(_))));
        w.render_frame(cx);
        w.click("config-backup", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, w, cx| {
        let studio = view.read(cx);
        let path = studio.preferences.backup.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(path.parent(), Some(backups.as_path()));
        assert_eq!(Config::new(path).load_profile("default").unwrap(), saved);
        assert_eq!(studio.session.profile().name, "Draft");
        assert!(studio.dirty(0) && !studio.is_saving());
        w.press("escape", cx);
        w.press("cmd-,", cx);
        assert!(view.read(cx).preferences.backup.is_none());
    })
    .unwrap();
    assert_eq!(config.load_profile("default").unwrap(), saved);
    assert!(app.routing.paused() && !app.routing.running());
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui_kit::test]
fn via_search_selects_positions_on_the_displayed_layer_without_editing(cx: &mut TestAppContext) {
    use super::{Library::ViaKeys, snapshots::keyboard_inventory, standard_keyboard::via::sample};
    with_studio(cx, 980., 620., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = keyboard_inventory();
            inv.devices[2].name = "NuPhy Air75 V2".into();
            inv.devices[2].keyboard_transport = Some(neuron_io::scan::KeyboardTransport::Usb);
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            studio.session.select_slot(2);
            let mut snapshot = sample();
            snapshot.map.layers[0][15] = 0x13; // Insert and P both send P.
            snapshot.map.layers[7][15] = 0x5264;
            snapshot.map.layers[7][14] = 0;
            studio.via_preview_mut().unwrap().set(Ok(snapshot));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("native", cx);
        let selected = |cx: &App| view.read(cx).session.via_preview().unwrap().selected;
        {
            let s = &view.read(cx).session;
            assert_eq!(ViaKeys.results(s, "").len(), 84);
            assert_eq!(ViaKeys.results(s, "P"), [14, 41]);
            assert_eq!(ViaKeys.results(s, "insert"), [14]);
            assert_eq!(ViaKeys.results(s, "ins p"), [14]);
            assert!(ViaKeys.results(s, "ins e").is_empty());
            assert_eq!(ViaKeys.results(s, "MO(1)"), [79]);
            assert_eq!(ViaKeys.results(s, "mo"), [79]);
            assert!(ViaKeys.results(s, "to").is_empty());
            assert_eq!(ViaKeys.results(s, "pgup"), [30]);
            assert_eq!(ViaKeys.results(s, "maintenir 1"), [79]);
            assert_eq!(ViaKeys.results(s, "commande droite"), [78]);
            assert_eq!(ViaKeys.results(s, "f1")[0], 1);
            assert!(ViaKeys.results(s, "TG(4)").is_empty());
        }
        w.press("cmd-f", cx);
        w.input("p", cx);
        assert_eq!(w.find(("option", 14usize)).label(), Some("INSERT · P"));
        assert_eq!(w.find(("option", 41usize)).label(), Some("P · P"));
        w.press("down", cx);
        w.press("enter", cx);
        assert_eq!(selected(cx), Some(41));
        assert!(view.read(cx).modal.is_none());
        w.click("search", cx);
        w.input("ins", cx);
        w.click(("option", 14usize), cx);
        assert_eq!(selected(cx), Some(14));
        assert!(view.read(cx).modal.is_none());
        w.press("cmd-shift-l", cx);
        w.click(("option", 7usize), cx);
        w.press("cmd-f", cx);
        w.input("tg", cx);
        assert_eq!(w.find(("option", 14usize)).label(), Some("INSERT · TG(4) · Basculer"));
        w.press("escape", cx);
        assert_eq!(selected(cx), Some(14));
        {
            let s = &view.read(cx).session;
            assert_eq!(ViaKeys.results(s, "heriter").len(), 82);
            assert_eq!(ViaKeys.results(s, "aucune"), [15]);
            assert_eq!(ViaKeys.results(s, "basculer"), [14]);
            assert_eq!(ViaKeys.results(s, "p"), [41]);
        }
        w.press("cmd-f", cx);
        w.input("aucune", cx);
        view.update(cx, |studio, cx| studio.inventory_changed(cx));
        w.render_frame(cx);
        w.press("enter", cx);
        assert_eq!(selected(cx), Some(14));
        assert!(view.read(cx).switcher.is_some());
        w.press("escape", cx);
        let studio = view.read(cx);
        assert!(studio.via_mode() && studio.modal.is_none());
        assert_eq!(studio.session.via_preview().unwrap().layer, 7);
        assert!(studio.live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn via_layers_compare_one_physical_position_without_activating_or_editing(cx: &mut TestAppContext) {
    use super::{Library::ViaLayers, snapshots::keyboard_inventory, standard_keyboard::via::sample};
    with_studio(cx, 980., 620., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = keyboard_inventory();
            inv.devices[2].name = "NuPhy Air75 V2".into();
            inv.devices[2].keyboard_transport = Some(neuron_io::scan::KeyboardTransport::Usb);
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            studio.session.select_slot(2);
            let mut snapshot = sample();
            // Insert and P both send P on layer 0.
            for (layer, code) in [0x13, 0x5227, 0, 1, 0x5266, 0x5287, 1, 0x14].into_iter().enumerate() {
                snapshot.map.layers[layer][15] = code;
            }
            // The former Q signal is still present at P. Delete, to the right of Insert, sends D.
            snapshot.map.layers[3][2 * neuron_devices::via::COLS + 10] = 0x14;
            snapshot.map.layers[3][14] = 0x07;
            studio.via_preview_mut().unwrap().set(Ok(snapshot));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("native", cx);
        w.click("native-layers", cx);
        assert_eq!(w.find(("option", 0usize)).label(), Some("Couche 0"));
        w.press("escape", cx);
        w.press("cmd-f", cx);
        w.input("insert", cx);
        w.press("enter", cx);
        w.click("native-layers", cx);
        assert_eq!(w.find(("option", 0usize)).label(), Some("Couche 0 · P"));
        assert_eq!(w.find(("option", 1usize)).label(), Some("Couche 1 · MO(7) · Maintenir"));
        assert_eq!(w.find(("option", 2usize)).label(), Some("Couche 2 · Aucune"));
        assert_eq!(w.find(("option", 3usize)).label(), Some("Couche 3 · ▽ Hériter"));
        {
            let s = &view.read(cx).session;
            let search = ViaLayers(14);
            assert_eq!(search.results(s, "heriter"), [3, 6]);
            assert_eq!(search.results(s, "osl"), [5]);
            assert!(search.results(s, "to").is_empty());
            assert_eq!(search.results(s, "p"), [0]);
            assert_eq!(search.results(s, "TG(6)"), [4]);
            assert_eq!(search.results(s, "7"), [7]);
            // Layers 1 and 5 point to layer 7, but neither row is layer 7.
            assert_eq!(search.results(s, "Couche 7"), [7]);
            assert_eq!(search.results(s, "couche 0 p"), [0]);
            assert_eq!(search.results(s, "couche 1 MO(7)"), [1]);
            assert_eq!(search.results(s, "hériter couche 6"), [6]);
            assert_eq!(search.results(s, "osl couche 5"), [5]);
            assert!(search.results(s, "couche 7 mo").is_empty());
            assert!(search.results(s, "couche 1 couche 7").is_empty());
            assert!(search.results(s, "couche 8").is_empty());
            assert!(search.results(s, "brouillon").is_empty());
        }
        w.input("maintenir", cx);
        w.press("escape", cx);
        assert_eq!(view.read(cx).session.via_preview().unwrap().layer, 0);
        w.press("cmd-shift-l", cx);
        w.input("couche 7", cx);
        w.press("enter", cx);
        assert_eq!(w.find(("via-slot", 14usize)).selected(), Some(true));
        assert_eq!(w.find(("via-slot", 14usize)).label(), Some("INSERT · VIA 7 → Q"));
        assert!(view.read(cx).modal.is_none());
        w.press("escape", cx);
        assert!(!view.read(cx).via_mode());
        assert_eq!(view.read(cx).session.control().id.0, "key:q");
        w.click("native-layers", cx);
        assert_eq!(w.find(("option", 7usize)).selected(), Some(true));
        w.click(("option", 3usize), cx);
        assert_eq!(w.find(("via-position", 14usize)).selected(), Some(true));
        w.press("up", cx);
        assert_eq!(w.find(("via-position", 41usize)).selected(), Some(false));
        w.press("enter", cx);
        w.press("cmd-k", cx);
        assert!(view.read(cx).popup.is_none() && view.read(cx).picker.is_none());
        w.press("right", cx);
        assert_eq!(w.find(("via-position", 15usize)).selected(), Some(true));
        w.click(("via-position", 14usize), cx);
        w.press("escape", cx);
        w.press("escape", cx);
        w.press("cmd-shift-l", cx);
        w.input("p", cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).session.control().id.0, "key:p");
        w.click("native", cx);
        assert_eq!(w.find(("via-slot", 14usize)).selected(), Some(true));
        assert_eq!(w.find(("via-slot", 41usize)).selected(), Some(false));
        w.click("native-layers", cx);
        w.input("7", cx);
        view.update(cx, |studio, cx| studio.inventory_changed(cx));
        w.render_frame(cx);
        w.press("enter", cx);
        assert!(view.read(cx).switcher.is_some());
        w.press("escape", cx);
        let studio = view.read(cx);
        assert_eq!(studio.session.via_preview().unwrap().layer, 0);
        assert!(studio.modal.is_none() && !studio.is_saving());
        assert!(studio.live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn via_sources_follow_the_selected_switch_and_share_only_explicit_signals(cx: &mut TestAppContext) {
    use super::{Key, Library::ViaSources, snapshots::keyboard_inventory, standard_keyboard::via::sample};
    with_studio(cx, 980., 620., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = keyboard_inventory();
            inv.devices[2].name = "NuPhy Air75 V2".into();
            inv.devices[2].keyboard_transport = Some(neuron_io::scan::KeyboardTransport::Usb);
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            studio.session.select_slot(2);
            let mut snapshot = sample();
            snapshot.map.layers[0][15] = 0x13; // Insert sends P.
            snapshot.map.layers[1][15] = 0;
            snapshot.map.layers[2][15] = 0x5227;
            snapshot.map.layers[7][14] = 0x13; // Delete sends P.
            studio.via_preview_mut().unwrap().set(Ok(snapshot));
            cx.notify();
        });
        w.render_frame(cx);
        let key = Key(0x13);
        let insert = ("via-position", 14usize);
        let original = ("via-position", 41usize);
        let delete = ("via-position", 15usize);
        {
            let s = &view.read(cx).session;
            assert_eq!(s.via_sources(key), [(0, 14), (0, 41), (7, 15)]);
            for code in [0, 1, 0x5227, 0x7e0b] {
                assert!(s.via_sources(Key(code)).is_empty());
            }
            assert_eq!(ViaSources(key).results(s, "P"), [1]);
            assert_eq!(ViaSources(key).results(s, "7 del"), [2]);
            assert_eq!(ViaSources(key).results(s, "Couche 7"), [2]);
            assert!(s.via_source_matches(0, 7, "f7"));
            assert!(!s.via_source_matches(0, 7, "couche 7"));
        }
        w.click("activity", cx);
        w.click(insert, cx);
        assert!(view.read(cx).session.trace.is_some());
        assert_eq!(w.find(insert).selected(), Some(true));
        assert_eq!(w.find(original).selected(), Some(true));
        w.click("done", cx);
        w.click(insert, cx);
        assert_eq!(w.find(insert).selected(), Some(true));
        assert_eq!(w.find(original).selected(), Some(false));
        assert_eq!(w.find("via-sources").label(), Some("Affectation partagée · 3 positions VIA"));
        w.click("via-sources", cx);
        assert_eq!(w.find(("option", 0usize)).label(), Some("Couche 0 · INSERT"));
        assert_eq!(w.find(("option", 0usize)).selected(), Some(true));
        w.click(("option", 1usize), cx);
        assert_eq!(w.find(insert).selected(), Some(false));
        assert_eq!(w.find(original).selected(), Some(true));
        w.press("enter", cx);
        w.click("via-sources", cx);
        w.input("7", cx);
        w.press("enter", cx);
        assert_eq!(w.find(delete).selected(), Some(true));
        assert!(view.read(cx).popup.is_none() && view.read(cx).modal.is_none());
        assert_eq!(view.read(cx).session.control().id.0, "key:p");
        w.press("enter", cx);
        w.click("via-sources", cx);
        w.press("escape", cx);
        assert_eq!(w.find(delete).selected(), Some(true));
        w.press("enter", cx);
        w.click("via-sources", cx);
        w.input("ins", cx);
        view.update(cx, |studio, cx| studio.inventory_changed(cx));
        w.render_frame(cx);
        w.press("enter", cx);
        assert!(view.read(cx).switcher.is_some());
        w.press("escape", cx);
        assert_eq!(view.read(cx).session.via_preview().unwrap().layer, 7);
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
        view.update(cx, |studio, _| {
            studio.via_preview_mut().unwrap().set(Ok(sample()));
            assert_eq!(studio.session.via_sources(key), [(0, 41)]);
            studio.via_preview_mut().unwrap().invalidate();
            assert!(studio.session.via_sources(key).is_empty());
        });
    });
}

#[gpui_kit::test]
fn via_workspace_separates_physical_keys_from_shared_neuron_signals(cx: &mut TestAppContext) {
    use super::{editor::Op, snapshots::keyboard_inventory, standard_keyboard::via::sample};
    with_studio(cx, 980., 620., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, keyboard_inventory());
            studio.session.select_slot(2);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("native", cx);
        assert!(matches!(view.read(cx).modal, Some(Op::Error(_))));
        w.press("escape", cx);
        let wired = || {
            let mut inv = keyboard_inventory();
            inv.devices[2].name = "NuPhy Air75 V2".into();
            inv.devices[2].keyboard_transport = Some(neuron_io::scan::KeyboardTransport::Usb);
            inv
        };
        view.update(cx, |studio, cx| {
            studio.live.as_mut().unwrap().update(&mut studio.session, wired());
            let mut snapshot = sample();
            snapshot.map.layers[0][15] = 0x13;
            snapshot.map.layers[7][15] = 0x14; // Same physical position, Q on layer 7.
            studio.via_preview_mut().unwrap().set(Ok(snapshot));
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(w.find("via-diagram").selected(), Some(true));
        for position in [14usize, 41] {
            let key = ("via-position", position);
            assert!(w.find(key).label().unwrap().contains("→ P · Affectation Neuron partagée"));
            w.click(key, cx);
            assert_eq!(view.read(cx).session.control().id.0, "key:p");
            assert!(!view.read(cx).list);
            w.press("escape", cx);
        }
        w.click(("via-position", 46usize), cx);
        assert_eq!(view.read(cx).session.control().id.0, "key:caps_lock");
        assert!(!view.read(cx).via_mode());
        w.press("escape", cx);
        assert_eq!(w.find(("via-position", 79usize)).label(), Some("Fn · VIA 0 → MO(1)"));
        w.click(("via-position", 14usize), cx);
        w.press("escape", cx);
        w.click(("keyboard-guide", 0usize), cx);
        assert!(w.try_find(("keyboard-key", 0x49usize)).is_some());
        w.click("native-layers", cx);
        assert_eq!(w.find(("option", 0usize)).selected(), Some(true));
        assert_eq!(w.find(("option", 7usize)).label(), Some("Couche 7"));
        w.click(("option", 7usize), cx);
        assert!(!view.read(cx).via_mode());
        assert_eq!(w.find("via-diagram").selected(), Some(true));
        assert!(w.find(("via-position", 14usize)).label().unwrap().contains("VIA 7 → Q"));
        w.press("enter", cx);
        assert!(view.read(cx).popup.is_some() && !view.read(cx).list);
        assert_eq!(view.read(cx).session.control().id.0, "key:q");
        w.press("escape", cx);
        w.press("cmd-k", cx);
        assert!(view.read(cx).picker.is_some());
        assert_eq!(view.read(cx).session.control().id.0, "key:q");
        w.press("escape", cx);
        w.click("native", cx);
        assert!(view.read(cx).via_mode());
        assert!(w.find(("via-slot", 14usize)).label().unwrap().contains("VIA 7 → Q"));
        w.press("cmd-shift-l", cx);
        assert_eq!(w.find(("option", 7usize)).selected(), Some(true));
        w.input("0", cx);
        w.press("enter", cx);
        w.click(("via-slot", 46usize), cx);
        assert!(w.try_find(("via-key", 46usize)).is_some());
        w.press("escape", cx);
        assert_eq!(w.find(("via-slot", 79usize)).label(), Some("Fn · VIA 0 → MO(1)"));
        w.click(("via-slot", 47usize), cx);
        w.click(("via-tab", 1usize), cx);
        assert_eq!(w.find(("via-target", 7usize)).label(), Some("Maintenir · MO(7)"));
        w.click(("via-target", 7usize), cx);
        assert_eq!(w.find(("via-target", 7usize)).selected(), Some(true));
        let pending = |cx: &App| {
            let Some(Op::Via(panel)) = &view.read(cx).modal else { panic!("expected VIA picker") };
            panel.pending_change().map(|edit| (edit.layer, edit.position, edit.to))
        };
        assert_eq!(pending(cx), Some((0, 47, 0x5227)));
        for mode in 0..5usize {
            w.click(("via-action", mode), cx);
            assert_eq!(w.find(("via-action", mode)).selected(), Some(true));
            assert_eq!(w.find(("via-target", 7usize)).selected(), Some(true));
        }
        assert_eq!(pending(cx), None);
        // No temporary base without a return key, even if the user clicks Save.
        w.click("via-save", cx);
        assert!(!view.read(cx).is_saving() && view.read(cx).modal.is_some());
        w.click(("via-tab", 0usize), cx);
        assert!(w.find(("via-key", 79usize)).label().unwrap().starts_with("MO(1) ·"));
        w.click(("via-key", 79usize), cx);
        assert_eq!(w.find(("via-key", 79usize)).selected(), Some(true));
        w.click("via-cancel", cx);
        w.click(("via-slot", 79usize), cx);
        w.click(("via-extra", 0x68usize), cx);
        assert_eq!(w.find("via-save").label(), Some("Écrire sans MO(1)"));
        assert!(w.find("via-save").bounds().bottom() <= px(620.));
        w.press("escape", cx);
        w.click("native-layers", cx);
        w.press("up", cx);
        w.press("enter", cx);
        w.click(("via-slot", 79usize), cx);
        assert!(w.try_find(("via-key", 79usize)).is_none());
        w.press("escape", cx);
        w.press("right", cx);
        w.press("enter", cx);
        assert!(w.try_find(("via-key", 79usize)).is_none());
        assert!(w.try_find("via-save").is_some());
        w.press("escape", cx);
        w.click("neuron", cx);
        assert!(w.find(("via-position", 14usize)).label().unwrap().contains("VIA 7 → Q"));
        // A transparent key opens the exact cell shown, not the base layer.
        w.click(("via-position", 46usize), cx);
        assert!(w.try_find("via-save").is_some());
        assert!(w.try_find(("via-key", 79usize)).is_none());
        w.press("escape", cx);
        w.click("neuron", cx);
        w.press("cmd-shift-l", cx);
        assert_eq!(w.find(("option", 7usize)).selected(), Some(true));
        w.input("0", cx);
        w.press("enter", cx);
        assert!(w.find(("via-position", 14usize)).label().unwrap().contains("VIA 0 → P"));
        w.click(("via-position", 79usize), cx);
        assert!(w.try_find(("via-key", 79usize)).is_some());
        w.press("escape", cx);
        w.click("neuron", cx);
        w.click("native-layers", cx);
        w.click(("option", 6usize), cx);
        w.press("tab", cx);
        w.press("enter", cx);
        w.press("cmd-k", cx);
        assert!(!view.read(cx).list && view.read(cx).popup.is_none() && view.read(cx).picker.is_none());
        view.update(cx, |studio, cx| {
            studio.live.as_mut().unwrap().update(&mut studio.session, wired());
            assert!(studio.via_keys().is_some());
            let mut swapped = wired();
            swapped.devices[2].via_connection = Some(4);
            studio.live.as_mut().unwrap().update(&mut studio.session, swapped);
            assert!(studio.via_keys().is_none());
            studio.via_preview_mut().unwrap().set(Ok(sample()));
            assert!(studio.via_keys().is_none());
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.try_find(("via-position", 14usize)).is_none());
        assert!(!view.read(cx).is_saving());
    });
}

fn prepare_shared_via_keys(view: &Entity<Studio>, w: &mut Window, cx: &mut App) {
    use super::{snapshots::keyboard_inventory, standard_keyboard::via::sample};
    view.update(cx, |studio, cx| {
        studio.prepare_live();
        let mut inv = keyboard_inventory();
        inv.devices[2].name = "NuPhy Air75 V2".into();
        inv.devices[2].keyboard_transport = Some(neuron_io::scan::KeyboardTransport::Usb);
        studio.live.as_mut().unwrap().update(&mut studio.session, inv);
        studio.session.select_slot(2);
        let mut snapshot = sample();
        snapshot.map.layers[0][15] = 0x13; // Insert and P both send P.
        studio.via_preview_mut().unwrap().set(Ok(snapshot));
        cx.notify();
    });
    w.render_frame(cx);
}

#[gpui_kit::test]
fn via_neuron_search_leaves_shared_signals_unanchored_until_a_switch_is_chosen(cx: &mut TestAppContext) {
    with_studio(cx, 980., 620., |view, w, cx| {
        prepare_shared_via_keys(&view, w, cx);
        let insert = ("via-position", 14usize);
        let original = ("via-position", 41usize);
        w.press("cmd-f", cx);
        w.input("p", cx);
        w.press("enter", cx);
        assert!(view.read(cx).popup.is_some());
        assert_eq!(view.read(cx).session.control().id.0, "key:p");
        assert_eq!(view.read(cx).via_comparison_position(), None);
        assert_eq!(w.find(insert).selected(), Some(false));
        assert_eq!(w.find(original).selected(), Some(false));
        w.press("cmd-k", cx);
        assert!(view.read(cx).picker.is_some());
        assert_eq!(view.read(cx).session.control().id.0, "key:p");
        w.press("escape", cx);
        assert!(view.read(cx).picker.is_none());
        w.press("cmd-k", cx);
        assert!(view.read(cx).picker.is_none());
        w.press("cmd-f", cx);
        w.input("p", cx);
        w.press("enter", cx);
        w.click("via-sources", cx);
        assert_eq!(w.find(("option", 0usize)).selected(), Some(false));
        assert_eq!(w.find(("option", 1usize)).selected(), Some(false));
        w.press("escape", cx);
        w.click("native", cx);
        w.press("enter", cx);
        assert!(view.read(cx).modal.is_none());
        w.click("neuron", cx);
        w.press("cmd-f", cx);
        w.input("p", cx);
        w.press("enter", cx);
        w.click("via-sources", cx);
        w.click(("option", 1usize), cx);
        assert_eq!(w.find(original).selected(), Some(true));
        w.press("cmd-f", cx);
        w.input("p", cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).via_comparison_position(), Some(41));
        w.press("escape", cx);
        w.click("native", cx);
        assert_eq!(w.find(("via-slot", 41usize)).selected(), Some(true));
        w.click("neuron", cx);
        w.press("cmd-f", cx);
        w.input("a", cx);
        w.press("enter", cx);
        assert_eq!(view.read(cx).via_comparison_position(), Some(47));
        w.press("escape", cx);
        w.press("cmd-f", cx);
        w.input("p", cx);
        w.press("enter", cx);
        assert!(w.try_find("via-sources").is_some());
        w.press("cmd-r", cx);
        assert!(view.read(cx).popup.is_none() && !view.read(cx).refreshing_via_position());
        assert!(!view.read(cx).is_saving() && view.read(cx).live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn via_signal_selection_does_not_reopen_an_unrelated_physical_switch(cx: &mut TestAppContext) {
    with_studio(cx, 980., 620., |view, w, cx| {
        prepare_shared_via_keys(&view, w, cx);
        let insert = ("via-position", 14usize);
        let guide = ("keyboard-guide", 0usize);
        w.click(insert, cx);
        w.press("escape", cx);
        w.click(guide, cx);
        w.click("via-diagram", cx);
        assert_eq!(view.read(cx).via_comparison_position(), Some(14));
        w.click(guide, cx);
        w.click(("keyboard-key", 0x04usize), cx);
        w.press("escape", cx);
        assert_eq!(view.read(cx).session.control().id.0, "key:a");
        w.click("native", cx);
        assert_eq!(view.read(cx).via_comparison_position(), None);
        w.press("enter", cx);
        assert!(view.read(cx).modal.is_none());
        w.click("neuron", cx);

        // A signal selected in the list does not identify which P was pressed.
        w.click(insert, cx);
        w.press("escape", cx);
        w.click("list", cx);
        w.press("cmd-f", cx);
        w.input("p", cx);
        w.press("enter", cx);
        w.press("escape", cx);
        w.click("native-layers", cx);
        w.click(("option", 0usize), cx);
        assert_eq!(view.read(cx).via_comparison_position(), None);
        assert_eq!(w.find(insert).selected(), Some(false));
        assert_eq!(w.find(("via-position", 41usize)).selected(), Some(false));

        w.click(insert, cx);
        w.press("escape", cx);
        w.click("list", cx);
        w.press("tab", cx);
        w.click("native", cx);
        assert_eq!(view.read(cx).via_comparison_position(), None);
        w.click("neuron", cx);

        // Returning from a reference diagram must not highlight an inferred switch.
        w.click(insert, cx);
        w.press("escape", cx);
        w.click(guide, cx);
        w.press("left", cx);
        w.click("via-diagram", cx);
        w.press("enter", cx);
        let studio = view.read(cx);
        assert!(studio.popup.is_none() && studio.modal.is_none());
        assert_eq!(studio.via_comparison_position(), None);
        assert!(!studio.is_saving() && studio.live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn via_reselecting_the_workspace_keeps_the_current_switch_and_view(cx: &mut TestAppContext) {
    use super::editor::Op;
    with_studio(cx, 980., 620., |view, w, cx| {
        prepare_shared_via_keys(&view, w, cx);
        w.click(("via-position", 14usize), cx);
        w.press("escape", cx);
        w.click("native", cx);
        w.click(("via-slot", 41usize), cx);
        w.press("escape", cx);
        w.click("native", cx);
        assert_eq!(view.read(cx).via_comparison_position(), Some(41));
        assert_eq!(w.find(("via-slot", 14usize)).selected(), Some(false));
        w.press("enter", cx);
        w.click(("via-extra", 0x68usize), cx);
        let Some(Op::Via(panel)) = &view.read(cx).modal else { panic!("expected VIA picker") };
        assert_eq!(panel.pending_change().unwrap().position, 41);
        w.click("via-cancel", cx);
        w.click("neuron", cx);
        assert_eq!(w.find(("via-position", 41usize)).selected(), Some(true));
        w.click(("via-position", 14usize), cx);
        w.press("escape", cx);
        w.click("neuron", cx);
        assert_eq!(view.read(cx).via_comparison_position(), Some(14));
        w.click(("keyboard-guide", 0usize), cx);
        w.click("neuron", cx);
        assert_eq!(w.find(("keyboard-guide", 0usize)).selected(), Some(true));
        w.click("list", cx);
        w.click("neuron", cx);
        let studio = view.read(cx);
        assert!(studio.list && !studio.is_saving() && studio.modal.is_none());
        assert_eq!(studio.session.via_code(41), Some(0x13));
        assert!(studio.live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn via_refresh_tracks_the_physical_switch_and_resolves_the_fresh_signal(cx: &mut TestAppContext) {
    use super::{snapshots::keyboard_inventory, standard_keyboard::via::sample};
    with_studio(cx, 980., 620., |view, w, cx| {
        let wired = || {
            let mut inv = keyboard_inventory();
            inv.devices[2].name = "NuPhy Air75 V2".into();
            inv.devices[2].keyboard_transport = Some(neuron_io::scan::KeyboardTransport::Usb);
            inv
        };
        let duplicate = || {
            let mut snapshot = sample();
            snapshot.map.layers[0][15] = 0x13; // Both Insert and P send P.
            snapshot
        };
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, wired());
            studio.session.select_slot(2);
            studio.via_preview_mut().unwrap().set(Ok(duplicate()));
            cx.notify();
        });
        w.render_frame(cx);
        let insert = ("via-position", 14usize);
        let original = ("via-position", 41usize);
        w.click(original, cx);
        assert!(view.read(cx).popup.is_some());
        w.press("cmd-r", cx);
        assert!(view.read(cx).popup.is_none());
        assert!(view.read(cx).refreshing_via_position());
        for key in ["tab", "shift-tab"] {
            w.press(key, cx);
            assert_eq!(view.read(cx).session.control().id.0, "key:p");
        }
        assert!(w.try_find("find-key").is_none());
        w.press("enter", cx);
        w.press("cmd-k", cx);
        assert!(view.read(cx).popup.is_none() && view.read(cx).picker.is_none());
        view.update(cx, |studio, cx| {
            studio.live.as_mut().unwrap().next_read = None;
            studio.apply_inventory(wired(), cx);
            studio.via_preview_mut().unwrap().start_read(1);
            studio.finish_via_preview(1, Ok(duplicate()));
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(w.find(original).selected(), Some(true));
        assert_eq!(w.find(insert).selected(), Some(false));
        w.click(insert, cx);
        w.press("escape", cx);
        w.press("cmd-r", cx);
        view.update(cx, |studio, _| studio.via_preview_mut().unwrap().start_read(2));
        w.press("cmd-r", cx);
        view.update(cx, |studio, cx| {
            studio.live.as_mut().unwrap().next_read = None;
            studio.via_preview_mut().unwrap().start_read(3);
            studio.finish_via_preview(2, Ok(duplicate()));
            assert!(studio.via_keys().is_none());
            let mut changed = sample();
            changed.map.layers[0][15] = 0x14;
            studio.finish_via_preview(3, Ok(changed));
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(w.find(insert).selected(), Some(true));
        assert_eq!(view.read(cx).session.control().id.0, "key:q");
        w.press("cmd-r", cx);
        view.update(cx, |studio, cx| {
            studio.live.as_mut().unwrap().next_read = None;
            studio.via_preview_mut().unwrap().start_read(4);
            let mut changed = sample();
            changed.map.layers[0][15] = 1;
            studio.finish_via_preview(4, Ok(changed));
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(w.find(insert).selected(), Some(true));
        w.press("enter", cx);
        w.press("cmd-k", cx);
        assert!(view.read(cx).popup.is_none() && view.read(cx).picker.is_none());
        w.click("native", cx);
        w.click("native-layers", cx);
        w.click(("option", 7usize), cx);
        assert_eq!(view.read(cx).via_comparison_position(), Some(14));
        w.click("via-refresh", cx);
        assert!(view.read(cx).refreshing_via_position());
        view.update(cx, |studio, cx| {
            studio.live.as_mut().unwrap().next_read = None;
            studio.apply_inventory(wired(), cx);
            studio.via_preview_mut().unwrap().start_read(5);
            assert!(studio.refreshing_via_position());
            studio.finish_via_preview(5, Ok(sample()));
            assert_eq!(studio.via_comparison_position(), Some(14));
            cx.notify();
        });
        w.render_frame(cx);
        assert!(view.read(cx).via_mode());
        assert_eq!(view.read(cx).session.via_preview().unwrap().layer, 7);
        assert_eq!(w.find(("via-slot", 14usize)).selected(), Some(true));
        w.press("cmd-r", cx);
        view.update(cx, |studio, cx| {
            studio.live.as_mut().unwrap().next_read = None;
            studio.via_preview_mut().unwrap().start_read(6);
            studio.apply_inventory(keyboard_inventory(), cx);
            assert!(studio.session.via_preview().is_none());
            studio.apply_inventory(wired(), cx);
            studio.finish_via_preview(6, Ok(duplicate()));
            assert!(studio.via_keys().is_none());
            studio.via_preview_mut().unwrap().start_read(7);
            studio.finish_via_preview(7, Ok(sample()));
            assert!(!studio.via_mode());
            assert_eq!(studio.session.via_preview().unwrap().layer, 0);
            assert_eq!(studio.via_comparison_position(), None);
            assert!(studio.live.as_ref().unwrap().test_command.is_none());
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(w.find(insert).selected(), Some(false));
    });
}

#[gpui_kit::test]
fn api_urls_copy_only_the_selected_unit_and_reject_pending_inventory(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&["razer:A1111", "razer:B2222"]);
            for (i, d) in inv.devices.iter_mut().enumerate() {
                d.vendor_id = neuron_devices::razer::VENDOR_ID;
                d.location = Some(42 + i as u32);
            }
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            studio.session.select_slot(1);
            cx.notify();
        });
        w.render_frame(cx);
        let clipboard = |cx: &App| cx.read_from_clipboard().and_then(|item| item.text());
        let before = clipboard(cx);
        w.click("device-urls", cx);
        w.input("profil 2", cx);
        w.press("enter", cx);
        assert_eq!(clipboard(cx), before);
        w.press("cmd-a", cx);
        w.input("creation", cx);
        assert_eq!(clipboard(cx), before);
        w.press("enter", cx);
        assert_eq!(clipboard(cx).as_deref(), Some("http://127.0.0.1:47811/device/razer:B2222/profile/3"));
        w.press("cmd-a", cx);
        w.input("maintenir", cx);
        w.press("down", cx);
        assert_eq!(clipboard(cx).as_deref(), Some("http://127.0.0.1:47811/device/razer:B2222/profile/3"));
        w.press("enter", cx);
        let release = clipboard(cx);
        assert_eq!(release.as_deref(), Some("http://127.0.0.1:47811/device/razer:B2222/dpi/hold/400/release"));
        w.press("up", cx);
        view.update(cx, |studio, cx| studio.inventory_changed(cx));
        w.press("enter", cx);
        assert_eq!(clipboard(cx), release);
        w.press("escape", cx);
        let studio = view.read(cx);
        assert_eq!(studio.session.unit().id.0, "razer:B2222");
        assert!(studio.modal.is_none());
        let live = studio.live.as_ref().unwrap();
        assert_eq!(live.test_scans, 0);
        assert!(live.test_command.is_none());
    });
}

#[gpui_kit::test]
fn api_urls_follow_cached_wheel_availability_without_refreshing_the_slot(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&["razer:B2222"]);
            inv.devices[0].connection = "1532:00e8".into();
            inv.devices[0].vendor_id = neuron_devices::razer::VENDOR_ID;
            inv.devices[0].location = Some(42);
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        for mode in [Some(1), Some(2), Some(0), None, Some(1)] {
            view.update(cx, |studio, cx| {
                studio.session.sync_wheels(|_, _| mode);
                cx.notify();
            });
            w.render_frame(cx);
            if view.read(cx).modal.is_some() {
                assert!(w.try_find(("api-copy", 3usize)).is_none());
                w.press("escape", cx);
            }
            w.click("device-urls", cx);
            w.input("molette", cx);
            for i in 3..6usize {
                assert_eq!(w.try_find(("api-copy", i)).is_some(), matches!(mode, Some(0 | 1)));
            }
        }
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn api_urls_use_the_active_tartarus_keymap_and_keep_the_command_scoped(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&["1532:02eb"]);
            let pad = &mut inv.devices[0];
            pad.vendor_id = neuron_devices::razer::VENDOR_ID;
            super::snapshots::identify_pad(pad);
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("device-urls", cx);
        w.input("orientation pivotee", cx);
        w.press("enter", cx);
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().unwrap(),
            "http://127.0.0.1:47811/device/razer:TESTPAD/profile/1/keymap/2/stick/orientation/rotated"
        );
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn api_urls_keep_defy_edges_together_and_clear_disconnected_commands(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&["35ef:0012"]);
            inv.layer_names.insert("35ef:0012".into(), [(1, "Jeux".into())].into());
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("device-urls", cx);
        w.input("couche 2 relâchement", cx);
        assert!(w.try_find(("api-copy", 2usize)).is_none());
        w.press("enter", cx);
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().unwrap(),
            "http://127.0.0.1:47811/device/35ef:0012/layer/2/hold/release"
        );
        w.press("cmd-a", cx);
        w.input("jeux couche relâchement", cx);
        w.press("enter", cx);
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().unwrap(),
            "http://127.0.0.1:47811/device/35ef:0012/layer/1/hold/release"
        );
        assert!(w.try_find(("api-copy", 1usize)).is_none());
        assert!(w.find(("api-copy", 2usize)).label().unwrap().contains("/layer/1/hold/press"));
        assert!(w.find(("api-copy", 3usize)).label().unwrap().contains("/layer/1/hold/release"));
        assert!(w.try_find(("api-copy", 6usize)).is_none());
        w.click(("api-copy", 2usize), cx);
        let copied = cx.read_from_clipboard().unwrap().text().unwrap();
        assert_eq!(copied, "http://127.0.0.1:47811/device/35ef:0012/layer/1/hold/press");
        view.update(cx, |studio, cx| {
            studio.live.as_mut().unwrap().update(&mut studio.session, reading(&[]));
            cx.notify();
        });
        w.render_frame(cx);
        w.press("down", cx);
        w.press("enter", cx);
        assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), copied);
        assert!(w.try_find(("api-copy", 3usize)).is_none());
        w.press("escape", cx);
        assert!(view.read(cx).modal.is_none());
        assert!(w.try_find("device-urls").is_none());
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn saved_dpi_presets_review_is_separate_from_live_dpi(cx: &mut TestAppContext) {
    use super::editor::Op;
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.click("device-settings", cx);
        w.click("dpi-presets", cx);
        assert_eq!(w.find("dpi-saved").label().unwrap(), "En mémoire · Profil 1 · Palier 3 · 1600 DPI");
        assert!(w.find("dpi-live").label().unwrap().ends_with("Palier 3 · 1600 DPI"));
        assert!(w.try_find("dpi-proposed").is_none());
        assert!(w.find("confirm-op").visible());
        w.click(("preset-axes", 0usize), cx);
        w.input("405", cx);
        w.click("confirm-op", cx);
        assert!(w.find(("preset-axes", 0usize)).visible());
        w.press("cmd-a", cx);
        w.input("450", cx);
        w.click(("dpi-count", 2usize), cx);
        w.click(("dpi-count", 5usize), cx);
        let Some(Op::Presets(d)) = &view.read(cx).modal else { panic!() };
        assert_eq!(d.fields[4].values(cx), Some((6400, 6400)));
        w.click("confirm-op", cx);
        assert!(w.try_find(("preset-axes", 0usize)).is_none());
        w.click("cancel-op", cx);
        assert!(w.find(("preset-axes", 0usize)).visible());
        w.click("confirm-op", cx);
        w.click("write-presets", cx);
        assert!(view.read(cx).modal.is_none());
        let s = &view.read(cx).session;
        let r = s.unit().reading.as_ref().unwrap();
        assert_eq!((r.active, r.dpi, r.stage), (Some(1), Some(1600), Some(3)));
        assert_eq!(r.live_stage_y[0], 400);
        let slots = &s.native_profiles().unwrap().slots;
        assert_eq!(slots[0].demo_presets.as_ref().unwrap().axes().next(), Some((400, 450)));
        assert!(slots[1].demo_presets.is_none());
    });
}

#[gpui_kit::test]
fn saved_dpi_allows_an_atypical_value_only_on_its_original_axis(cx: &mut TestAppContext) {
    use neuron_devices::razer::presets::Presets;
    with_studio(cx, 980., 620., |view, w, cx| {
        view.update(cx, |studio, cx| {
            let r = studio.session.units[0].reading.as_mut().unwrap();
            // Stage 1 has X = 425 and Y = 400.
            r.razer.as_mut().unwrap().slots[0].demo_presets =
                Some(Presets::parse(1, &[1, 1, 1, 1, 1, 169, 1, 144, 0, 0]).unwrap());
            cx.notify();
        });
        w.render_frame(cx);
        w.click("device-settings", cx);
        w.click("dpi-presets", cx);
        assert!(w.find("dpi-saved").label().unwrap().ends_with("425 × 400 DPI"));
        assert!(w.try_find("dpi-error").is_none());
        w.click("confirm-op", cx);
        assert!(w.try_find("write-presets").is_none());
        w.click(("preset-axes", 0usize), cx);
        assert_eq!(w.find("dpi-error").label(), Some("À corriger · Palier 1 (Y copié depuis X)"));
        w.click("confirm-op", cx);
        assert!(w.try_find("write-presets").is_none());
        w.click(("preset-axes", 0usize), cx);
        assert!(w.try_find("dpi-error").is_none());
        w.click("confirm-op", cx);
        assert!(w.try_find("write-presets").is_none());
        w.input("450", cx);
        assert!(w.try_find("dpi-error").is_none());
        w.click(("dpi-count", 5usize), cx);
        w.click(("preset-axes", 4usize), cx);
        w.click(("preset-axes", 4usize), cx);
        w.input("425", cx);
        assert_eq!(w.find("dpi-error").label(), Some("À corriger · Palier 5 (X et Y)"));
        w.click(("preset-axes", 4usize), cx);
        w.input("30 000", cx);
        assert_eq!(w.find("dpi-error").label(), Some("À corriger · Palier 5 (X)"));
        w.click(("preset-axes", 3usize), cx);
        w.input("abc", cx);
        assert_eq!(w.find("dpi-error").label(), Some("À corriger · Palier 4 (Y) · Palier 5 (X)"));
        w.click(("preset-axes", 1usize), cx);
        w.input("30001", cx);
        assert_eq!(w.find("dpi-error").label(), Some("À corriger · Paliers 2, 4 (Y) · Palier 5 (X)"));
        assert!(w.find("confirm-op").bounds().bottom() <= px(620.));
        w.click(("dpi-count", 1usize), cx);
        assert!(w.try_find("dpi-error").is_none());
        w.click("confirm-op", cx);
        assert!(w.find("dpi-proposed").label().unwrap().ends_with("425 × 450 DPI"));
        assert!(w.find("write-presets").visible());
    });
}

#[gpui_kit::test]
fn saved_dpi_split_axes_survive_review_and_reopen_in_demo(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        assert!(view.read(cx).live.is_none());
        w.click("device-settings", cx);
        w.click("dpi-presets", cx);
        w.click(("preset-axes", 2usize), cx);
        w.input("1850", cx);
        w.click("confirm-op", cx);
        assert!(w.find("dpi-proposed").label().unwrap().ends_with("Palier 3 · 1600 × 1850 DPI"));
        assert!(w.find("dpi-saved").label().unwrap().ends_with("Palier 3 · 1600 DPI"));
        w.click("write-presets", cx);
        w.click("device-settings", cx);
        w.click("dpi-presets", cx);
        assert!(w.find("dpi-saved").label().unwrap().ends_with("Palier 3 · 1600 × 1850 DPI"));
        assert!(w.find("dpi-live").label().unwrap().ends_with("Palier 3 · 1600 DPI"));
    });
}

#[gpui_kit::test]
fn saved_dpi_does_not_promote_a_fallback_table_to_live_status(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        w.click("device-settings", cx);
        w.click("dpi-presets", cx);
        for (x, expected) in [(Some(1450), "X 1450 DPI"), (None, "DPI inconnus")] {
            view.update(cx, |studio, cx| {
                let r = studio.session.units[0].reading.as_mut().unwrap();
                r.live_dpi_y = None;
                r.dpi = x;
                r.stage = Some(3);
                cx.notify();
            });
            w.render_frame(cx);
            let status = w.find("dpi-live").label().unwrap().to_string();
            assert!(status.ends_with(&format!("Palier inconnu · {expected}")));
            assert!(w.find("dpi-saved").label().unwrap().ends_with("Palier 3 · 1600 DPI"));
        }
    });
}

#[gpui_kit::test]
fn saved_dpi_presets_target_the_preview_and_reject_a_changed_connection(cx: &mut TestAppContext) {
    use super::editor::Op;
    use neuron_runtime::HardwareCommand as Cmd;
    with_studio(cx, 1060., 680., |view, w, cx| {
        let setup = |studio: &mut Studio, w: &mut Window, cx: &mut gpui_kit::Context<Studio>| {
            let mut inv = reading(&["razer:B2222"]);
            inv.devices[0].location = Some(42);
            inv.devices[0].live_dpi_y = Some(1850);
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            studio.session.native = true;
            studio.select_native_profile(2, cx);
            studio.open_op(Op::ManageNative, w, cx);
        };
        for stale in [true, false] {
            view.update(cx, |studio, cx| setup(studio, w, cx));
            w.render_frame(cx);
            w.click("dpi-presets", cx);
            assert!(matches!(view.read(cx).modal, Some(Op::ReadingPresets(_))));
            view.update(cx, |studio, cx| {
                let target = neuron_io::PresetTarget {
                    unit: "razer:B2222".into(),
                    address: "1532:00ab@0000002a".into(),
                    profile: 5,
                    active: 1,
                };
                studio.show_presets(target, Ok(super::demo::presets(5)), w, cx);
            });
            w.render_frame(cx);
            let live = "Profil 1 actif · Dernière lecture · Palier 2 · 1600 × 1850 DPI";
            assert_eq!(w.find("dpi-live").label().unwrap(), live);
            assert_eq!(w.find("dpi-saved").label().unwrap(), "En mémoire · Profil 5 · Palier 3 · 1600 DPI");
            w.click(("dpi-count", 2usize), cx);
            // The review button and final action can overlap at the same pointer position.
            w.double_click("confirm-op", cx);
            w.press("enter", cx);
            assert_eq!(w.find("dpi-proposed").label().unwrap(), "Après écriture · Profil 5 · Palier 2 · 800 DPI");
            assert_eq!(w.find("dpi-live").label().unwrap(), live);
            assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
            if stale {
                view.update(cx, |studio, cx| {
                    studio.session.units[0].reading.as_mut().unwrap().address = "1532:00ab@0000002b".into();
                    studio.confirm_presets(true, w, cx);
                });
                assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
                w.press("escape", cx);
            } else {
                w.click("write-presets", cx);
                let Some(Cmd::SavePresets(target, edit)) = &view.read(cx).live.as_ref().unwrap().test_command else {
                    panic!()
                };
                assert_eq!(
                    (target.active, target.profile, edit.after().profile(), edit.after().axes().len()),
                    (1, 5, 5, 2)
                );
            }
        }
    });
}

#[gpui_kit::test]
fn polling_demo_changes_only_the_displayed_rate_on_confirmation(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        let state = |cx: &App| {
            let r = view.read(cx).session.unit().reading.as_ref().unwrap();
            (r.polling_hz, r.dpi, r.stage, r.active)
        };
        w.click("device-settings", cx);
        w.click("mouse-rate", cx);
        w.click("apply-rate", cx);
        w.click(("rate", 125usize), cx);
        w.click("cancel-op", cx);
        assert_eq!(state(cx), (Some(1000), Some(1600), Some(3), Some(1)));
        w.click("device-settings", cx);
        w.click("mouse-rate", cx);
        w.click(("rate", 125usize), cx);
        w.click("apply-rate", cx);
        assert_eq!(state(cx), (Some(125), Some(1600), Some(3), Some(1)));
        let r = view.read(cx).session.unit().reading.as_ref().unwrap();
        assert!(r.stats.contains(&"125 Hz".into()));
    });
}

#[gpui_kit::test]
fn polling_requires_explicit_confirmation_and_a_fresh_reading(cx: &mut TestAppContext) {
    use neuron_runtime::HardwareCommand as Cmd;
    with_studio(cx, 1060., 680., |view, w, cx| {
        let inventory = |hz, bluetooth| {
            let mut inv = reading(&["razer:B2222"]);
            inv.devices[0].polling_hz = hz;
            inv.devices[0].location = Some(42);
            inv.devices[0].bluetooth = bluetooth;
            inv
        };
        view.update(cx, |studio, _| studio.prepare_live());
        for (rate, bluetooth) in [(None, false), (Some(1000), true), (Some(1000), false)] {
            view.update(cx, |studio, cx| {
                studio.live.as_mut().unwrap().update(&mut studio.session, inventory(rate, bluetooth));
                cx.notify();
            });
            w.render_frame(cx);
            w.click("device-settings", cx);
            if rate.is_none() || bluetooth {
                assert!(w.try_find("mouse-rate").is_none());
                w.press("escape", cx);
                continue;
            }
            w.click("mouse-rate", cx);
            w.click(("rate", 500usize), cx);
            view.update(cx, |studio, cx| {
                studio.live.as_mut().unwrap().update(&mut studio.session, inventory(Some(125), false));
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find("apply-rate").is_none());
            assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
            w.press("escape", cx);
            w.click("device-settings", cx);
            w.click("mouse-rate", cx);
            w.click(("rate", 500usize), cx);
            w.press("enter", cx);
            assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
            w.click("apply-rate", cx);
            let Some(Cmd::Polling(t, 500)) = &view.read(cx).live.as_ref().unwrap().test_command else { panic!() };
            assert_eq!(t.unit, "razer:B2222");
            assert_eq!(t.address, "1532:00ab@0000002a");
            assert_eq!((t.active, t.hz), (1, 125));
        }
    });
}

#[gpui_kit::test]
fn mouse_settings_demo_previews_one_change_then_applies_it(cx: &mut TestAppContext) {
    use neuron_devices::razer::mouse::Setting::*;
    with_studio(cx, 1060., 680., |view, w, cx| {
        let state = |cx: &App| view.read(cx).session.unit().reading.as_ref().unwrap().mouse_settings.clone();
        let mut expected = state(cx);
        w.click("device-settings", cx);
        w.click("mouse-wheel", cx);
        w.click(("mouse-value", 1usize), cx);
        w.click("cancel-op", cx);
        assert_eq!(state(cx), expected);
        for (key, n) in [(SmartReel, 1), (Acceleration, 0), (IdleMinutes, 10), (LowPowerPercent, 25), (Wheel, 1)] {
            w.click("device-settings", cx);
            let power = matches!(key, IdleMinutes | LowPowerPercent);
            w.click(if power { "mouse-power" } else { "mouse-wheel" }, cx);
            let other = if power { Wheel } else { IdleMinutes };
            assert!(w.try_find(("mouse-option", other as usize)).is_none());
            w.click(("mouse-option", key as usize), cx);
            w.click(("mouse-value", n as usize), cx);
            for &choice in key.choices() {
                let item = w.find(("mouse-value", usize::from(choice)));
                assert_eq!(item.selected(), Some(choice == n));
                assert!(item.bounds().size.width >= px(54.));
            }
            assert_eq!(state(cx), expected);
            w.click("apply-mouse", cx);
            expected.insert(key, n);
            assert_eq!(state(cx), expected);
        }
        w.click("device-settings", cx);
        w.click("mouse-wheel", cx);
        w.click(("mouse-option", SmartReel as usize), cx);
        assert!(w.try_find(("mouse-value", 0usize)).is_none());
    });
}

#[gpui_kit::test]
fn basilisk_brightness_uses_the_active_slot_even_during_preview(cx: &mut TestAppContext) {
    with_studio(cx, 980., 620., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.session.native = true;
            studio.select_native_profile(1, cx);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("device-settings", cx);
        assert!(w.find("rename-device").bounds().bottom() <= w.viewport_size().height - px(10.));
        w.click("mouse-lighting", cx);
        w.click("lighting-read", cx);
        assert_eq!(w.find("brightness-context").label(), Some("Profil actif 1 · Lecture simulée"));
        assert!(w.try_find("brightness-wheel").is_none());
        w.click("read-brightness", cx);
        assert_eq!(w.find("brightness-context").label(), Some("Profil 1 · actif lors de la lecture · Simulation"));
        assert_eq!(w.find("brightness-wheel").label(), Some("Molette · 102 · 0x66"));
        assert_eq!(w.find("brightness-logo").label(), Some("Logo · 96 · 0x60"));
        assert_eq!(w.find("brightness-base").label(), Some("Contour du socle · 84 · 0x54"));
        assert!(w.try_find("brightness-plate").is_none());
        assert!(w.try_find("color-logo").is_none());
        w.click("read-colors", cx);
        assert!(w.try_find("brightness-wheel").is_none());
        assert_eq!(w.find("read-colors").label(), Some("Simuler les effets"));
        assert_eq!(w.find("color-wheel").label(), Some("Molette · #27C398"));
        assert_eq!(w.find("color-logo").label(), Some("Logo · #FF860B"));
        assert_eq!(w.find("color-base").label(), Some("Contour du socle · Autre effet"));
        w.click("read-brightness", cx);
        assert!(w.try_find("color-wheel").is_none());
        assert!(w.find("brightness-base").visible());
        assert_eq!(view.read(cx).session.native_number(), Some(2));
        view.update(cx, |studio, cx| {
            studio.session.units[0].reading.as_mut().unwrap().active = Some(2);
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.try_find("brightness-base").is_none());
        assert!(w.try_find("read-brightness").is_none());
    });
}

#[gpui_kit::test]
fn brightness_controls_require_the_matching_transport_and_device(cx: &mut TestAppContext) {
    with_studio(cx, 980., 620., |view, w, cx| {
        w.click(("unit", 1usize), cx);
        w.click("device-settings", cx);
        assert!(w.try_find("mouse-lighting").is_none());
        assert!(w.find("rename-device").bounds().bottom() <= w.viewport_size().height - px(10.));
        w.press("escape", cx);
        w.click(("unit", 0usize), cx);
        view.update(cx, |studio, cx| {
            let r = studio.session.units[0].reading.as_mut().unwrap();
            r.address = "1532:00aa".into();
            cx.notify();
        });
        w.render_frame(cx);
        w.click("device-settings", cx);
        w.click("mouse-lighting", cx);
        w.click("lighting-read", cx);
        assert!(w.find("read-brightness").visible());
        assert!(w.try_find("read-colors").is_none());
        w.press("escape", cx);
        view.update(cx, |studio, cx| {
            let r = studio.session.units[0].reading.as_mut().unwrap();
            r.bluetooth = true;
            r.address = "068e:00ac".into();
            cx.notify();
        });
        w.render_frame(cx);
        w.click("device-settings", cx);
        assert!(w.try_find("mouse-lighting").is_none());
    });
}

#[gpui_kit::test]
fn basilisk_brightness_discards_a_reply_after_a_profile_switch(cx: &mut TestAppContext) {
    with_studio(cx, 980., 620., |view, w, cx| {
        let inventory = |active| {
            let mut inv = reading(&["razer:B2222"]);
            let d = &mut inv.devices[0];
            d.location = Some(42);
            d.vendor_id = 0x1532;
            d.product_id = 0x00ab;
            let p = d.onboard.as_mut().unwrap();
            p.active = active;
            p.buttons = super::snapshots::razer_buttons(active);
            inv
        };
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, inventory(3));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("device-settings", cx);
        w.click("mouse-lighting", cx);
        w.click("lighting-read", cx);
        assert_eq!(w.find("brightness-context").label(), Some("Profil actif 3 · Lecture seule"));
        let before = view.read(cx).live.as_ref().unwrap().preview_token;
        w.click("read-colors", cx);
        assert!(w.try_find("read-brightness").is_none());
        assert!(w.try_find("read-colors").is_none());
        view.update(cx, |studio, cx| {
            use neuron_devices::razer::brightness::Effect::{Other, Static};
            let token = studio.live.as_ref().unwrap().preview_token;
            assert_eq!(token, before + 1);
            let colors = neuron_io::MouseLighting::BasiliskColors {
                wheel: Static([0, 0, 0]),
                logo: Other,
                underglow: Static([0, 1, 255]),
            };
            studio.finish_brightness(token, Ok(colors), cx);
        });
        w.render_frame(cx);
        assert_eq!(w.find("brightness-context").label(), Some("Profil 3 · actif lors de la lecture · Lecture seule"));
        assert_eq!(w.find("read-colors").label(), Some("Relire les effets"));
        assert_eq!(w.find("color-logo").label(), Some("Logo · Autre effet"));
        assert_eq!(w.find("color-wheel").label(), Some("Molette · #000000"));
        assert_eq!(w.find("color-base").label(), Some("Contour du socle · #0001FF"));
        w.click("read-brightness", cx);
        view.update(cx, |studio, cx| {
            let token = studio.live.as_ref().unwrap().preview_token;
            studio.live.as_mut().unwrap().update(&mut studio.session, inventory(1));
            let reading = neuron_io::MouseLighting::Basilisk { wheel: 0, logo: 96, underglow: 255 };
            studio.finish_brightness(token, Ok(reading), cx);
        });
        w.render_frame(cx);
        assert!(w.try_find("brightness-base").is_none());
        let live = view.read(cx).live.as_ref().unwrap();
        assert_eq!(live.test_scans, 0);
        assert!(live.test_command.is_none());
    });
}

#[gpui_kit::test]
fn naga_brightness_demo_requires_a_click_and_labels_each_zone(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.session.expand_demo();
            studio.session.select_slot(2);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("device-settings", cx);
        w.click("mouse-lighting", cx);
        w.click("lighting-read", cx);
        assert_eq!(w.find("read-colors").label(), Some("Simuler les effets"));
        assert_eq!(w.find("read-brightness").label(), Some("Simuler la luminosité"));
        assert!(w.try_find("brightness-wheel").is_none());
        w.click("read-brightness", cx);
        assert_eq!(w.find("brightness-wheel").label(), Some("Molette · 85 · 0x55"));
        assert_eq!(w.find("brightness-logo").label(), Some("Logo · 64 · 0x40"));
        assert_eq!(w.find("brightness-plate").label(), Some("Plaque latérale · 12 boutons · 128 · 0x80"));
        assert!(view.read(cx).live.is_none());
        w.press("escape", cx);
        w.click("device-settings", cx);
        w.click("mouse-lighting", cx);
        w.click("lighting-read", cx);
        assert!(w.try_find("brightness-logo").is_none());
    });
}

#[gpui_kit::test]
fn naga_brightness_checks_the_target_and_discards_late_replies(cx: &mut TestAppContext) {
    use neuron_io::MouseLighting;
    with_studio(cx, 980., 620., |view, w, cx| {
        let inventory = |port| {
            let mut inv = reading(&["1532:00e8"]);
            let d = &mut inv.devices[0];
            d.id = "razer:NAGA123".into();
            d.serial = Some("NAGA123".into());
            d.location = Some(port);
            d.vendor_id = 0x1532;
            d.product_id = 0x00e8;
            d.mouse_settings = super::mouse_settings::demo();
            d.polling_hz = Some(1000);
            d.dpi = Some(1600);
            d.dpi_stage = Some(1);
            d.dpi_stages = vec![1600, 3200];
            d.onboard.as_mut().unwrap().profiles = vec![1, 2, 3, 4, 5];
            inv
        };
        let data = MouseLighting::Naga { wheel: 0, logo: 255, plate12: None };
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            for issue in ["port", "bluetooth", "unconfirmed", "sleep"] {
                let mut inv = inventory(42);
                let d = &mut inv.devices[0];
                match issue {
                    "port" => d.location = None,
                    "bluetooth" => d.bluetooth = true,
                    "unconfirmed" => {
                        inv.units.met(&d.id, &d.connection, d.location);
                        d.serial = None;
                    }
                    _ => d.asleep = true,
                }
                studio.live.as_mut().unwrap().update(&mut studio.session, inv);
                assert!(studio.brightness_target().is_none());
            }
            studio.live.as_mut().unwrap().update(&mut studio.session, inventory(42));
            cx.notify();
        });
        w.render_frame(cx);
        let token = |cx: &App| view.read(cx).live.as_ref().unwrap().preview_token;
        let old = token(cx);
        w.click("device-settings", cx);
        assert!(w.find(("option", 4usize)).visible());
        let bottom = w.find("rename-device").bounds().bottom();
        assert!(bottom <= w.viewport_size().height - px(10.), "bottom={bottom:?}");
        w.click("mouse-lighting", cx);
        w.click("lighting-read", cx);
        assert_eq!(token(cx), old);
        assert_eq!(w.find("read-brightness").label(), Some("Lire la luminosité"));
        w.click("read-brightness", cx);
        assert!(w.try_find("read-brightness").is_none());
        w.click("lighting-preview", cx);
        assert!(matches!(
            view.read(cx).modal,
            Some(super::editor::Op::Brightness(_, super::brightness::State::Loading(_)))
        ));
        assert!(w.try_find("light-save").is_none());
        let first = token(cx);
        w.press("escape", cx);
        w.click("device-settings", cx);
        w.click("mouse-lighting", cx);
        w.click("lighting-read", cx);
        w.click("read-brightness", cx);
        let second = token(cx);
        assert!(second > first && first > old);
        view.update(cx, |studio, cx| studio.finish_brightness(first, Ok(data), cx));
        w.render_frame(cx);
        assert!(w.try_find("brightness-logo").is_none());
        view.update(cx, |studio, cx| studio.finish_brightness(second, Ok(data), cx));
        w.render_frame(cx);
        assert_eq!(w.find("brightness-wheel").label(), Some("Molette · 0 · 0x00"));
        assert_eq!(w.find("brightness-logo").label(), Some("Logo · 255 · 0xFF"));
        assert_eq!(w.find("brightness-plate").label(), Some("Plaque latérale · 12 boutons · Non lue"));
        w.click("read-brightness", cx);
        let third = token(cx);
        view.update(cx, |studio, cx| {
            studio.live.as_mut().unwrap().update(&mut studio.session, inventory(43));
            studio.finish_brightness(third, Ok(data), cx);
        });
        w.render_frame(cx);
        assert!(w.try_find("brightness-wheel").is_none());
        w.press("escape", cx);
        w.click("device-settings", cx);
        w.click("mouse-lighting", cx);
        w.click("lighting-read", cx);
        w.click("read-brightness", cx);
        let last = token(cx);
        view.update(cx, |studio, cx| {
            studio.inventory_changed(cx);
            studio.finish_brightness(last, Ok(data), cx);
        });
        w.render_frame(cx);
        assert!(w.try_find("brightness-logo").is_none());
        let live = view.read(cx).live.as_ref().unwrap();
        assert!(live.test_command.is_none());
        assert_eq!(live.test_scans, 0);
    });
}

#[gpui_kit::test]
fn naga_brightness_needs_no_profile_and_blocks_conflicting_operations(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&["1532:00e8"]);
            let d = &mut inv.devices[0];
            d.id = "razer:NAGA123".into();
            d.serial = Some("NAGA123".into());
            d.location = Some(42);
            d.vendor_id = 0x1532;
            d.product_id = 0x00e8;
            d.onboard = None;
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("device-settings", cx);
        w.click("mouse-lighting", cx);
        w.click("lighting-read", cx);
        assert!(w.find("read-brightness").visible());
        for scanning in [true, false] {
            view.update(cx, |studio, cx| {
                let live = studio.live.as_mut().unwrap();
                live.busy = scanning;
                live.pending = (!scanning).then_some("Enregistrement…");
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find("read-brightness").is_none());
        }
        view.update(cx, |studio, cx| {
            let live = studio.live.as_mut().unwrap();
            assert_eq!(live.preview_token, 0);
            live.pending = None;
            cx.notify();
        });
        w.render_frame(cx);
        w.click("read-brightness", cx);
        view.update(cx, |studio, cx| {
            let token = studio.live.as_ref().unwrap().preview_token;
            studio.finish_brightness(token, Err("Lecture impossible.".into()), cx);
        });
        w.render_frame(cx);
        assert_eq!(w.find("read-brightness").label(), Some("Lire la luminosité"));
        assert_eq!(w.find("read-colors").label(), Some("Lire les effets"));
        assert!(w.try_find("brightness-wheel").is_none());
        w.click("read-colors", cx);
        let token = view.read(cx).live.as_ref().unwrap().preview_token;
        view.update(cx, |studio, cx| {
            use neuron_devices::razer::brightness::Effect::{Static, Wave};
            studio.finish_brightness(
                token,
                Ok(neuron_io::MouseLighting::NagaColors {
                    wheel: Static([0, 0, 1]),
                    logo: Wave,
                    plate12: Some(Static([100, 110, 120])),
                }),
                cx,
            );
        });
        w.render_frame(cx);
        assert_eq!(w.find("color-logo").label(), Some("Logo · Vague"));
        assert!(w.find("brightness-context").label().unwrap().contains("expérimentale"));
        w.click("import-colors", cx);
        assert!(w.find("brightness-context").label().unwrap().contains("peuvent différer"));
        assert!(w.find("confirm-import").bounds().bottom() <= w.viewport_size().height);
        w.click("confirm-import", cx);
        assert!(w.find(("light-zone", 2usize)).visible());
        let live = view.read(cx).live.as_ref().unwrap();
        assert_eq!(live.preview_token, token);
        assert_eq!(live.test_scans, 0);
        assert!(live.test_command.is_none());
    });
}

#[gpui_kit::test]
fn mouse_settings_naga_demo_shows_precision_read_only(cx: &mut TestAppContext) {
    use neuron_devices::razer::mouse::Setting::*;
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.session.expand_demo();
            cx.notify();
        });
        w.render_frame(cx);
        w.press("cmd-d", cx);
        w.input("Naga", cx);
        w.press("enter", cx);
        assert!(view.read(cx).session.unit().kind == super::Device::Naga);
        w.click("device-settings", cx);
        w.click("mouse-wheel", cx);
        let mode = w.find(("mouse-option", Wheel as usize));
        assert_eq!(mode.label(), Some("Précision (48 crans) · à confirmer"));
        assert_eq!(mode.selected(), Some(true));
        for key in [Wheel, SmartReel] {
            w.click(("mouse-option", key as usize), cx);
            for n in 0..=2usize {
                assert!(w.try_find(("mouse-value", n)).is_none());
            }
            assert!(w.try_find("apply-mouse").is_none());
            w.press("enter", cx);
        }
        w.click(("mouse-option", Acceleration as usize), cx);
        assert!(w.try_find(("mouse-value", 2usize)).is_none());
        w.click(("mouse-value", 0usize), cx);
        w.click("apply-mouse", cx);
        let settings = &view.read(cx).session.unit().reading.as_ref().unwrap().mouse_settings;
        assert_eq!(settings[&Wheel], 2);
        assert_eq!(settings[&Acceleration], 0);
    });
}

#[gpui_kit::test]
fn mouse_settings_only_offer_readable_groups_and_open_the_first_available_row(cx: &mut TestAppContext) {
    use neuron_devices::razer::mouse::Setting::*;
    with_studio(cx, 1060., 680., |view, w, cx| {
        for (setting, id, absent) in
            [(Acceleration, "mouse-wheel", "mouse-power"), (LowPowerPercent, "mouse-power", "mouse-wheel")]
        {
            view.update(cx, |studio, cx| {
                let s = &mut studio.session;
                let mut settings = super::mouse_settings::demo();
                settings.retain(|k, _| *k == setting);
                s.units[s.slot].reading.as_mut().unwrap().mouse_settings = settings;
                cx.notify();
            });
            w.render_frame(cx);
            w.click("device-settings", cx);
            assert!(w.try_find(absent).is_none());
            w.click(id, cx);
            assert_eq!(w.find(("mouse-option", setting as usize)).selected(), Some(true));
            w.press("escape", cx);
        }
    });
}

#[gpui_kit::test]
fn mouse_settings_naga_reading_invalidates_a_pending_wheel_binding(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            let mut inv = reading(&["35ef:0012", "1532:00e8"]);
            let naga = &mut inv.devices[1];
            naga.id = "razer:TEST".into();
            naga.serial = Some("TEST".into());
            naga.location = Some(42);
            naga.mouse_settings = super::mouse_settings::demo();
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            cx.notify();
        });
        w.render_frame(cx);
        w.press("enter", cx);
        w.click("kind-cpu", cx);
        w.input("Naga", cx);
        w.press("enter", cx);
        w.click(("wheel-mode", 2usize), cx);
        view.update(cx, |studio, cx| {
            studio.session.sync_wheels(|_, _| Some(2));
            cx.notify();
        });
        w.render_frame(cx);
        for i in 0..3usize {
            assert!(w.try_find(("wheel-mode", i)).is_none());
        }
        w.click("apply", cx);
        assert!(view.read(cx).picker.is_some());
        assert!(!view.read(cx).dirty(0));
    });
}

#[gpui_kit::test]
fn mouse_settings_wheel_can_be_bound_without_moving_the_wheel(cx: &mut TestAppContext) {
    use neuron_core::{Action, DeviceCommand, WheelMode};
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.session.select_slot(1);
            cx.notify()
        });
        w.render_frame(cx);
        w.press("enter", cx);
        w.click("kind-cpu", cx);
        w.click(("target", 0usize), cx);
        w.click(("wheel-mode", 2usize), cx);
        w.click("apply", cx);
        let s = &view.read(cx).session;
        assert_eq!(
            s.visible_binding(s.selected),
            Some(&Action::Device {
                device: super::model::MOUSE.into(),
                command: DeviceCommand::Wheel { mode: WheelMode::Toggle }
            })
        );
        assert_eq!(
            s.units[0].reading.as_ref().unwrap().mouse_settings[&neuron_devices::razer::mouse::Setting::Wheel],
            0
        );
    });
}

#[gpui_kit::test]
fn mouse_settings_five_profiles_fit_and_replacing_the_mouse_invalidates_the_edit(cx: &mut TestAppContext) {
    with_studio(cx, 1060., 680., |view, w, cx| {
        let inventory = |location| {
            let mut inv = reading(&["razer:B2222"]);
            let d = &mut inv.devices[0];
            d.location = Some(location);
            d.mouse_settings = super::mouse_settings::demo();
            d.polling_hz = Some(1000);
            d.onboard.as_mut().unwrap().profiles = vec![1, 2, 3, 4, 5];
            inv
        };
        view.update(cx, |studio, cx| {
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, inventory(42));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("device-settings", cx);
        let bottom = w.find("rename-device").bounds().bottom();
        assert!(bottom <= w.viewport_size().height - px(10.), "bottom={bottom:?}");
        assert!(w.find("mouse-wheel").bounds().bottom() <= w.find("mouse-power").bounds().top());
        w.click("mouse-wheel", cx);
        w.click(("mouse-value", 1usize), cx);
        w.press("enter", cx);
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
        view.update(cx, |studio, cx| {
            studio.live.as_mut().unwrap().update(&mut studio.session, inventory(43));
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.try_find("apply-mouse").is_none());
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    });
}

#[gpui_kit::test]
fn mouse_settings_wheel_notification_keeps_the_loaded_inactive_slot(cx: &mut TestAppContext) {
    use super::razer::Load;
    use neuron_devices::razer::mouse::Setting::Wheel;
    with_studio(cx, 1060., 680., |view, _, cx| {
        view.update(cx, |studio, _| {
            let s = &mut studio.session;
            let p = s.units[0].reading.as_mut().unwrap().razer.as_mut().unwrap();
            p.selected = 1;
            p.explicit = true;
            assert!(p.shown().state == Load::Ready && p.shown().number != p.active);
            for mode in [Some(1), None, Some(0)] {
                s.sync_wheels(|_, _| mode);
                let r = s.units[0].reading.as_ref().unwrap();
                assert_eq!(r.mouse_settings.get(&Wheel).copied(), mode);
                let p = r.razer.as_ref().unwrap();
                assert!(p.selected == 1 && p.shown().state == Load::Ready);
            }
        })
    });
}

#[gpui_kit::test]
fn mouse_comparison_excludes_drafts_and_preserves_the_preview(cx: &mut TestAppContext) {
    use super::{editor::Op, native::Value};
    use neuron_devices::razer::mapping::Action;
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.session.native = true;
            studio.select_native_profile(1, cx);
            let s = &mut studio.session;
            s.selected = s.controls().iter().position(|c| c.position == 3).unwrap();
            s.stage(Value::Button(Action::Disabled));
            assert_eq!(s.native_count(), 1);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("native-profiles", cx);
        w.click("compare-mouse", cx);
        assert!(matches!(view.read(cx).modal, Some(Op::CompareMouse(_))));
        assert_eq!(w.find(("compare-slot", 1usize)).selected(), Some(true));
        assert!(w.try_find(("comparison-row", 0usize)).is_none());
        let label = w.find(("comparison-row", 8usize)).label().unwrap().to_string();
        assert!(label.contains("F13") && !label.contains("Désactivé"), "{label}");
        w.click(("compare-filter", 1usize), cx);
        assert!(w.find(("comparison-row", 0usize)).visible());
        w.press("escape", cx);
        let s = &view.read(cx).session;
        assert_eq!(s.native_number(), Some(2));
        assert_eq!(s.native_profiles().unwrap().active, 1);
        assert_eq!(s.native_count(), 1);
        assert_eq!(s.control().position, 3);
    });
}

#[gpui_kit::test]
fn mouse_comparison_discards_late_replies_and_invalidates_on_refresh(cx: &mut TestAppContext) {
    use super::{editor::Op, mouse_comparison::Saved};
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            let mut inv = reading(&["razer:B2222"]);
            inv.devices[0].location = Some(42);
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            studio.session.native = true;
            studio.select_native_profile(2, cx);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("manage-native", cx);
        w.click("compare-mouse", cx);
        assert_eq!(w.find(("compare-slot", 1usize)).selected(), Some(true));
        let old = view.read(cx).live.as_ref().unwrap().preview_token;
        w.click(("compare-slot", 3usize), cx);
        assert_eq!(w.find(("compare-slot", 3usize)).selected(), Some(true));
        view.update(cx, |studio, cx| {
            let token = studio.live.as_ref().unwrap().preview_token;
            let source = studio.session.native_profiles().unwrap().slots[0].mappings.clone();
            assert!(!source.is_empty());
            studio.finish_mouse_comparison(old, Err("late".into()));
            studio.finish_mouse_comparison(
                token,
                Ok([5, 3].map(|n| Saved { buttons: source.clone(), dpi: super::demo::presets(n) })),
            );
            cx.notify();
        });
        w.render_frame(cx);
        w.click(("compare-filter", 1usize), cx);
        assert!(w.find(("comparison-row", 0usize)).visible());
        view.update(cx, |studio, cx| {
            studio.live.as_mut().unwrap().busy = true;
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.try_find(("comparison-row", 0usize)).is_none());
        assert!(matches!(view.read(cx).modal, Some(Op::CompareMouse(_))));
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
        assert_eq!(view.read(cx).session.native_number(), Some(5));
    });
}

#[gpui_kit::test]
fn mouse_comparison_copies_both_layers_to_one_undo_step(cx: &mut TestAppContext) {
    use super::native::Value;
    use neuron_devices::razer::mapping::Action;
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            studio.session.native = true;
            studio.select_native_profile(1, cx);
            let s = &mut studio.session;
            s.selected = s.controls().iter().position(|c| c.position == 5).unwrap();
            s.stage(Value::Button(Action::Disabled));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("native-profiles", cx);
        w.click("compare-mouse", cx);
        let row = |i: usize| ("comparison-row", i);
        assert!(w.find(row(10)).label().unwrap().contains("brouillon"));
        assert_eq!(w.find(row(10)).checked(), None);
        assert_eq!(w.find(row(8)).role(), Some(gpui_kit::Role::CheckBox));
        assert_eq!(w.find(row(8)).checked(), Some(false));
        w.click(row(8), cx);
        assert_eq!(w.find(row(8)).checked(), Some(true));
        w.click(("compare-filter", 1usize), cx);
        assert_eq!(w.find(row(8)).checked(), Some(true));
        w.click(("compare-filter", 0usize), cx);
        w.click(row(20), cx);
        assert!(w.find("stage-comparison").label().unwrap().contains("(2)"));
        assert_eq!(view.read(cx).session.native_count(), 1);
        // An external change to the pre-existing draft must block the whole batch.
        let mut other = Action::Media { media: neuron_core::MediaKey::NextTrack };
        for conflict in [true, false] {
            view.update(cx, |studio, cx| {
                let s = &mut studio.session;
                let profiles = s.units[s.slot].reading.as_mut().unwrap().razer.as_mut().unwrap();
                let button = profiles.slots[1].mappings.iter_mut().find(|b| b.button == 5).unwrap();
                std::mem::swap(&mut button.normal, &mut other);
                assert_eq!(s.native_conflicts(), conflict);
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(w.try_find("stage-comparison").is_none(), conflict);
        }
        w.click("stage-comparison", cx);
        view.update(cx, |studio, _| {
            assert!(studio.modal.is_none());
            let s = &mut studio.session;
            assert_eq!(s.native_number(), Some(2));
            assert_eq!(s.native_profiles().unwrap().active, 1);
            assert!(s.native_profiles().unwrap().explicit);
            assert_eq!(s.control().position, 5);
            let locations = |s: &super::Session| s.draft().unwrap().changes().map(|(at, _, _)| at).collect::<Vec<_>>();
            assert_eq!(locations(s), [(0, 3), (0, 5), (1, 3)]);
            for (at, _, now) in s.draft().unwrap().changes() {
                if at.1 == 3 {
                    assert_eq!(now.detail(), "F13");
                }
            }
            s.undo_native(false);
            assert_eq!(locations(s), [(0, 5)]);
            s.undo_native(true);
            assert_eq!(s.native_count(), 3);
            assert!(!s.native_conflicts());
        });
    });
}

#[gpui_kit::test]
fn mouse_comparison_checks_naga_plate_ids_and_rejects_an_entire_stale_batch(cx: &mut TestAppContext) {
    use super::{demo, mouse_comparison::Saved};
    use neuron_devices::razer::mapping::Action;
    with_studio(cx, 1060., 680., |view, _, cx| {
        view.update(cx, |studio, _| {
            let mut inv = reading(&["1532:00e8"]);
            inv.devices[0].naga_plate_buttons = Some(6);
            inv.devices[0].id = "razer:X2222".into();
            inv.devices[0].serial = Some("X2222".into());
            inv.devices[0].location = Some(42);
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            let s = &mut studio.session;
            s.native = true;
            let controls = &s.native_profiles().unwrap().shown().mappings;
            let mut pair = [1, 2].map(|n| Saved { buttons: controls.clone(), dpi: demo::presets(n) });
            let source = &mut pair[1].buttons;
            source.reverse();
            for id in [4, 57, 64, 80] {
                source.iter_mut().find(|b| b.button == id).unwrap().normal =
                    Action::Media { media: neuron_core::MediaKey::NextTrack };
            }
            for id in [1, 57] {
                assert_eq!(
                    s.can_copy_mouse_button(&pair, (0, id)),
                    Err("Modifie le clic gauche ou l’accès Hypershift directement dans l’éditeur.")
                );
            }
            let selected = [(0, 4), (0, 80)].into();
            let mut bad = pair.clone();
            bad[0].buttons.iter_mut().find(|b| b.button == 80).unwrap().normal = Action::Disabled;
            assert!(!s.stage_mouse_buttons(&bad, &selected));
            let mut bad = pair.clone();
            bad[1].buttons.iter_mut().find(|b| b.button == 80).unwrap().normal =
                Action::Unknown { kind: 42, data: vec![] };
            assert!(!s.stage_mouse_buttons(&bad, &selected));
            let mut bad = pair.clone();
            let duplicate = bad[1].buttons.iter().find(|b| b.button == 80).unwrap().clone();
            bad[1].buttons.push(duplicate);
            assert!(!s.stage_mouse_buttons(&bad, &selected));
            assert!(!s.native_dirty());
            assert!(s.stage_mouse_buttons(&pair, &selected));
            assert!(!s.stage_mouse_buttons(&pair, &selected));
            assert_eq!(s.draft().unwrap().changes().map(|(at, _, _)| at).collect::<Vec<_>>(), [(0, 4), (0, 80)]);
            s.undo_native(false);
            assert!(!s.native_dirty());
            assert_eq!(s.native_profiles().unwrap().active, 1);
            assert!(studio.live.as_ref().unwrap().test_command.is_none());
        });
    });
}

#[gpui_kit::test]
fn mouse_comparison_clears_picks_when_changing_source_and_blocks_pending_scans(cx: &mut TestAppContext) {
    use super::{demo, mouse_comparison::Saved, snapshots::razer_buttons};
    with_studio(cx, 1060., 680., |view, w, cx| {
        view.update(cx, |studio, cx| {
            let mut inv = reading(&["razer:B2222"]);
            inv.devices[0].location = Some(42);
            studio.prepare_live();
            studio.live.as_mut().unwrap().update(&mut studio.session, inv);
            studio.session.native = true;
            studio.compare_mouse(3, w, cx);
            let token = studio.live.as_ref().unwrap().preview_token;
            studio.finish_mouse_comparison(
                token,
                Ok([1, 3].map(|n| Saved { buttons: razer_buttons(n), dpi: demo::presets(n) })),
            );
            cx.notify();
        });
        w.render_frame(cx);
        w.click(("comparison-row", 9usize), cx);
        assert!(w.find("stage-comparison").visible());
        w.click(("compare-slot", 5usize), cx);
        view.update(cx, |studio, cx| {
            let token = studio.live.as_ref().unwrap().preview_token;
            studio.finish_mouse_comparison(
                token,
                Ok([1, 5].map(|n| Saved { buttons: razer_buttons(if n == 5 { 3 } else { 1 }), dpi: demo::presets(n) })),
            );
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.try_find("stage-comparison").is_none());
        assert_eq!(w.find(("comparison-row", 9usize)).checked(), Some(false));
        w.click(("comparison-row", 9usize), cx);
        assert!(w.find("stage-comparison").visible());
        for saving in [true, false] {
            view.update(cx, |studio, cx| {
                studio.live.as_mut().unwrap().docs.saving = saving;
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(w.try_find("stage-comparison").is_none(), saving);
        }
        view.update(cx, |studio, cx| {
            studio.live.as_mut().unwrap().busy = true;
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.try_find("stage-comparison").is_none());
        w.press("escape", cx);
        assert!(!view.read(cx).session.native_dirty());
        assert!(view.read(cx).live.as_ref().unwrap().test_command.is_none());
    });
}
