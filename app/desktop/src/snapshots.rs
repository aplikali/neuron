//! Optional native render checks, activated only for a dedicated snapshot run.
use super::*;
use gpui_kit::{InputEvent as _, test::TestWindowExt};
use std::time::Duration;

pub fn capture(window: &mut Window, cx: &Context<Studio>) {
    let Some(dir) = std::env::var_os("NEURON_SNAPSHOTS").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&dir).unwrap();
    cx.spawn_in(window, async move |view, cx| {
        if std::env::args_os().any(|a| a == "--points-views") {
            view.update_in(cx, |studio, w, cx| {
                w.resize(size(px(980.), px(620.)));
                let slot = studio.session.units.len();
                studio.session.units.push(demo::tartarus());
                studio.session.select_slot(slot);
                studio.session.native = true;
                cx.notify();
            })
            .unwrap();
            cx.background_executor().timer(Duration::from_millis(360)).await;
            cx.update(|w, cx| {
                w.render_frame(cx);
                w.click(("tile", 22usize), cx);
                w.click("read-key-points", cx);
                w.click(("razer-layer", 1usize), cx);
                w.click("read-key-points", cx);
                w.render_frame(cx);
                w.render_to_image().unwrap().save(dir.join("points-comparison.png")).unwrap();
                cx.quit();
            })
            .unwrap();
            return;
        }
        let scenes = [
            "brightness-start",
            "basilisk-settings",
            "basilisk-lighting",
            "basilisk-brightness",
            "basilisk-levels-review",
            "basilisk-colors",
            "basilisk-import",
            "basilisk-preview",
            "basilisk-review-light",
            "naga-settings",
            "naga-lighting",
            "naga-brightness",
            "naga-colors",
            "naga-effects-review",
            "naga-preview",
            "naga-review-light",
            "naga-spectrum",
            "naga-models",
            "naga-presets",
            "naga-palette",
            "naga-import-model",
            "naga-rename-model",
            "naga-update-model",
            "pad-light-settings",
            "pad-lighting",
            "pad-backlight",
            "mouse",
            "mouse-comparison",
            "mouse-copy",
            "preferences-dark",
            "preferences-light",
            "shortcuts",
            "shortcut-search",
            "shortcut-edit",
            "shortcut-actions",
            "script-library",
            "script-console-closed",
            "script-console",
            "script-console-cleared",
            "script-draft",
            "script-preview",
            "script-preview-error",
            "script-error",
            "module-completion",
            "settings",
            "rename-device",
            "device-renamed",
            "prepare-signal",
            "assignment",
            "action-search",
            "assign-profile",
            "assign-text",
            "assign-script",
            "action-completion",
            "assign-device",
            "device-dpi",
            "device-layers",
            "device-macro",
            "hypershift",
            "on-device",
            "hold",
            "compare",
            "devices",
            "picker",
            "keyboard",
            "defy-offboard",
            "defy-offboard-edit",
            "native",
            "native-superkey",
            "native-superkey-layer",
            "native-macro",
            "layers",
            "layer-menu",
            "library",
            "test",
            "scripts",
            "photo",
            "photo-small",
            "small",
            "defy-small",
            "defy-zoom",
            "native-small",
            "named-twins",
            "profile-bindings",
            "profile-binding-filter",
            "profile-binding-remove",
            "connected",
            "profile-apps",
            "profile-transfer",
            "connected-defy",
            "edit-layers",
            "draft",
            "razer-native",
            "razer-profiles",
            "razer-profile-number",
            "razer-preview",
            "native-delete-menu",
            "native-actions",
            "native-clutch",
            "native-side-scroll",
            "native-save",
            "native-drafts",
            "native-draft-details",
            "native-manage",
            "native-activate",
            "automatic-profiles",
            "defy-studio",
            "defy-key-layers",
            "defy-key-active",
            "defy-key-refresh",
            "defy-activation",
            "automatic-layers",
            "workspace-neuron",
            "workspace-devices",
            "naga",
            "prepare-hypershift",
            "naga-2",
            "naga-search",
            "naga-6",
            "naga-12",
            "tartarus",
            "tartarus-v2",
            "tartarus-v2-small",
            "tartarus-keymaps",
            "tartarus-select",
            "tartarus-mode",
            "tartarus-center",
            "tartarus-directions",
            "tartarus-keyboard",
            "tartarus-center-preview",
            "tartarus-side",
            "tartarus-orientation",
            "tartarus-sticks",
            "tartarus-monitor",
            "tartarus-dial",
            "tartarus-tuning",
            "tartarus-small",
            "tartarus-shortcut",
            "defy-thumb",
            "defy",
            "basilisk",
            "basilisk-side",
            "inventory-asleep",
            "inventory-awake",
            "api-urls",
            "api-hold",
            "dpi-settings",
            "mouse-polling",
            "mouse-wheel",
            "mouse-power",
            "mouse-threshold-light",
            "dpi-current",
            "dpi-presets",
            "dpi-review",
            "device-targets",
            "device-dpi-stage",
            "device-tartarus-profiles",
            "configuration-backup",
            "configuration-saved",
            "recovery-list",
            "recovery-review",
            "recovery-done",
            "air75",
            "air75-via",
            "air75-search",
            "air75-selected",
            "air75-comparison",
            "air75-layer-filter",
            "air75-edit",
            "air75-action",
            "air75-base",
            "air75-signal",
            "air75-signal-sources",
            "air75-shared",
            "air75-sources",
            "air75-refresh",
            "air75-refreshed",
            "air75-guide-return",
            "air75-layers",
            "air75-fn",
            "mac-iso",
            "mac-iso-positions",
            "mac-iso-search",
            "generic-full",
            "generic-tkl",
            "generic-tkl-iso",
        ];
        let comparison = std::env::args_os().any(|a| a == "--comparison-views");
        let focused = std::env::args_os().any(|a| a == "--device-views");
        let keyboards = std::env::args_os().any(|a| a == "--keyboard-views");
        let start = if std::env::args_os().any(|a| a == "--brightness-views") {
            "brightness-start"
        } else if keyboards {
            "recovery-done"
        } else if focused {
            "workspace-devices"
        } else {
            "mouse"
        };
        for name in scenes.into_iter().skip_while(|name| *name != start) {
            if focused {
                // Capture the contoured highlight at both normal and minimum window sizes.
                view.update_in(cx, |studio, _, cx| {
                    let id = match name {
                        "naga-2" => "plate2_2",
                        "naga-6" => "plate6_6",
                        "naga-12" => "side_11",
                        "tartarus" => "key_20",
                        "tartarus-v2" => "key_23",
                        "tartarus-v2-small" => "key_27",
                        "tartarus-small" => "key_11",
                        "defy-thumb" => "key:f1",
                        "basilisk-side" => "forward",
                        _ => "",
                    };
                    studio.hovered = studio.session.controls().iter().position(|c| c.id.0 == id);
                    cx.notify();
                })
                .unwrap();
            }
            if name != start || start == "mouse" {
                cx.background_executor().timer(Duration::from_millis(360)).await;
                // The window may be occluded, in which case macOS can suppress frame callbacks.
                cx.update(|w, cx| {
                    if name == "pad-backlight" {
                        w.click("pad-read-light", cx);
                    }
                    if name == "pad-lighting" {
                        w.click("pad-lighting", cx);
                    }
                    if name == "mouse-copy" {
                        w.click(("comparison-row", 8usize), cx);
                        w.click(("comparison-row", 20usize), cx);
                    }
                    if name == "generic-tkl" {
                        w.click(("keyboard-format", 1usize), cx);
                    }
                    if name == "generic-tkl-iso" {
                        w.click(("keyboard-guide", 1usize), cx);
                    }
                    if matches!(name, "naga-lighting" | "basilisk-lighting") {
                        w.click("mouse-lighting", cx);
                    }
                    if matches!(name, "naga-brightness" | "basilisk-brightness") {
                        w.click("lighting-read", cx);
                        w.click("read-brightness", cx);
                    }
                    if matches!(name, "basilisk-levels-review" | "naga-effects-review") {
                        w.click("lighting-compare", cx);
                    }
                    if matches!(name, "basilisk-colors" | "naga-preview") {
                        w.click("lighting-read", cx);
                    }
                    if matches!(name, "basilisk-colors" | "naga-colors") {
                        w.click("read-colors", cx);
                    }
                    if name == "basilisk-import" {
                        w.click("import-colors", cx);
                    }
                    if matches!(name, "basilisk-preview" | "naga-preview") {
                        if name == "naga-preview" {
                            w.click("import-colors", cx);
                        }
                        w.click("confirm-import", cx);
                        w.click(("light-zone", 2usize), cx);
                        w.click(("light-swatch", 8usize), cx);
                        w.click(("light-motion", 1usize), cx);
                    }
                    if matches!(name, "naga-review-light" | "basilisk-review-light") {
                        w.click(("light-motion", 0usize), cx);
                        w.click("light-review", cx);
                        w.click(("light-scope", 1usize), cx);
                    }
                    if name == "naga-spectrum" {
                        w.click("light-back", cx);
                        w.click(("light-motion", 1usize), cx);
                        w.click(("light-zone", 0usize), cx);
                        w.click(("light-motion", 2usize), cx);
                    }
                    if name == "naga-models" {
                        w.click("light-library", cx);
                        w.click("light-library-name", cx);
                        w.input("Crépuscule", cx);
                        w.click("light-library-save", cx);
                    }
                    if name == "naga-presets" {
                        w.click("lighting-builtins", cx);
                    }
                    if name == "naga-palette" {
                        w.click(("light-preset", 1usize), cx);
                        w.click("preset-colors", cx);
                    }
                    if name == "naga-import-model" {
                        w.click("preset-cancel", cx);
                        w.click("lighting-saved", cx);
                        w.click("light-library-import", cx);
                    }
                    if name == "naga-rename-model" {
                        w.click("light-import-cancel", cx);
                        w.click(("light-library-rename", 0usize), cx);
                    }
                    if name == "naga-update-model" {
                        w.click("light-library-cancel", cx);
                        w.click("light-library-back", cx);
                        w.click(("light-motion", 0usize), cx);
                        w.click(("light-swatch", 1usize), cx);
                        w.click("light-library", cx);
                        w.click(("light-library-update", 0usize), cx);
                    }
                    if name == "air75-guide-return" {
                        w.click(("keyboard-guide", 0usize), cx);
                        w.click(("keyboard-key", 0x04usize), cx);
                        w.press("escape", cx);
                        w.click("native", cx);
                    }
                    if name == "air75-selected" {
                        w.click("native", cx);
                    }
                    if name == "air75-signal" {
                        w.press("cmd-f", cx);
                        w.input("p", cx);
                        w.press("enter", cx);
                    }
                    if name == "air75-shared" {
                        w.click(("via-position", 14usize), cx);
                    }
                    if matches!(name, "air75-sources" | "air75-signal-sources") {
                        w.click("via-sources", cx);
                    }
                    if name == "air75-action" {
                        w.click(("via-tab", 1usize), cx);
                        w.click(("via-target", 7usize), cx);
                    }
                    if name == "air75-fn" {
                        w.click(("via-slot", 79usize), cx);
                        w.click(("via-tab", 1usize), cx);
                        w.click(("via-target", 7usize), cx);
                    }
                    if name == "air75-edit" {
                        w.click(("via-slot", 47usize), cx);
                        w.click(("via-extra", 0x68usize), cx);
                    }
                    if name == "device-macro" {
                        w.click(("device-macro", 2usize), cx);
                    }
                    if name == "tartarus-select" {
                        w.click(("keymap", 3usize), cx);
                    }
                    if name == "tartarus-mode" {
                        w.click("mode-eight", cx);
                    }
                    if name == "tartarus-directions" {
                        w.click(("direction", 1usize), cx);
                        w.click(("direction-position", 0x1fusize), cx);
                    }
                    if name == "tartarus-keyboard" {
                        w.click("center-key", cx);
                    }
                    if name == "tartarus-center-preview" {
                        w.click(("center-position", 5usize), cx);
                    }
                    if name == "tartarus-side" {
                        w.click("stick-left", cx);
                    }
                    if name == "tartarus-orientation" {
                        w.click("stick-rotated", cx);
                    }
                    if name == "tartarus-tuning" {
                        w.click(("stick-mode", 0usize), cx);
                        w.click(("stick-turn", 1usize), cx);
                        w.click("stick-less", cx);
                        w.render_frame(cx);
                        let position = w.find("stick-dial").bounds().center() - point(px(0.), px(55.));
                        let event = MouseMoveEvent { position, pressed_button: None, modifiers: Modifiers::default() };
                        w.dispatch_event(event.to_platform_input(), cx);
                    }
                    if name == "device-tartarus-profiles" {
                        w.click(("device-profile", 3usize), cx);
                    }
                    if name == "native-superkey" {
                        w.click(("native-choice", 0usize), cx);
                    }
                    if name == "defy-offboard-edit" {
                        w.click(("offboard-key", Key::F17.usage() as usize), cx);
                    }
                    if name == "profile-binding-filter" {
                        w.input("naga", cx);
                    }
                    if name == "shortcut-search" {
                        w.input("creation defy", cx);
                    }
                    if name == "native-superkey-layer" {
                        w.click(("native-choice", 1usize), cx);
                    }
                    if name == "native-macro" {
                        w.click(("native-choice", 2usize), cx);
                    }
                    if name == "native-clutch" {
                        w.click(("native-choice", 6usize), cx);
                        w.input("1250", cx);
                        w.click("dpi-axes", cx);
                        w.input("925", cx);
                    }
                    if name == "native-side-scroll" {
                        w.click(("native-choice", 8usize), cx);
                    }
                    if name == "script-console-cleared" {
                        w.click("eraser", cx);
                    }
                    if name == "script-error" {
                        w.press("cmd-a", cx);
                        w.input("export function bonjour(event) {", cx);
                        w.press("enter", cx);
                        w.input("const message = ;", cx);
                        w.press("cmd-enter", cx);
                    }
                    if name == "assign-script" {
                        w.input("// Précision\nif (!event.repeat) {\n  precision.precision(event)\n}", cx);
                    }
                    w.render_frame(cx);
                    w.render_to_image().unwrap().save(dir.join(format!("{name}.png"))).unwrap();
                    if name == "script-error" {
                        w.click("module-call", cx);
                        w.press("cmd-a", cx);
                        w.input("messages.bonjour(event)", cx);
                        w.click(("module", 0usize), cx);
                        w.press("cmd-a", cx);
                        w.input("export function bonjour(event) {", cx);
                        w.press("enter", cx);
                        w.input("neuron.hud.", cx);
                    }
                    if name == "assign-script" {
                        w.press("cmd-a", cx);
                        w.input("// Afficher la touche\nneuron.hud.text(event.", cx);
                    }
                    if name == "script-preview" {
                        w.click("module-call", cx);
                        w.press("cmd-a", cx);
                        w.input("messages.absente(event)", cx);
                    }
                })
                .unwrap();
            }
            view.update_in(cx, |studio, w, cx| {
                match name {
                    "brightness-start" => {
                        w.resize(size(px(980.), px(620.)));
                        studio.session.select_slot(0);
                        studio.session.native = true;
                        studio.select_native_profile(1, cx);
                        studio.open_library(Library::DeviceSettings, w, cx);
                    }
                    "basilisk-levels-review" | "naga-effects-review" => {}
                    "basilisk-settings"
                    | "basilisk-lighting"
                    | "basilisk-brightness"
                    | "basilisk-colors"
                    | "basilisk-import" => {}
                    "basilisk-preview" => {}
                    "basilisk-review-light" => {
                        studio.close_op(w, cx);
                        studio.session.native = false;
                        let s = &mut studio.session;
                        let slot = s.units.iter().position(|u| u.kind == Device::Naga).unwrap_or_else(|| {
                            s.units.push(demo::unit(Device::Naga));
                            s.units.len() - 1
                        });
                        s.select_slot(slot);
                        studio.open_library(Library::DeviceSettings, w, cx);
                    }
                    "naga-settings" | "naga-lighting" | "naga-brightness" | "naga-colors" | "naga-preview"
                    | "naga-review-light" | "naga-spectrum" => {}
                    "naga-models" | "naga-presets" | "naga-palette" | "naga-import-model" | "naga-rename-model" => {}
                    "naga-update-model" => {
                        studio.close_op(w, cx);
                        let slot = studio.session.units.len();
                        studio.session.units.push(demo::tartarus());
                        studio.session.select_slot(slot);
                        studio.open_library(Library::DeviceSettings, w, cx);
                    }
                    "pad-light-settings" => {}
                    "pad-lighting" => {}
                    "pad-backlight" => cx.quit(),
                    "mouse" => {
                        if comparison {
                            w.resize(size(px(980.), px(620.)));
                        }
                        studio.session.native = true;
                        studio.compare_mouse(2, w, cx);
                    }
                    "mouse-comparison" => (),
                    "mouse-copy" if comparison => {
                        studio.close_op(w, cx);
                        let s = &mut studio.session;
                        let naga = s.units.iter().position(|u| u.kind == Device::Naga).unwrap();
                        s.select_slot(naga);
                        s.native = true;
                        studio.compare_mouse(2, w, cx);
                    }
                    "mouse-copy" => {
                        studio.close_op(w, cx);
                        studio.session.native = false;
                        studio.toggle_preference(preferences::Setting::Profile, w, cx);
                        studio.open_preferences(w, cx);
                    }
                    "preferences-dark" => {
                        studio.toggle_preference(preferences::Setting::Appearance, w, cx);
                        studio.toggle_preference(preferences::Setting::Layer, w, cx);
                        studio.open_preferences(w, cx);
                    }
                    "preferences-light" => {
                        studio.toggle_preference(preferences::Setting::Appearance, w, cx);
                        studio.close_op(w, cx);
                        let item = &mut studio.demo_shortcuts.shortcuts[1];
                        item.profiles = Some(vec!["Gaming".into(), "Création".into()]);
                        item.devices = Some(studio.session.units.iter().take(2).map(|u| u.id.clone()).collect());
                        studio.open_shortcuts(w, cx);
                    }
                    "shortcuts" => {}
                    "shortcut-search" => {
                        studio.filter.update(cx, |f, cx| f.set_value("", w, cx));
                        studio.edit_shortcut(Some(0), w, cx);
                    }
                    "shortcut-edit" => studio.change_shortcut(|e| e.step = shortcuts::Step::Action),
                    "shortcut-actions" => {
                        studio.shortcuts = None;
                        studio.switch(Page::Scripts, w, cx);
                    }
                    "script-library" => {
                        let console = &studio.modules.console;
                        console.push("Profil actif · Gaming", false);
                        console.push("Basilisk · Précision activée", false);
                        console.push("Basilisk · Précision relâchée", false);
                        console.push("F14 · ReferenceError: 'messages' is not defined", true);
                        studio.modules.runtime_error = console.acknowledge();
                    }
                    "script-console-closed" => studio.modules.console_open = true,
                    "script-console" => {}
                    "script-console-cleared" => {
                        studio.modules.console_open = false;
                        studio.modules.console = Default::default();
                        studio.modules.runtime_error = None;
                        studio.add_module("messages".into(), w, cx);
                        studio.check_module(cx);
                    }
                    "script-draft" | "script-preview" => studio.preview_module(cx),
                    "script-preview-error" => {
                        studio.modules.console_open = false;
                        studio.modules.console = Default::default();
                        studio.load_modules(false, w, cx);
                    }
                    "script-error" => {}
                    "module-completion" => {
                        studio.load_modules(true, w, cx);
                        studio.switch(Page::Configure, w, cx);
                        studio.open_library(Library::DeviceSettings, w, cx);
                    }
                    "settings" => {
                        studio.rename_device(w, cx);
                        studio.draft_name.update(cx, |f, cx| f.set_value("Basilisk blanche", w, cx));
                    }
                    "rename-device" => studio.confirm_op(w, cx),
                    "device-renamed" => {
                        studio.rename_device(w, cx);
                        studio.draft_name.update(cx, |f, cx| f.set_value("", w, cx));
                        studio.confirm_op(w, cx);
                        let s = &mut studio.session;
                        s.selected = s.controls().iter().position(|c| c.id.0 == "dpi_cycle").unwrap();
                        studio.popup = Some(point(w.viewport_size().width - px(225.), px(300.)));
                    }
                    "prepare-signal" => {
                        let s = &mut studio.session;
                        s.selected = s.controls().iter().position(|c| c.id.0 == "wheel_click").unwrap();
                        studio.popup = Some(point(w.viewport_size().width - px(225.), px(300.)));
                    }
                    "assignment" => studio.action_search.update(cx, |field, cx| {
                        field.set_value("profil", w, cx);
                        field.focus(w, cx);
                    }),
                    "action-search" => studio.open_picker(inspector::Kind::Profile, w, cx),
                    "assign-profile" => studio.open_picker(inspector::Kind::Text, w, cx),
                    "assign-text" => studio.open_picker(inspector::Kind::Script, w, cx),
                    "assign-script" => {}
                    "action-completion" => studio.open_picker(inspector::Kind::Device, w, cx),
                    "assign-device" => studio.choose_target(model::MOUSE.into(), w, cx),
                    "device-dpi" => studio.choose_target(model::KEYBOARD.into(), w, cx),
                    "device-layers" => {}
                    "device-macro" => {
                        studio.close_picker(w, cx);
                        studio.select_native_profile(1, cx);
                        studio.session.preview_layer(1);
                    }
                    "hypershift" => studio.set_workspace(true, cx),
                    "on-device" => {
                        studio.set_workspace(false, cx);
                        studio.select_native_profile(0, cx);
                        studio.session.preview_layer(0);
                        studio.switch(Page::Test, w, cx);
                        let s = &mut studio.session;
                        s.select(s.controls().iter().position(|c| c.id.0 == "trigger").unwrap());
                        s.select_slot(1);
                        s.select(s.selected);
                    }
                    "hold" => {
                        studio.switch(Page::Configure, w, cx);
                        studio.session.select_slot(0);
                        studio.list = true;
                    }
                    "compare" => {
                        studio.list = false;
                        studio.open_library(Library::Devices, w, cx);
                    }
                    "devices" => {
                        studio.close_library(w, cx);
                        studio.open_keys(w, cx);
                    }
                    "picker" => {
                        studio.close_picker(w, cx);
                        studio.session.select_slot(1);
                    }
                    "keyboard" => {
                        let s = &mut studio.session;
                        let id = s.unit().id.clone();
                        let layers = &mut s.profiles[s.profile].layers;
                        layers[0]
                            .devices
                            .entry(id.clone())
                            .or_default()
                            .insert("key:f17".into(), Binding::keys(&[Key::LEFT_SHIFT, Key::E]));
                        layers[1]
                            .devices
                            .entry(id)
                            .or_default()
                            .insert("key:f18".into(), Binding::Media { media: neuron_core::MediaKey::PlayPause });
                        s.layer = 1;
                        studio.list = true;
                    }
                    "defy-offboard" => {}
                    "defy-offboard-edit" => {
                        studio.close_inspector(w, cx);
                        studio.list = false;
                        let s = &mut studio.session;
                        let id = s.unit().id.clone();
                        let layers = &mut s.profiles[s.profile].layers;
                        layers[0].devices.get_mut(&id).unwrap().remove(&"key:f17".into());
                        layers[1].devices.get_mut(&id).unwrap().remove(&"key:f18".into());
                        s.layer = 0;
                        studio.session.native = true;
                        studio.session.preview_layer(1);
                    }
                    "native" => studio.open_picker(inspector::Kind::Other, w, cx),
                    "native-superkey" => {
                        let s = &mut studio.session;
                        s.units[s.slot].reading.as_mut().unwrap().layers[2].0 = "Navigation".into();
                    }
                    "native-superkey-layer" => {}
                    "native-macro" => {
                        studio.close_picker(w, cx);
                        studio.session.native = false;
                        if studio.session.profiles.len() > 4 {
                            studio.session.select_profile(4);
                        }
                    }
                    "layers" => studio.open_library(Library::Layers, w, cx),
                    "layer-menu" => {
                        studio.close_library(w, cx);
                        studio.session.select_profile(1);
                        studio.open_library(Library::Profiles, w, cx);
                    }
                    "library" => {
                        studio.close_library(w, cx);
                        studio.change_layer(1);
                        studio.switch(Page::Test, w, cx);
                        studio.session.select(studio.session.selected);
                        studio.preferences.light = true;
                        studio.theme = LIGHT;
                        Theme::change(ThemeMode::Light, Some(w), cx);
                    }
                    "test" => studio.switch(Page::Scripts, w, cx),
                    "scripts" => {
                        studio.switch(Page::Configure, w, cx);
                        studio.session.select_slot(0);
                        if studio.session.profiles.len() > 3 {
                            studio.session.select_profile(3);
                            studio.change_layer(3);
                        }
                    }
                    "photo" => w.resize(size(px(1060.), px(680.))),
                    "photo-small" => {
                        studio.session.select_profile(1);
                        studio.change_layer(1);
                    }
                    "small" => {
                        studio.session.select_slot(1);
                        studio.change_layer(0);
                        studio.session.select(58);
                    }
                    "defy-small" => {
                        studio.zoom = 130;
                    }
                    "defy-zoom" => {
                        studio.zoom = 100;
                        studio.session.native = true;
                    }
                    "native-small" => {
                        studio.prepare_live();
                        studio.live.as_mut().unwrap().host = neuron_runtime::changes::HostStatus::Active;
                        let mut data = reading(&["razer:A1111", "razer:B2222", "35ef:0012"]);
                        data.device_names = [
                            ("razer:A1111".into(), "Basilisk noire".into()),
                            ("razer:B2222".into(), "Basilisk blanche".into()),
                        ]
                        .into();
                        studio.live.as_mut().unwrap().update(&mut studio.session, data);
                    }
                    "named-twins" => {
                        use neuron_core::{Layer, MediaKey};
                        let mut data = reading(&["razer:A1111", "razer:B2222", "35ef:0012"]);
                        data.device_names = studio.session.device_names.clone();
                        data.profiles[0].1.layers = vec![
                            Layer::new("base", "Base")
                                .bind("35ef:0012", "key:f17", Binding::keys(&[Key::LEFT_SHIFT, Key::E]))
                                .bind("razer:A1111", "button:4", Binding::keys(&[Key::LEFT]))
                                .bind("razer:B2222", "button:4", Binding::keys(&[Key::RIGHT])),
                            Layer::new("media", "Média")
                                .bind("1532:00e8", "side_1", Binding::Media { media: MediaKey::PlayPause })
                                .bind("1532:00e8", "side_2", Binding::Media { media: MediaKey::NextTrack }),
                        ];
                        data.originals = data.profiles.iter().cloned().collect();
                        studio.live.as_mut().unwrap().update(&mut studio.session, data);
                        studio.open_bindings(w, cx);
                    }
                    "profile-bindings" => {}
                    "profile-binding-filter" => studio.binding_key("enter", false, w, cx),
                    "profile-binding-remove" => {
                        studio.close_op(w, cx);
                        let mut data = reading(&["razer:A1111", "razer:B2222", "35ef:0012"]);
                        data.layer_names.entry("razer:B2222".into()).or_default().insert(1, "FPS 3".into());
                        let defy = &mut data.devices[2];
                        let count = neuron_devices::defy::LAYERS;
                        defy.layer_keys.resize(count, defy.keys.clone());
                        defy.layer_codes.resize(
                            count,
                            vec![neuron_devices::defy::TRANSPARENT; neuron_devices::defy::KEYS_PER_LAYER],
                        );
                        let onboard = defy.onboard.as_mut().unwrap();
                        onboard.slots = count as u8;
                        onboard.profiles = (1..=onboard.slots).collect();
                        studio.live.as_mut().unwrap().update(&mut studio.session, data);
                    }
                    "connected" => {
                        use neuron_io::config::AppProfile;
                        studio.session.saved_profiles.insert("creative".into(), "Création".into());
                        let links = [
                            ("mail".into(), AppProfile { name: "Mail".into(), profile: "office".into() }),
                            ("safari".into(), AppProfile { name: "Safari".into(), profile: "office".into() }),
                            ("figma".into(), AppProfile { name: "Figma".into(), profile: "creative".into() }),
                        ]
                        .into();
                        let open = ["Calendrier", "Figma", "Finder", "Notes", "Safari", "Slack"]
                            .into_iter()
                            .map(|name| (name.to_lowercase(), name.to_string()))
                            .collect();
                        let draft = applications::Draft::new("office".into(), links, open);
                        studio.open_op(editor::Op::Applications(draft), w, cx);
                    }
                    "profile-apps" => {
                        studio.preferences.light = false;
                        studio.theme = DARK;
                        Theme::change(ThemeMode::Dark, Some(w), cx);
                        for _ in 0..4 {
                            studio.application_key("down", false, cx);
                        }
                        studio.application_key("space", false, cx);
                    }
                    "profile-transfer" => {
                        studio.preferences.light = true;
                        studio.theme = LIGHT;
                        Theme::change(ThemeMode::Light, Some(w), cx);
                        studio.close_op(w, cx);
                        studio.session.saved_profiles.remove("creative");
                        studio.session.select_slot(2);
                    }
                    "connected-defy" => studio.open_op(editor::Op::Layers, w, cx),
                    "edit-layers" => {
                        studio.close_op(w, cx);
                        studio.session.select_slot(1);
                        studio
                            .live
                            .as_mut()
                            .unwrap()
                            .docs
                            .edit_layer(&mut studio.session, editor::Op::AddLayer, "Navigation".into())
                            .unwrap();
                    }
                    "draft" => studio.session.native = true,
                    "razer-native" => studio.open_library(Library::NativeProfiles, w, cx),
                    "razer-profiles" => studio.filter.update(cx, |f, cx| f.set_value("3", w, cx)),
                    "razer-profile-number" => {
                        studio.navigate("enter", w, cx);
                        let token = studio.live.as_ref().unwrap().preview_token;
                        let id = studio.session.unit().id.clone();
                        studio.session.finish_preview(&id, 3, token, Ok(razer_buttons(3)));
                    }
                    "razer-preview" => studio.open_op(editor::Op::ManageNative, w, cx),
                    "native-delete-menu" => {
                        studio.close_op(w, cx);
                        studio.preferences.light = false;
                        studio.theme = DARK;
                        Theme::change(ThemeMode::Dark, Some(w), cx);
                        studio.session.stage(native::Value::Button(neuron_devices::razer::mapping::Action::Hypershift));
                    }
                    "native-actions" => studio.open_picker(inspector::Kind::Other, w, cx),
                    "native-clutch" => {}
                    "native-side-scroll" => {
                        studio.close_picker(w, cx);
                        studio.review_native(w, cx);
                    }
                    "native-save" => studio.open_op(editor::Op::NativeDrafts, w, cx),
                    "native-drafts" => {
                        let target = studio.session.target().unwrap();
                        studio.open_op(editor::Op::DiscardNative { target, from_list: true }, w, cx);
                    }
                    "native-draft-details" => studio.open_op(editor::Op::ManageNative, w, cx),
                    "native-manage" => {
                        studio.close_op(w, cx);
                        studio.open_library(Library::DeviceSettings, w, cx);
                    }
                    "native-activate" => {
                        studio.open_switching(w, cx);
                        studio.switching_key("down", cx);
                        studio.switching_key("down", cx);
                    }
                    "automatic-profiles" => {
                        studio.close_op(w, cx);
                        studio.session.select_slot(2);
                        studio.session.preview_layer(0);
                    }
                    "defy-studio" => {
                        let position = studio.session.control().position;
                        studio.open_library(Library::KeyLayers(position), w, cx);
                    }
                    "defy-key-layers" => studio.filter.update(cx, |f, cx| f.set_value("active", w, cx)),
                    "defy-key-active" => studio.inventory_changed(cx),
                    "defy-key-refresh" => {
                        studio.live.as_mut().unwrap().next_read = None;
                        studio.open_library(Library::DeviceSettings, w, cx);
                    }
                    "defy-activation" => {
                        studio.open_switching(w, cx);
                        studio.switching_key("down", cx);
                        studio.switching_key("down", cx);
                        studio.switching_key("right", cx);
                        studio.switching_key("down", cx);
                        studio.switching_key("down", cx);
                    }
                    "automatic-layers" => {
                        studio.close_op(w, cx);
                        studio.session.select_slot(1);
                        studio.set_workspace(false, cx);
                    }
                    "workspace-neuron" => studio.set_workspace(true, cx),
                    "workspace-devices" => {
                        w.resize(size(px(1260.), px(800.)));
                        studio.prepare_live();
                        let live = studio.live.as_mut().unwrap();
                        let mut inventory =
                            stick_reading(&["1532:00e8", "1532:0244", "1532:02eb", "35ef:0012", "1532:00ab"]);
                        inventory.devices[0].naga_plate_buttons = Some(6);
                        identify_pad(&mut inventory.devices[2]);
                        let bindings = &mut inventory.profiles[0].1.layers[0].devices;
                        if let Some(keys) = bindings.remove(&"1532:02eb".into()) {
                            bindings.insert(inventory.devices[2].id.as_str().into(), keys);
                        }
                        inventory.originals = inventory.profiles.iter().cloned().collect();
                        live.update(&mut studio.session, inventory);
                        live.host = neuron_runtime::changes::HostStatus::Active;
                        studio.session.native = false;
                        studio.session.select_slot(0);
                    }
                    "naga" => {
                        let s = &mut studio.session;
                        s.selected = s.controls().iter().position(|c| c.id.0 == "ring_click").unwrap();
                        studio.popup = Some(point(w.viewport_size().width - px(225.), px(300.)));
                    }
                    "prepare-hypershift" => {
                        studio.popup = None;
                        studio.show_plate(2);
                    }
                    "naga-2" => {
                        studio.open_library(Library::Keys, w, cx);
                        studio.filter_naga(naga::Area::Plate(6), w, cx);
                    }
                    "naga-search" => {
                        studio.close_library(w, cx);
                        studio.show_plate(6);
                    }
                    "naga-6" => studio.show_plate(12),
                    "naga-12" => studio.session.select_slot(1),
                    "tartarus" => studio.session.select_slot(2),
                    "tartarus-v2" => w.resize(size(px(1060.), px(680.))),
                    "tartarus-v2-small" => studio.open_op(editor::Op::TartarusKeymaps, w, cx),
                    "tartarus-keymaps" => {}
                    "tartarus-mode" | "tartarus-center-preview" => {
                        use neuron_devices::razer::tartarus::{StickMode, StickSettings};
                        let s = &mut studio.session;
                        let maps = s.units[s.slot].reading.as_mut().unwrap().keymaps.as_mut().unwrap();
                        let directional = name == "tartarus-mode";
                        maps.stick = if directional {
                            StickSettings { mode: Some(StickMode::EightWay), ..Default::default() }
                        } else {
                            StickSettings { profile: 0, ..sticks()[0] }
                        };
                        maps.click = directional.then_some(Key(0x42));
                        studio.open_op(editor::Op::TartarusKeymaps, w, cx)
                    }
                    "tartarus-center" | "tartarus-keyboard" => {}
                    "tartarus-directions" => studio.open_op(editor::Op::TartarusKeymaps, w, cx),
                    "tartarus-select" | "tartarus-side" => studio.open_op(editor::Op::TartarusKeymaps, w, cx),
                    "tartarus-orientation" => {
                        studio.open_op(editor::Op::TartarusSticks(keymaps::Comparison::Ready(sticks())), w, cx)
                    }
                    "tartarus-sticks" => {
                        let monitor = cx.new(|_| stick_monitor::Monitor::example(studio.theme));
                        studio.open_op(editor::Op::StickMonitor(monitor), w, cx)
                    }
                    "tartarus-monitor" => studio.open_stick(w, cx),
                    "tartarus-dial" => {}
                    "tartarus-tuning" => {
                        studio.close_op(w, cx);
                        studio.session.select_slot(1);
                    }
                    "tartarus-small" => {
                        let s = &mut studio.session;
                        s.selected = s.controls().iter().position(|c| c.id.0 == "key_20").unwrap();
                        s.edit(Some(Binding::keys(&[Key::LEFT_SHIFT, Key::E])));
                    }
                    "tartarus-shortcut" => {
                        let s = &mut studio.session;
                        s.select_slot(3);
                        s.preview_layer(0);
                        for key in ["key:q", "key:f1"] {
                            s.selected = s.controls().iter().position(|c| c.id.0 == key).unwrap();
                            s.edit(Some(Binding::keys(&[Key::LEFT_SHIFT, Key::E])));
                        }
                    }
                    "defy-thumb" => w.resize(size(px(1400.), px(900.))),
                    "defy" => studio.session.select_slot(4),
                    "basilisk" => studio.show_basilisk_side(true),
                    "basilisk-side" => {
                        studio.prepare_live();
                        let mut data = reading(&["1532:00e8", "1532:0244", "1532:02eb", "35ef:0012", "razer:B2222"]);
                        let mouse = &mut data.devices[4];
                        mouse.asleep = true;
                        mouse.onboard = None;
                        mouse.dpi = None;
                        mouse.live_dpi_y = None;
                        mouse.dpi_stages.clear();
                        mouse.live_stage_y.clear();
                        mouse.dpi_stage = None;
                        let live = studio.live.as_mut().unwrap();
                        live.host = neuron_runtime::changes::HostStatus::Active;
                        live.update(&mut studio.session, data);
                        studio.session.select_slot(4);
                        studio.open_library(Library::Devices, w, cx);
                    }
                    "inventory-asleep" => {
                        studio.close_library(w, cx);
                        let mut data = reading(&["razer:B2222", "1532:00e8", "1532:0244", "1532:02eb", "35ef:0012"]);
                        data.devices[0].vendor_id = neuron_devices::razer::VENDOR_ID;
                        data.devices[0].battery = Some(86);
                        data.devices[0].polling_hz = Some(1000);
                        data.devices[0].mouse_settings = mouse_settings::demo();
                        data.devices[0].location = Some(42);
                        studio.live.as_mut().unwrap().update(&mut studio.session, data);
                    }
                    "inventory-awake" => studio.open_api_urls(w, cx),
                    "api-urls" => studio.filter.update(cx, |f, cx| f.set_value("maintenir", w, cx)),
                    "api-hold" => {
                        studio.close_op(w, cx);
                        studio.open_library(Library::DeviceSettings, w, cx);
                    }
                    "dpi-settings" => studio.preview_polling(w, cx),
                    "mouse-polling" => studio.preview_mouse(neuron_devices::razer::mouse::Setting::Wheel, 1, w, cx),
                    "mouse-wheel" => {
                        studio.preview_mouse(neuron_devices::razer::mouse::Setting::IdleMinutes, 10, w, cx)
                    }
                    "mouse-power" => {
                        studio.theme = LIGHT;
                        studio.preview_mouse(neuron_devices::razer::mouse::Setting::LowPowerPercent, 25, w, cx);
                    }
                    "mouse-threshold-light" => {
                        studio.theme = DARK;
                        studio.close_op(w, cx);
                        studio.edit_dpi(w, cx);
                        let Some(editor::Op::Sensitivity(draft)) = &studio.modal else { panic!() };
                        draft.axes.x.update(cx, |f, cx| f.set_value("2400", w, cx));
                    }
                    "dpi-current" => {
                        studio.select_native_profile(2, cx);
                        let target = neuron_io::PresetTarget {
                            unit: "razer:B2222".into(),
                            address: "1532:00ab@0000002a".into(),
                            profile: 5,
                            active: 1,
                        };
                        studio.show_presets(target, Ok(demo::presets(5)), w, cx);
                        if let Some(editor::Op::Presets(d)) = &mut studio.modal {
                            d.fields[2] = hardware::DpiAxes::new((2400, 1850), w, cx);
                        }
                    }
                    "dpi-presets" => studio.confirm_presets(false, w, cx),
                    "dpi-review" => {
                        studio.close_op(w, cx);
                        studio.select_native_profile(0, cx);
                        let s = &mut studio.session;
                        s.selected = s.controls().iter().position(|c| c.id.0 == "forward").unwrap();
                        studio.open_picker(inspector::Kind::Device, w, cx);
                    }
                    "device-targets" => studio.choose_target("razer:B2222".into(), w, cx),
                    "device-dpi-stage" => studio.choose_target(Device::TartarusV2.id().into(), w, cx),
                    "device-tartarus-profiles" => {
                        studio.close_picker(w, cx);
                        w.resize(size(px(1060.), px(680.)));
                        studio.open_preferences(w, cx);
                    }
                    "configuration-backup" => {
                        studio.toggle_preference(preferences::Setting::Appearance, w, cx);
                        studio.preference_key("up", false, w, cx);
                        studio.preferences.backup = Some(Ok("backups/neuron-demo".into()));
                    }
                    "configuration-saved" => {
                        studio.close_op(w, cx);
                        studio.live = None;
                        studio.toggle_preference(preferences::Setting::Appearance, w, cx);
                        studio.startup = Some(recovery::example("list"));
                    }
                    "recovery-list" => studio.startup = Some(recovery::example("review")),
                    "recovery-review" => {
                        studio.toggle_preference(preferences::Setting::Appearance, w, cx);
                        studio.startup = Some(recovery::example("done"));
                    }
                    "recovery-done" => {
                        studio.startup = None;
                        studio.prepare_live();
                        studio.live.as_mut().unwrap().update(&mut studio.session, keyboard_inventory());
                        studio.session.select_slot(2);
                        w.resize(size(px(1060.), px(680.)));
                    }
                    "air75" => {
                        let mut inv = keyboard_inventory();
                        inv.devices[2].name = "NuPhy Air75 V2".into();
                        inv.devices[2].keyboard_transport = Some(neuron_io::scan::KeyboardTransport::Usb);
                        studio.live.as_mut().unwrap().update(&mut studio.session, inv);
                        studio.via_preview_mut().unwrap().set(Ok(super::standard_keyboard::via::sample()));
                        studio.set_via_mode(true, w, cx);
                    }
                    "air75-via" => {
                        let mut sample = super::standard_keyboard::via::sample();
                        sample.map.layers[0][15] = 0x13;
                        sample.map.layers[1][15] = 0x5224;
                        sample.map.layers[2][15] = 0x49;
                        sample.map.layers[3][15] = 0;
                        sample.map.layers[5][15] = 0x5287;
                        studio.via_preview_mut().unwrap().set(Ok(sample));
                        studio.open_library(Library::ViaKeys, w, cx);
                        studio.filter.update(cx, |f, cx| f.set_value("p", w, cx));
                    }
                    "air75-search" => studio.choose(Library::ViaKeys, 14, w, cx),
                    "air75-selected" => studio.open_library(Library::NativeLayers, w, cx),
                    "air75-comparison" => studio.filter.update(cx, |f, cx| f.replace_all("couche 7", w, cx)),
                    "air75-layer-filter" => {
                        studio.close_library(w, cx);
                        studio.via_preview_mut().unwrap().set(Ok(super::standard_keyboard::via::sample()));
                    }
                    "air75-edit" => {}
                    "air75-action" => {
                        studio.close_op(w, cx);
                        let mut sample = super::standard_keyboard::via::sample();
                        sample.map.layers[0][15] = 0x13;
                        sample.map.layers[7][14] = 0x13;
                        studio.via_preview_mut().unwrap().set(Ok(sample));
                        studio.set_via_mode(false, w, cx);
                        w.resize(size(px(980.), px(620.)));
                    }
                    "air75-base" | "air75-signal" | "air75-shared" => {}
                    "air75-signal-sources" => studio.close_library(w, cx),
                    "air75-sources" => {
                        studio.close_library(w, cx);
                        studio.refresh(w, cx);
                    }
                    "air75-refresh" => {
                        studio.live.as_mut().unwrap().next_read = None;
                        studio.via_preview_mut().unwrap().start_read(1);
                        let mut sample = super::standard_keyboard::via::sample();
                        sample.map.layers[0][15] = 0x14;
                        studio.finish_via_preview(1, Ok(sample));
                    }
                    "air75-refreshed" => {}
                    "air75-guide-return" => {
                        studio.set_via_mode(false, w, cx);
                        studio.via_preview_mut().unwrap().set(Ok(super::standard_keyboard::via::sample()));
                        studio.open_library(Library::NativeLayers, w, cx);
                    }
                    "air75-layers" => {
                        studio.close_library(w, cx);
                        studio.via_preview_mut().unwrap().set(Ok(super::standard_keyboard::via::sample()));
                        studio.set_via_mode(true, w, cx);
                    }
                    "air75-fn" => {
                        studio.close_op(w, cx);
                        studio.session.select_slot(1);
                        w.resize(size(px(1400.), px(900.)));
                    }
                    "mac-iso" => {
                        studio.session.select(studio.session.controls().len() - 1);
                        studio.open_library(Library::Keys, w, cx);
                    }
                    "mac-iso-positions" => studio.filter.update(cx, |f, cx| f.replace_all("a", w, cx)),
                    "mac-iso-search" => {
                        studio.close_library(w, cx);
                        studio.live.as_mut().unwrap().update(&mut studio.session, generic_keyboard_inventory());
                        studio.session.select_slot(3);
                        w.resize(size(px(1060.), px(680.)));
                    }
                    "generic-full" | "generic-tkl" => {}
                    "generic-tkl-iso" => cx.quit(),
                    _ => panic!("missing snapshot transition for {name}"),
                }
                cx.notify();
            })
            .unwrap();
            if name == "pad-backlight" {
                break;
            }
            if comparison && name == "mouse-copy" {
                cx.update(|w, cx| {
                    w.render_frame(cx);
                    w.click(("compare-filter", 1usize), cx);
                    w.click(("compare-category", 2usize), cx);
                    w.click(("compare-area", 3usize), cx);
                    w.render_frame(cx);
                    w.render_to_image().unwrap().save(dir.join("naga-comparison.png")).unwrap();
                    w.press("escape", cx);
                    for _ in 0..2 {
                        w.click("native-profiles", cx);
                        w.click("mouse-copies", cx);
                        w.click("save-copy", cx);
                        w.press("escape", cx);
                    }
                    w.click("native-profiles", cx);
                    w.click("mouse-copies", cx);
                    w.click(("edit-copy", 1usize), cx);
                    w.input("Avant le tournoi", cx);
                    w.click(("copy-order", 1usize), cx);
                    w.render_frame(cx);
                    w.render_to_image().unwrap().save(dir.join("copy-name.png")).unwrap();
                    w.click("copy-apply", cx);
                    w.render_frame(cx);
                    w.render_to_image().unwrap().save(dir.join("copy-list.png")).unwrap();
                    cx.quit();
                })
                .unwrap();
                break;
            }
        }
    })
    .detach();
}

pub(super) fn generic_keyboard_inventory() -> neuron_runtime::Inventory {
    let mut inv = keyboard_inventory();
    inv.devices.push(neuron_runtime::DeviceStatus {
        id: "1234:abcd".into(),
        connection: "1234:abcd".into(),
        name: "Clavier externe".into(),
        kind: Some(neuron_runtime::DeviceKind::StandardKeyboard),
        keyboard_transport: Some(neuron_io::scan::KeyboardTransport::Usb),
        ..Default::default()
    });
    inv
}

pub(super) fn keyboard_inventory() -> neuron_runtime::Inventory {
    let mut inv = reading(&["35ef:0012"]);
    let id = neuron_io::units::BUILT_IN_KEYBOARD;
    inv.devices.push(neuron_runtime::DeviceStatus {
        id: id.into(),
        connection: id.into(),
        name: "Clavier intégré".into(),
        kind: Some(neuron_runtime::DeviceKind::StandardKeyboard),
        french_keyboard: true,
        ..Default::default()
    });

    inv.devices.push(neuron_runtime::DeviceStatus {
        id: "19f5:3246".into(),
        connection: "19f5:3246".into(),
        name: "NuPhy Air75 V2-2".into(),
        kind: Some(neuron_runtime::DeviceKind::StandardKeyboard),
        keyboard_transport: Some(neuron_io::scan::KeyboardTransport::Bluetooth),
        ..Default::default()
    });
    inv
}

// Simulated inventory shared by screenshots and interaction tests.
pub(super) fn identify_pad(pad: &mut neuron_runtime::DeviceStatus) {
    pad.id = "razer:TESTPAD".into();
    pad.serial = Some("TESTPAD".into());
    pad.firmware = Some("1.02".into());
    pad.keymaps.as_mut().unwrap().active = 2;
    pad.keymaps.as_mut().unwrap().stick.profile = 0;
}

pub(super) fn sticks() -> Vec<neuron_devices::razer::tartarus::StickSettings> {
    use neuron_devices::razer::tartarus::{Orientation, StickMode, StickSettings, StickSide};
    vec![
        StickSettings {
            profile: 1,
            mode: Some(StickMode::Analog),
            side: Some(StickSide::Right),
            orientation: Some(Orientation::Default),
        },
        StickSettings { profile: 2, mode: Some(StickMode::FourWay), ..Default::default() },
        StickSettings { profile: 3, mode: Some(StickMode::EightWay), ..Default::default() },
        StickSettings {
            profile: 4,
            mode: Some(StickMode::Analog),
            side: Some(StickSide::Left),
            orientation: Some(Orientation::Rotated),
        },
    ]
}

pub(super) fn stick_reading(devices: &[&str]) -> neuron_runtime::Inventory {
    use neuron_core::{Action, Key};
    let mut inv = reading(devices);
    let layer = &mut inv.profiles[0].1.layers[0];
    for (signal, key) in [
        ("stick:up", Key::W),
        ("stick:left", Key::A),
        ("stick:down", Key::S),
        ("stick:right", Key::D),
        ("stick:up_right", Key::E),
    ] {
        layer.devices.entry("1532:02eb".into()).or_default().insert(signal.into(), Action::keys(&[key]));
    }
    inv.originals = inv.profiles.iter().cloned().collect();
    inv
}

pub(super) fn reading(devices: &[&str]) -> neuron_runtime::Inventory {
    use neuron_core::{Key, Layer, Profile, Signal};
    use neuron_runtime::{DeviceStatus, OnboardStatus};
    let devices: Vec<_> = devices
        .iter()
        .map(|&id| {
            let keyboard = id == "35ef:0012";
            let mut d = DeviceStatus {
                id: id.into(),
                serial: id.strip_prefix("razer:").map(str::to_owned),
                connection: if keyboard { id } else { "1532:00ab" }.into(),
                name: if keyboard { "Defy" } else { "Basilisk V3 Pro" }.into(),
                ..Default::default()
            };
            if keyboard {
                d.keys = vec![None; 80];
                for c in model::keyboard() {
                    d.keys[c.position] = c.signal;
                }
                d.layer_keys = vec![d.keys.clone(), vec![Some(Signal::Key(Key::UP)); 80]];
                d.active_layer = Some(1);
                d.layer_codes = d
                    .layer_keys
                    .iter()
                    .map(|row| {
                        row.iter()
                            .map(|key| match key {
                                Some(Signal::Key(k)) => k.usage(),
                                _ => 0,
                            })
                            .collect()
                    })
                    .collect();
                d.kind = Some(neuron_runtime::DeviceKind::Keyboard);
                d.onboard =
                    Some(OnboardStatus { slots: 2, profiles: vec![1, 2], active: 2, items: vec![], buttons: vec![] });
            } else if let kind @ (Device::Naga | Device::Tartarus | Device::TartarusV2) = Device::from_connection(id) {
                d.connection = id.into();
                d.name = kind.name().into();
                d.kind = Some(if kind.is_mouse() {
                    neuron_runtime::DeviceKind::Mouse
                } else {
                    neuron_runtime::DeviceKind::Keypad
                });
                if kind != Device::Tartarus {
                    let buttons = demo::model_buttons(kind);
                    let (slots, profiles) =
                        if kind == Device::TartarusV2 { (4, vec![1, 2, 3, 4]) } else { (5, vec![1, 2]) };
                    if kind == Device::TartarusV2 {
                        d.location = Some(42);
                        d.keymaps = Some(neuron_devices::razer::tartarus::Keymaps {
                            click: None,
                            active: 8,
                            names: [
                                "Default",
                                "FPS Rapid Trigger",
                                "High Sensitivity",
                                "Controller",
                                "Default",
                                "Default",
                                "Default",
                                "Default",
                            ]
                            .into_iter()
                            .enumerate()
                            .map(|(i, name)| (i as u8 + 1, name.into()))
                            .collect(),
                            stick: sticks()[0],
                        });
                    }
                    d.onboard = Some(OnboardStatus { slots, profiles, active: 1, items: vec![], buttons });
                }
            } else {
                d.kind = Some(neuron_runtime::DeviceKind::Mouse);
                d.dpi = Some(1600);
                d.live_dpi_y = Some(1600);
                d.dpi_stages = vec![800, 1600, 3200];
                d.live_stage_y = d.dpi_stages.clone();
                d.dpi_stage = Some(2);
                d.onboard = Some(OnboardStatus {
                    slots: 5,
                    profiles: vec![1, 3, 5],
                    active: 1,
                    items: vec![],
                    buttons: razer_buttons(1),
                });
            }
            d
        })
        .collect();
    let mut result = neuron_runtime::Inventory {
        originals: Default::default(),
        units: Default::default(),
        switching: Default::default(),
        stick_tuning: Default::default(),
        device_names: Default::default(),
        devices,
        profiles: vec![(
            "office".into(),
            Profile {
                name: "Office".into(),
                layers: vec![Layer::new("base", "Base").bind(
                    "razer:B2222",
                    "back",
                    neuron_core::Action::keys(&[Key::E]),
                )],
            },
        )],
        active: Some("office".into()),
        errors: vec![],
        layer_names: Default::default(),
    };
    for d in &result.devices {
        if d.kind == Some(neuron_runtime::DeviceKind::Mouse) {
            result.layer_names.insert(d.id.clone(), [(3, "Création".into()), (5, "Jeux".into())].into());
        }
    }
    result.originals = result.profiles.iter().cloned().collect();
    result
}

pub(super) fn razer_buttons(slot: u8) -> Vec<neuron_runtime::ButtonActions> {
    use neuron_devices::razer::mapping::Action;
    let key = |key| Action::Key { modifiers: 0, key };
    model::mouse()
        .into_iter()
        .map(|c| {
            let button = c.position as u8;
            let normal = match (slot, button) {
                (3, 4) => key(Key::LEFT),
                (3, 5) => key(Key::RIGHT),
                (3, 15) => key(Key::UP),
                (_, 15) => Action::Hypershift,
                (_, 96) => Action::Dpi { step: 0 },
                (_, 106) => Action::ScrollMode,
                (_, 52) => Action::MouseButton { button: 0x68 },
                (_, 53) => Action::MouseButton { button: 0x69 },
                _ => Action::MouseButton { button },
            };
            let hypershift = match (slot, button) {
                (3, 4) => key(Key::Q),
                (1, 4) => Action::Disabled,
                _ => normal.clone(),
            };
            neuron_runtime::ButtonActions { button, normal, hypershift }
        })
        .chain([neuron_runtime::ButtonActions {
            button: 14,
            normal: Action::Profile { step: 4 },
            hypershift: Action::Disabled,
        }])
        .collect()
}
