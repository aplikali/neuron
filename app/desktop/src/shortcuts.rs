//! Global shortcuts have a separate lifetime from device and profile drafts.
use super::*;
use gpui_kit::component::input::Input;
use inspector::Kind;
use neuron_core::{DeviceId, LayerMode, Modifiers, Shortcut, ShortcutProblem, Shortcuts, Trigger};

mod view;

pub(super) struct Panel {
    saved: Shortcuts,
    edit: Option<Draft>,
    error: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Step {
    #[default]
    Edit,
    Action,
    Profiles,
    Devices,
    Delete,
}

#[derive(Default)]
pub(super) struct Draft {
    index: Option<usize>,
    pub combo: Option<(Key, Modifiers)>,
    pub on: Trigger,
    pub profiles: Option<Vec<String>>,
    devices: Option<Vec<DeviceId>>,
    pub action: Option<Binding>,
    pub step: Step,
}

impl Draft {
    fn new(index: usize, item: &Shortcut) -> Self {
        Self {
            index: Some(index),
            combo: Some((item.key, item.modifiers)),
            on: item.on,
            profiles: item.profiles.clone(),
            devices: item.devices.clone(),
            action: Some(item.action.clone()),
            step: Step::Edit,
        }
    }

    fn set_trigger(&mut self, on: Trigger) {
        self.on = on;
        if on != Trigger::Press
            && let Some((_, mods)) = &mut self.combo
        {
            *mods = Modifiers::NONE;
        }
    }

    pub fn hold(&self) -> bool {
        self.on == Trigger::Press
    }

    fn item(&self) -> Option<Shortcut> {
        let (key, modifiers) = self.combo?;
        Some(Shortcut {
            key,
            modifiers,
            on: self.on,
            devices: self.devices.clone(),
            profiles: self.profiles.clone(),
            action: self.action.clone()?,
        })
    }

    pub fn combination(&self) -> String {
        self.combo.map_or_else(|| "Choisir une touche".into(), |(key, mods)| combination(key, mods))
    }
}

fn combination(key: Key, mods: Modifiers) -> String {
    [Key(0xe0), Key(0xe2), Key(0xe1), Key(0xe3)]
        .into_iter()
        .filter(|&k| mods.contains(Modifiers::of_key(k)))
        .chain([key])
        .map(model::key_label)
        .collect::<Vec<_>>()
        .join(" ")
}

fn trigger_name(on: Trigger) -> &'static str {
    match on {
        Trigger::Press => "Appui",
        Trigger::Release => "Relâchement",
        Trigger::Double => "Double appui",
    }
}

pub(super) fn examples() -> Shortcuts {
    Shortcuts {
        shortcuts: vec![
            Shortcut {
                key: Key::from_name("f13").unwrap(),
                modifiers: Modifiers::NONE,
                on: Trigger::Press,
                profiles: Some(vec!["Gaming".into()]),
                devices: None,
                action: Binding::layer(LayerMode::Hold, "shift"),
            },
            Shortcut {
                key: Key::LEFT_SHIFT,
                modifiers: Modifiers::NONE,
                on: Trigger::Double,
                profiles: None,
                devices: None,
                action: Binding::Profile { profile: "Bureau".into() },
            },
        ],
    }
}

impl Studio {
    pub(super) fn open_shortcuts(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let result = match &self.live {
            Some(l) => l
                .reader
                .as_ref()
                .ok_or_else(|| "Le moteur est indisponible.".to_string())
                .and_then(|reader| reader.engine.routing.shortcuts()),
            None => Ok(self.demo_shortcuts.clone()),
        };
        let (saved, error) = match result {
            Ok(list) => (list, None),
            Err(e) => (Shortcuts::default(), Some(format!("Impossible de lire les raccourcis. {e}"))),
        };
        self.shortcuts = Some(Panel { saved, error, edit: None });
        self.filter.update(cx, |f, cx| {
            f.set_value("", w, cx);
            f.focus(w, cx);
        });
    }

    pub(super) fn shortcut_edit(&self) -> Option<&Draft> {
        self.shortcuts.as_ref()?.edit.as_ref()
    }

    pub(super) fn edit_shortcut(&mut self, index: Option<usize>, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &mut self.shortcuts else { return };
        if p.error.is_some() {
            return;
        }
        p.edit = Some(index.map_or_else(Draft::default, |i| Draft::new(i, &p.saved.shortcuts[i])));
        w.focus(&self.focus, cx);
    }

    pub(super) fn back_shortcuts(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &mut self.shortcuts else { return };
        if let Some(edit) = &mut p.edit {
            p.error = None;
            if edit.step != Step::Edit {
                edit.step = Step::Edit;
            } else {
                p.edit = None;
                self.filter.update(cx, |field, cx| field.focus(w, cx));
            }
        } else {
            self.shortcuts = None;
            w.focus(&self.focus, cx);
            // Inventory updates are deferred while choosing a device or profile.
            self.read_inventory(false, cx);
        }
        cx.notify();
    }

    pub(super) fn change_shortcut(&mut self, update: impl FnOnce(&mut Draft)) {
        if let Some(p) = &mut self.shortcuts
            && let Some(edit) = &mut p.edit
        {
            p.error = None;
            update(edit);
        }
    }

    pub(super) fn set_shortcut_action(&mut self, binding: Binding) {
        self.change_shortcut(|e| {
            e.action = Some(binding);
            e.step = Step::Edit;
        });
    }

    // Only saved layers can be targeted. The same layer id can exist in several profiles.
    pub(super) fn shortcut_layers<'a>(
        &'a self,
        profiles: Option<&[String]>,
        mode: LayerMode,
    ) -> Vec<&'a neuron_core::Layer> {
        let mut layers = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        let mut add = |id: &str, profile: &'a neuron_core::Profile| {
            if profiles.is_some_and(|ids| !ids.iter().any(|v| v == id)) {
                return;
            }
            for layer in profile.layers.iter().skip(usize::from(mode != LayerMode::MoveTo)) {
                if seen.insert(layer.id.0.clone()) {
                    layers.push(layer);
                }
            }
        };
        if let Some(l) = &self.live {
            for (id, p) in l.docs.saved() {
                add(id, p);
            }
        } else {
            for p in &self.session.profiles {
                add(&p.name, p);
            }
        }
        layers
    }

    pub(super) fn shortcut_label(&self, a: &Binding, profiles: Option<&[String]>) -> String {
        if let Binding::Layer { layer, mode } = a {
            let name = self
                .shortcut_layers(profiles, *mode)
                .into_iter()
                .find(|l| &l.id == layer)
                .map_or("Couche indisponible", |l| l.name.as_str());
            let verb = match mode {
                LayerMode::Hold => "Maintenir",
                LayerMode::Toggle => "Basculer",
                LayerMode::MoveTo => "Aller à",
                LayerMode::OneShot => "Une fois",
            };
            return format!("{verb} · {name}");
        }
        self.session.action_label(a)
    }

    fn shortcut_change(&self, p: &Panel, edit: &Draft) -> Result<Shortcuts, String> {
        let mut next = p.saved.clone();
        if edit.step == Step::Delete {
            next.shortcuts.remove(edit.index.unwrap());
            return Ok(next);
        }
        let item = edit.item().ok_or("Choisis une touche et une action.")?;
        if item.devices.as_ref().is_some_and(Vec::is_empty) || item.profiles.as_ref().is_some_and(Vec::is_empty) {
            return Err("Sélectionne au moins un élément ou choisis « Tous ».".into());
        }
        if !edit.hold()
            && match &item.action {
                Binding::Layer { mode, .. } => *mode == LayerMode::Hold,
                Binding::Device { command, .. } => command.held(),
                _ => false,
            }
        {
            return Err("Pour maintenir une action, choisis « Appui ».".into());
        }
        if let Binding::Layer { layer, mode } = &item.action
            && !self.shortcut_layers(item.profiles.as_deref(), *mode).iter().any(|l| &l.id == layer)
        {
            return Err("Choisis une couche disponible pour ces profils.".into());
        }
        let index = edit.index.unwrap_or(next.shortcuts.len());
        if let Some(old) = next.shortcuts.get_mut(index) {
            *old = item;
        } else {
            next.shortcuts.push(item);
        }
        for issue in next.problems() {
            match issue {
                ShortcutProblem::Conflict { first, second } if first == index || second == index => {
                    let other = if first == index { second } else { first };
                    return Err(format!(
                        "Ce raccourci déclenche déjà « {} » pour les mêmes profils ou appareils.",
                        self.shortcut_label(&next.shortcuts[other].action, next.shortcuts[other].profiles.as_deref())
                    ));
                }
                ShortcutProblem::ModifiersOnRelease(i) if i == index => return Err("Choisis une touche seule.".into()),
                _ => {}
            }
        }
        Ok(next)
    }

    pub(super) fn save_shortcut(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = &self.shortcuts else { return };
        let Some(edit) = &panel.edit else { return };
        if !matches!(edit.step, Step::Edit | Step::Delete) || self.is_saving() {
            return;
        }
        let next = match self.shortcut_change(panel, edit) {
            Ok(next) => next,
            Err(error) => {
                self.shortcuts.as_mut().unwrap().error = Some(error);
                return;
            }
        };
        let Some(live) = &mut self.live else {
            self.demo_shortcuts = next.clone();
            self.finish_shortcut(Ok(next), w, cx);
            return;
        };
        let Some(reader) = live.reader.clone() else { return };
        live.pending = Some("Enregistrement des raccourcis…");
        let expected = panel.saved.clone();
        let task = cx.background_spawn(async move {
            reader.engine.routing.save_shortcuts_if_current(&expected, next.clone()).map(|()| next)
        });
        cx.spawn_in(w, async move |view, cx| {
            let result = task.await;
            let _ = view.update_in(cx, |s, w, cx| {
                if let Some(live) = &mut s.live {
                    live.pending = None;
                }
                s.finish_shortcut(result, w, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn finish_shortcut(&mut self, result: Result<Shortcuts, String>, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &mut self.shortcuts else { return };
        match result {
            Ok(saved) => {
                p.saved = saved;
                p.edit = None;
                p.error = None;
                self.filter.update(cx, |field, cx| field.focus(w, cx));
            }
            Err(error) => p.error = Some(error),
        }
    }
}
