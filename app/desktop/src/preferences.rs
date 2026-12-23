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

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Toggle(Setting),
    Backup,
}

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
    demo_lighting: std::collections::BTreeMap<String, String>,
    demo_copy_tags: std::collections::BTreeMap<String, String>,
    diagrams: std::collections::BTreeMap<String, bool>,
    tkl: std::collections::BTreeMap<String, bool>,
    pub light: bool,
    pub profiles: bool,
    pub layers: bool,
    pub(super) backup: Option<Result<std::path::PathBuf, String>>,
}

impl Preferences {
    pub(super) fn load(defaults: Retained<NSUserDefaults>) -> Self {
        let get = |setting: Setting| defaults.boolForKey(&NSString::from_str(setting.key()));
        Self {
            light: get(Appearance),
            profiles: get(Profile),
            layers: get(Layer),
            defaults: Some(defaults),
            demo_lighting: Default::default(),
            demo_copy_tags: Default::default(),
            diagrams: Default::default(),
            tkl: Default::default(),
            backup: None,
        }
    }

    pub(super) fn french_diagram(&self, id: &str, detected: bool) -> bool {
        if let Some(&choice) = self.diagrams.get(id) {
            return choice;
        }
        let Some(defaults) = &self.defaults else { return detected };
        match defaults.integerForKey(&NSString::from_str(&format!("KeyboardDiagram.{id}"))) {
            1 => false,
            2 => true,
            _ => detected,
        }
    }

    pub(super) fn set_french_diagram(&mut self, id: &str, french: bool) {
        self.diagrams.insert(id.to_owned(), french);
        if let Some(defaults) = &self.defaults {
            defaults
                .setInteger_forKey(if french { 2 } else { 1 }, &NSString::from_str(&format!("KeyboardDiagram.{id}")));
        }
    }

    pub(super) fn tkl_diagram(&self, id: &str) -> bool {
        self.tkl.get(id).copied().unwrap_or_else(|| {
            self.defaults.as_ref().is_some_and(|d| d.boolForKey(&NSString::from_str(&format!("KeyboardTKL.{id}"))))
        })
    }

    pub(super) fn set_tkl_diagram(&mut self, id: &str, tkl: bool) {
        self.tkl.insert(id.to_owned(), tkl);
        if let Some(defaults) = &self.defaults {
            defaults.setBool_forKey(tkl, &NSString::from_str(&format!("KeyboardTKL.{id}")));
        }
    }

    // Use only the injected domain. Demo mode keeps lighting designs in memory.
    pub(super) fn light_zone(&self, key: &str) -> Option<isize> {
        self.defaults.as_ref().map(|d| d.integerForKey(&NSString::from_str(key)))
    }

    pub(super) fn save_light_zone(&self, key: &str, value: isize) {
        if let Some(defaults) = &self.defaults {
            defaults.setInteger_forKey(value, &NSString::from_str(key));
        }
    }

    // A single, versioned value keeps model names and their zones together.
    // Unknown or oversized values must never be treated as an empty collection.
    pub(super) fn lighting_models(&self) -> Option<String> {
        self.lighting_value("LightingModels.v1")
    }

    pub(super) fn lighting_value(&self, key: &str) -> Option<String> {
        let Some(defaults) = &self.defaults else {
            return Some(self.demo_lighting.get(key).cloned().unwrap_or_default());
        };
        let Some(value) = defaults.objectForKey(&NSString::from_str(key)) else {
            return Some(String::new());
        };
        let value = value.downcast::<NSString>().ok()?;
        (value.len() <= 8192).then(|| value.to_string())
    }

    pub(super) fn save_lighting_models(&mut self, before: &str, models: String) -> bool {
        self.save_lighting_value("LightingModels.v1", before, models)
    }

    pub(super) fn save_lighting_value(&mut self, key: &str, before: &str, models: String) -> bool {
        if models.len() > 8192 || self.lighting_value(key).as_deref() != Some(before) {
            return false;
        }
        if let Some(defaults) = &self.defaults {
            let value = NSString::from_str(&models);
            // SAFETY: NSString is a supported property-list type for NSUserDefaults.
            unsafe { defaults.setObject_forKey(Some(&value), &NSString::from_str(key)) };
        } else {
            self.demo_lighting.insert(key.to_owned(), models);
        }
        true
    }

    // Copy labels belong to this Mac. Never rename or rewrite a backup file.
    pub(super) fn copy_tag(&self, id: &str) -> Option<String> {
        let Some(defaults) = &self.defaults else {
            return Some(self.demo_copy_tags.get(id).cloned().unwrap_or_default());
        };
        let Some(value) = defaults.objectForKey(&NSString::from_str(&format!("MouseCopy.v1.{id}"))) else {
            return Some(String::new());
        };
        let value = value.downcast::<NSString>().ok()?;
        (value.len() <= 256).then(|| value.to_string())
    }

    pub(super) fn save_copy_tag(&mut self, id: &str, before: &str, tag: String) -> bool {
        if tag.len() > 256 || self.copy_tag(id).as_deref() != Some(before) {
            return false;
        }
        if let Some(defaults) = &self.defaults {
            let key = NSString::from_str(&format!("MouseCopy.v1.{id}"));
            if tag.is_empty() {
                defaults.removeObjectForKey(&key);
            } else {
                // SAFETY: NSString is a supported property-list type.
                unsafe { defaults.setObject_forKey(Some(&NSString::from_str(&tag)), &key) };
            }
        } else if tag.is_empty() {
            self.demo_copy_tags.remove(id);
        } else {
            self.demo_copy_tags.insert(id.to_owned(), tag);
        }
        true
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
        self.preferences.backup = None;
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
            *cursor = Some(Row::Toggle(setting));
        }
        self.preferences.toggle(setting);
        if setting == Appearance {
            self.apply_theme(w, cx);
        }
    }

    pub(super) fn preference_key(&mut self, key: &str, held: bool, w: &mut Window, cx: &mut Context<Self>) {
        use Row::{Backup, Toggle};
        let Some(editor::Op::Preferences { cursor, .. }) = &mut self.modal else { return };
        match key {
            "up" => {
                *cursor = Some(match cursor {
                    Some(Toggle(Layer)) => Toggle(Profile),
                    Some(Toggle(Profile)) => Toggle(Appearance),
                    Some(Backup) => Toggle(Layer),
                    _ if self.live.is_some() => Backup,
                    _ => Toggle(Layer),
                })
            }
            "down" => {
                *cursor = Some(match cursor {
                    Some(Toggle(Appearance)) => Toggle(Profile),
                    Some(Toggle(Profile)) => Toggle(Layer),
                    Some(Toggle(Layer)) if self.live.is_some() => Backup,
                    _ => Toggle(Appearance),
                })
            }
            _ if !held => match *cursor {
                Some(Toggle(setting)) => self.toggle_preference(setting, w, cx),
                Some(Backup) => self.configuration_backup(cx),
                None => *cursor = Some(Toggle(Appearance)),
            },
            _ => {}
        }
    }

    fn configuration_backup(&mut self, cx: &mut Context<Self>) {
        if self.is_saving() {
            return;
        }
        let Some(live) = &mut self.live else { return };
        let Some(reader) = live.reader.clone() else { return };
        if let Some(Ok(path)) = &self.preferences.backup {
            cx.reveal_path(path);
            return;
        }
        if let Some(editor::Op::Preferences { cursor, .. }) = &mut self.modal {
            *cursor = Some(Row::Backup);
        }
        self.preferences.backup = None;
        live.pending = Some("Sauvegarde en cours…");
        let task = cx.background_spawn(async move { reader.backup_configuration() });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |studio, cx| {
                if let Some(live) = &mut studio.live {
                    live.pending = None;
                }
                studio.preferences.backup = Some(result.map_err(|e| match e.kind() {
                    std::io::ErrorKind::StorageFull => "Espace disque insuffisant.".into(),
                    std::io::ErrorKind::PermissionDenied => "Accès refusé. Vérifie les droits du dossier.".into(),
                    std::io::ErrorKind::ReadOnlyFilesystem => "Le disque est en lecture seule.".into(),
                    _ if e.raw_os_error().is_some() => format!("Échec de la sauvegarde ({e})."),
                    _ => e.to_string(),
                }));
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn preferences_panel(&self, cursor: Option<Row>, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let p = &self.preferences;
        let mut themes = segments(t);
        for (light, label, glyph) in [(false, "Sombre", "moon"), (true, "Clair", "sun")] {
            let on = light == p.light;
            themes = themes.child(
                segment(t, on, ("appearance", light as usize), label, cx, move |s, w, cx| {
                    if s.preferences.light != light {
                        s.toggle_preference(Appearance, w, cx);
                    }
                })
                .flex_1()
                .h(px(34.))
                .child(icon(glyph, 16., t.segment_ink(on)))
                .child(bold(label, 13., t.segment_ink(on))),
            );
        }
        let mut panel = col()
            .gap(px(12.))
            .child(section("Apparence", t))
            .child(themes.when(cursor == Some(Row::Toggle(Appearance)), |d| d.border_color(rgb(t.text))))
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
                    .border_color(rgb(if cursor == Some(Row::Toggle(setting)) { t.dim } else { t.stroke }))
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
        if self.live.is_none() {
            return panel.child(text("En mode démo, ces réglages sont temporaires.", 12., t.dim));
        }
        let (label, detail) = match &p.backup {
            Some(Ok(_)) => ("Sauvegarde créée", "Afficher dans le Finder"),
            Some(Err(_)) => ("Réessayer la sauvegarde", "Sauvegarde non confirmée"),
            None if self.is_saving() => ("Sauvegarde en cours…", "Copie des fichiers enregistrés"),
            None => ("Créer une sauvegarde", "Profils, raccourcis, scripts et réglages enregistrés"),
        };
        let done = matches!(p.backup, Some(Ok(_)));
        panel = panel.child(line(t).my(px(5.))).child(section("Configuration Neuron", t)).child(
            button("config-backup", if done { detail } else { label }, cx, |s, _, cx| s.configuration_backup(cx))
                .h(px(58.))
                .px(px(11.))
                .justify_start()
                .bg(rgb(t.raised))
                .border_1()
                .border_color(rgb(if cursor == Some(Row::Backup) { t.dim } else { t.stroke }))
                .hover(move |d| d.bg(rgb(t.hover)))
                .child(col().gap(px(2.)).child(bold(label, 13., t.text)).child(text(detail, 12., t.sub)))
                .child(gap())
                .child(if done { icon("check", 17., t.green) } else { icon("copy", 16., t.sub) }),
        );
        if let Some(Err(error)) = &p.backup {
            panel.child(text(error.clone(), 12., t.sub))
        } else {
            panel.child(
                col()
                    .gap(px(4.))
                    .child(text("Les brouillons et la mémoire des appareils sont exclus.", 12., t.dim))
                    .child(text("Pour restaurer, maintiens ⌥ au lancement de Neuron.", 12., t.dim)),
            )
        }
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
        assert!(p.french_diagram("builtin", true));
        assert!(!p.french_diagram("1234:abcd", false));
        p.set_french_diagram("builtin", false);
        p.set_french_diagram("1234:abcd", true);
        assert!(!p.tkl_diagram("1234:abcd"));
        p.set_tkl_diagram("1234:abcd", true);
        assert!(p.save_copy_tag("sample", "", "+Jeu".into()));
        let key = "TartarusLighting.v1.razer:DEMO";
        assert!(p.save_lighting_value(key, "", "test".into()));
        let mut restored = Preferences::load(load());
        assert_eq!(restored.lighting_value(key).as_deref(), Some("test"));
        assert!(!restored.save_lighting_value(key, "", "stale".into()));
        assert_eq!(restored.lighting_models().as_deref(), Some(""));
        assert_eq!(restored.copy_tag("sample").as_deref(), Some("+Jeu"));
        assert!(!restored.save_copy_tag("sample", "", "stale".into()));
        assert!(restored.save_copy_tag("sample", "+Jeu", String::new()));
        assert_eq!(p.copy_tag("sample").as_deref(), Some(""));
        assert!(restored.tkl_diagram("1234:abcd"));
        assert!(!restored.tkl_diagram("1234:0001"));
        restored.set_tkl_diagram("1234:abcd", false);
        assert!(!Preferences::load(load()).tkl_diagram("1234:abcd"));
        assert!(!restored.french_diagram("builtin", true));
        assert!(restored.french_diagram("1234:abcd", false));
        assert!(!restored.french_diagram("1234:0001", false));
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
            settings_broken: false,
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
