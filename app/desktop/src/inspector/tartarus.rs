//! Only build bindings here. The runtime checks the live target again on press.
use super::*;
use neuron_core::{DeviceCommand as Command, LocalStick as Local, StickSetting as Setting, TartarusAction as Action};
use neuron_devices::razer::tartarus::StickMode;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Page {
    #[default]
    Profiles,
    Keymaps,
    Stick,
    Local,
}

impl Page {
    pub(super) fn for_command(command: Option<Command>) -> Self {
        match command {
            Some(Command::Tartarus { action }) => match action {
                Action::NextProfile | Action::PreviousProfile => Self::Profiles,
                Action::Keymap { .. } | Action::PreviousKeymap | Action::NextKeymap => Self::Keymaps,
                Action::Stick { .. } => Self::Stick,
                Action::Local { .. } => Self::Local,
            },
            _ => Self::Profiles,
        }
    }
}

pub(super) fn valid(unit: &model::Unit, action: Action) -> bool {
    let Some(r) = unit.reading.as_ref() else { return false };
    if unit.kind != Device::TartarusV2 || !r.supports_stick_edit {
        return false;
    }
    if matches!(action, Action::PreviousProfile | Action::NextProfile) {
        return r.razer.as_ref().is_some_and(|p| p.slots.len() > 1);
    }
    let Some(maps) = &r.keymaps else { return false };
    let Some(mode) = maps.stick.mode else { return false };
    if !matches!(action, Action::Local { .. })
        && mode == StickMode::Analog
        && (maps.stick.side.is_none() || maps.stick.orientation.is_none())
    {
        return false;
    }
    match action {
        Action::Keymap { number } => maps.names.iter().any(|&(n, _)| n == number),
        Action::NextKeymap | Action::PreviousKeymap => maps.names.len() > 1,
        Action::Stick { profile, keymap, setting } => {
            r.active == Some(profile)
                && maps.active == keymap
                && match setting {
                    Setting::Analog | Setting::FourWay | Setting::EightWay | Setting::CycleMode => profile == 1,
                    _ => mode == StickMode::Analog && maps.stick.side.is_some() && maps.stick.orientation.is_some(),
                }
        }
        Action::Local { .. } => true,
        _ => false,
    }
}

impl Studio {
    pub(super) fn pad_tabs(&self, page: Page, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let mut tabs = row().gap(px(3.)).rounded(px(9.)).p(px(3.)).bg(rgb(t.bg));
        for (i, (tab, title)) in [
            (Page::Profiles, "Profils"),
            (Page::Keymaps, "Dispositions"),
            (Page::Stick, "Stick"),
            (Page::Local, "Neuron"),
        ]
        .into_iter()
        .enumerate()
        {
            let on = page == tab;
            tabs = tabs.child(
                button(("pad-tab", i), title, cx, move |s, _, _| {
                    if let Some(p) = &mut s.picker
                        && p.pad_page != tab
                    {
                        p.pad_page = tab;
                        p.choice = None;
                    }
                })
                .aria_selected(on)
                .flex_1()
                .h(px(30.))
                .when_else(on, |b| b.bg(rgb(t.raised)), |b| b.hover(move |b| b.bg(rgb(t.hover))))
                .child(bold(title, 12., if on { t.text } else { t.sub })),
            );
        }
        tabs
    }

    pub(super) fn pad_options<E: IntoElement>(
        &self,
        page: Page,
        unit: &model::Unit,
        mut body: Stateful<Div>,
        option: impl Fn(&'static str, usize, String, Command) -> E,
    ) -> Stateful<Div> {
        let r = unit.reading.as_ref().unwrap();
        let t = self.theme;
        let group = |id, list: &[(&str, Action)]| {
            row().gap(px(5.)).flex_shrink_0().children(
                list.iter()
                    .enumerate()
                    .map(|(i, &(title, action))| option(id, i, title.into(), Command::Tartarus { action })),
            )
        };
        let note = |msg: &str| text(msg.to_string(), 12., t.sub).line_height(px(17.)).flex_shrink_0();
        if page == Page::Profiles {
            if valid(unit, Action::NextProfile) {
                body = body.child(group(
                    "profile-step",
                    &[("Précédent", Action::PreviousProfile), ("Suivant", Action::NextProfile)],
                ));
            }
            return body;
        }
        let Some(maps) = &r.keymaps else { return body.child(note("Actualise la disposition du pavé avec ⌘R.")) };
        let Some(profile) = r.active else { return body.child(note("Profil actif inconnu.")) };
        if maps.stick.mode.is_none() {
            return body.child(note("Mode du stick inconnu. Actualise le pavé avec ⌘R."));
        }
        if page != Page::Local && !valid(unit, Action::Keymap { number: maps.active }) {
            return body.child(note("Lecture du stick incomplète. Actualise le pavé avec ⌘R."));
        }
        match page {
            Page::Keymaps => {
                if maps.names.len() > 1 {
                    body = body.child(group(
                        "keymap-step",
                        &[("Précédente", Action::PreviousKeymap), ("Suivante", Action::NextKeymap)],
                    ));
                }
                for pair in maps.names.chunks(2) {
                    body = body.child(row().gap(px(5.)).flex_shrink_0().children(pair.iter().map(|(n, name)| {
                        let title = if name.is_empty() { format!("Disposition {n}") } else { format!("{n} · {name}") };
                        option(
                            "device-keymap",
                            usize::from(*n),
                            title,
                            Command::Tartarus { action: Action::Keymap { number: *n } },
                        )
                    })));
                }
                body.child(note("Change la disposition sur le profil actif du pavé."))
            }
            Page::Stick => {
                let edit = |setting| Action::Stick { profile, keymap: maps.active, setting };
                body = body.child(note(&format!(
                    "Écrit sur le pavé · Profil {profile} · Disposition {} uniquement",
                    maps.active
                )));
                if profile == 1 {
                    body = body.child(section("Mode", t)).child(group(
                        "pad-mode",
                        &[
                            ("Analogique", edit(Setting::Analog)),
                            ("4 directions", edit(Setting::FourWay)),
                            ("8 directions", edit(Setting::EightWay)),
                            ("Cycle", edit(Setting::CycleMode)),
                        ],
                    ));
                } else {
                    body = body.child(note("Le mode se règle sur le profil hybride 1."));
                }
                if valid(unit, edit(Setting::LeftStick)) {
                    body = body
                        .child(section("Orientation", t))
                        .child(group(
                            "pad-orientation",
                            &[
                                ("Par défaut", edit(Setting::DefaultOrientation)),
                                ("Pivoté", edit(Setting::Rotated)),
                                ("Basculer", edit(Setting::ToggleOrientation)),
                            ],
                        ))
                        .child(section("Affectation", t))
                        .child(group(
                            "pad-side",
                            &[
                                ("Stick gauche", edit(Setting::LeftStick)),
                                ("Stick droit", edit(Setting::RightStick)),
                                ("Basculer", edit(Setting::ToggleSide)),
                            ],
                        ));
                } else {
                    body = body.child(note(
                        "L’orientation et l’affectation nécessitent le mode analogique pur et une lecture complète.",
                    ));
                }
                body
            }
            Page::Local => {
                let set = |setting| Action::Local { setting };
                body.child(section("Sortie", t)).child(group("pad-route", &[
                    ("Neuron", set(Local::Neuron)), ("Manette", set(Local::Gamepad)),
                    ("Les deux", set(Local::Both)), ("Cycle", set(Local::CycleRoute)),
                ])).child(section("Rotation supplémentaire", t))
                .child(group("pad-turn", &[
                    ("Aucune", set(Local::NoTurn)), ("90° gauche", set(Local::Left)), ("90° droite", set(Local::Right)),
                    ("180°", set(Local::Half)), ("Cycle", set(Local::CycleTurn)),
                ])).child(note("Sur ce Mac · S’applique au profil et au mode actifs. Manette et Les deux nécessitent OpenJoystickDriver."))
            }
            Page::Profiles => unreachable!(),
        }
    }
}
