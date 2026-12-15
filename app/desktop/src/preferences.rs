//! Editor preferences belong to this Mac, independently of profiles and device configuration.
use super::*;
use neuron_runtime::routing::{Snapshot, Status};
use objc2::rc::Retained;
use objc2_foundation::{NSString, NSUserDefaults};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    Appearance,
    Profile,
    Layer,
}
use Setting::*;

impl Setting {
    fn key(self) -> &'static str {
        match self {
            Appearance => "LightAppearance",
            Profile => "ShowProfileChanges",
            Layer => "ShowLayerChanges",
        }
    }
}

#[derive(Default)]
pub(super) struct Preferences {
    // The demo and snapshot runner never open the user's defaults.
    defaults: Option<Retained<NSUserDefaults>>,
    pub light: bool,
    pub profiles: bool,
    pub layers: bool,
}

impl Preferences {
    fn load(defaults: Retained<NSUserDefaults>) -> Self {
        let get = |setting: Setting| defaults.boolForKey(&NSString::from_str(setting.key()));
        Self { light: get(Appearance), profiles: get(Profile), layers: get(Layer), defaults: Some(defaults) }
    }

    fn toggle(&mut self, setting: Setting) {
        let value = match setting {
            Appearance => &mut self.light,
            Profile => &mut self.profiles,
            Layer => &mut self.layers,
        };
        *value = !*value;
        if let Some(defaults) = &self.defaults {
            defaults.setBool_forKey(*value, &NSString::from_str(setting.key()));
        }
    }

    pub(super) fn notice(&self, before: &Snapshot, now: &Snapshot) -> Option<String> {
        if before.status != Status::Active || now.status != Status::Active {
            return None;
        }
        // Switching profiles also resets the layer. Only announce the profile in that case.
        let (kind, name) = if before.active != now.active {
            if !self.profiles {
                return None;
            }
            ("Profil", now.active_name()?)
        } else if self.layers && before.current_layer != now.current_layer {
            let id = &now.current_layer.as_ref()?.0;
            ("Couche", now.layers.iter().find(|l| l.id == *id)?.name.as_str())
        } else {
            return None;
        };
        let mut label = name.split_whitespace().collect::<Vec<_>>().join(" ");
        if let Some((end, _)) = label.char_indices().nth(40) {
            label.truncate(end);
            label.push('…');
        }
        Some(format!("{kind} · {label}"))
    }
}

impl Studio {
    pub(super) fn open_preferences(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let return_to = w.focused(cx).unwrap_or_else(|| self.focus.clone());
        self.open_op(editor::Op::Preferences { cursor: None, return_to }, w, cx);
    }

    pub(super) fn load_preferences(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.preferences = Preferences::load(NSUserDefaults::standardUserDefaults());
        self.apply_theme(w, cx);
    }

    fn apply_theme(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let light = self.preferences.light;
        self.theme = if light { LIGHT } else { DARK };
        Theme::change(if light { ThemeMode::Light } else { ThemeMode::Dark }, Some(w), cx);
    }

    pub(super) fn toggle_preference(&mut self, setting: Setting, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor::Op::Preferences { cursor, .. }) = &mut self.modal {
            *cursor = Some(setting);
        }
        self.preferences.toggle(setting);
        if setting == Appearance {
            self.apply_theme(w, cx);
        }
    }

    pub(super) fn preference_key(&mut self, key: &str, held: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(editor::Op::Preferences { cursor, .. }) = &mut self.modal else { return };
        match key {
            "up" => {
                *cursor = Some(match cursor {
                    Some(Layer) => Profile,
                    Some(Profile) => Appearance,
                    _ => Layer,
                })
            }
            "down" => {
                *cursor = Some(match cursor {
                    Some(Appearance) => Profile,
                    Some(Profile) => Layer,
                    _ => Appearance,
                })
            }
            _ if !held => {
                if let Some(setting) = *cursor {
                    self.toggle_preference(setting, w, cx);
                } else {
                    *cursor = Some(Appearance);
                }
            }
            _ => {}
        }
    }

    pub(super) fn preferences_panel(&self, cursor: Option<Setting>, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let p = &self.preferences;
        let mut themes = row().gap(px(10.));
        for (light, label, glyph) in [(false, "Sombre", "moon"), (true, "Clair", "sun")] {
            let on = light == p.light;
            themes = themes.child(
                button(("appearance", light as usize), label, cx, move |s, w, cx| {
                    if s.preferences.light != light {
                        s.toggle_preference(Appearance, w, cx);
                    }
                })
                .aria_selected(on)
                .flex_1()
                .h(px(42.))
                .px(px(12.))
                .justify_start()
                .border_1()
                .border_color(rgb(if on { t.text } else { t.stroke }))
                .when(on, |d| d.bg(rgb(t.tint)))
                .hover(move |d| d.bg(rgb(t.hover)))
                .child(icon(glyph, 16., t.sub))
                .child(bold(label, 13., t.text))
                .child(gap())
                .when(on, |d| d.child(icon("check", 15., t.text))),
            );
        }
        let mut panel = col()
            .gap(px(12.))
            .child(section("Apparence", t))
            .child(themes.when(cursor == Some(Appearance), |d| d.rounded(px(9.)).bg(rgb(t.hover))))
            .child(line(t).my(px(5.)))
            .child(section("Afficher à l’écran", t));
        for (setting, id, label, detail, on) in [
            (Profile, "notice-profile", "Changement de profil", "Afficher le nom du profil Neuron activé.", p.profiles),
            (Layer, "notice-layer", "Changement de couche", "Inclure le retour à la couche de base.", p.layers),
        ] {
            panel = panel.child(
                button(id, label, cx, move |s, w, cx| s.toggle_preference(setting, w, cx))
                    .aria_selected(on)
                    .h(px(58.))
                    .px(px(11.))
                    .justify_start()
                    .bg(rgb(t.raised))
                    .border_1()
                    .border_color(rgb(if cursor == Some(setting) { t.dim } else { t.stroke }))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .child(col().gap(px(2.)).child(bold(label, 13., t.text)).child(text(detail, 12., t.sub)))
                    .child(gap())
                    .child(
                        row()
                            .w(px(34.))
                            .h(px(20.))
                            .rounded_full()
                            .p(px(3.))
                            .bg(rgb(if on { t.text } else { t.dim }))
                            .when(on, |d| d.justify_end())
                            .child(div().size(px(14.)).rounded_full().bg(rgb(t.panel))),
                    ),
            );
        }
        panel.child(text(
            if p.defaults.is_some() {
                "Les réglages s’appliquent immédiatement sur ce Mac."
            } else {
                "En mode démo, ces réglages sont temporaires."
            },
            12.,
            t.dim,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{Appearance, Layer, NSString, NSUserDefaults, Preferences, Profile, Snapshot, Status};
    use neuron_runtime::routing::LayerInfo;
    use objc2::AnyThread;

    #[test]
    fn preferences_round_trip_in_an_isolated_domain() {
        let suite = NSString::from_str(&format!("com.aplikali.neuron.test.{}", std::process::id()));
        let load = || NSUserDefaults::initWithSuiteName(NSUserDefaults::alloc(), Some(&suite)).unwrap();
        let defaults = load();
        defaults.removePersistentDomainForName(&suite);
        let mut p = Preferences::load(defaults.clone());
        assert!(!p.light && !p.profiles && !p.layers);
        p.toggle(Appearance);
        p.toggle(Profile);
        p.toggle(Layer);
        p.toggle(Profile);
        let restored = Preferences::load(load());
        defaults.removePersistentDomainForName(&suite);
        assert!(restored.light && !restored.profiles && restored.layers);
    }

    fn active(profile: &str, layer: &str) -> Snapshot {
        Snapshot {
            status: Status::Active,
            paused: false,
            active: Some(profile.into()),
            profiles: vec![(profile.into(), "Jeux".into())],
            broken: vec![],
            shortcuts_broken: false,
            layers: vec![LayerInfo { id: layer.into(), name: "Navigation".into(), engaged_by: vec![] }],
            current_layer: Some(layer.into()),
            manual_layer: false,
        }
    }

    #[test]
    fn preferences_announce_effective_changes_once_and_only_while_active() {
        let mut p = Preferences::default();
        let before = active("desktop", "base");
        let layer = active("desktop", "nav");
        let mut game = active("game", "base");
        assert_eq!(p.notice(&before, &game), None);
        assert_eq!(p.notice(&before, &layer), None);
        p.toggle(Layer);
        assert_eq!(p.notice(&before, &layer).as_deref(), Some("Couche · Navigation"));
        assert_eq!(p.notice(&layer, &game), None);
        p.toggle(Profile);
        assert_eq!(p.notice(&layer, &game).as_deref(), Some("Profil · Jeux"));
        assert_eq!(p.notice(&game, &game), None);
        game.profiles[0].1 = "Gaming".into();
        assert_eq!(p.notice(&active("game", "base"), &game), None);
        for status in [Status::Paused, Status::Interrupted, Status::NeedsAccess] {
            game.status = status;
            assert_eq!(p.notice(&layer, &game), None);
            assert_eq!(p.notice(&game, &layer), None);
        }
    }
}
