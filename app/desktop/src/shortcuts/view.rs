use super::*;

const ACTIONS: [(Kind, &str, &str); 9] = [
    (Kind::Keys, "keyboard", "Clavier"),
    (Kind::Mouse, "mouse", "Souris"),
    (Kind::Media, "music-2", "Média"),
    (Kind::Text, "type", "Texte"),
    (Kind::Layer, "layers", "Couche Neuron"),
    (Kind::Profile, "arrow-left-right", "Profil Neuron"),
    (Kind::Device, "cpu", "Appareil"),
    (Kind::Script, "file-code", "Script"),
    (Kind::Off, "circle-slash", "Désactiver"),
];

fn summary<T>(ids: Option<&[T]>, name: impl Fn(&T) -> String, all: &str, plural: &str, expand: bool) -> String {
    match ids {
        None => all.into(),
        Some([]) => "Aucune sélection".into(),
        Some([id]) => name(id),
        Some(many) if expand => {
            let names = many.iter().map(name).collect::<Vec<_>>().join(", ");
            format!("{} {plural} ({names})", many.len())
        }
        Some(many) => format!("{} {plural}", many.len()),
    }
}

fn source_title(unit: &model::Unit) -> String {
    if unit.reading.as_ref().is_some_and(|r| r.status == live::State::Disconnected) {
        format!("{} (déconnecté)", unit.name)
    } else {
        unit.name.clone()
    }
}

fn toggle<T: PartialEq>(ids: &mut Option<Vec<T>>, id: T) {
    let list = ids.get_or_insert_default();
    if list.contains(&id) {
        list.retain(|v| *v != id);
    } else {
        list.push(id);
    }
}

impl Studio {
    fn profile_scope(&self, ids: Option<&[String]>, expand: bool) -> String {
        summary(
            ids,
            |id| self.session.saved_profiles.get(id).cloned().unwrap_or_else(|| "Profil indisponible".into()),
            "Tous les profils",
            "profils",
            expand,
        )
    }

    fn missing_source(&self, id: &str) -> String {
        self.session
            .device_names
            .get(id)
            .map_or_else(|| "Appareil déconnecté".into(), |name| format!("{name} (déconnecté)"))
    }

    fn device_scope(&self, ids: Option<&[DeviceId]>, expand: bool) -> String {
        summary(
            ids,
            |id| {
                self.session.units.iter().find(|u| &u.id == id).map_or_else(|| self.missing_source(&id.0), source_title)
            },
            "Tous les appareils",
            "appareils",
            expand,
        )
    }

    pub(crate) fn shortcuts_dialog(&self, p: &Panel, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let mut card = col()
            .w(px(if p.edit.is_some() { 610. } else { 760. }))
            .bg(rgb(t.panel))
            .rounded(px(16.))
            .border_1()
            .border_color(rgb(t.stroke))
            .p(px(24.))
            .gap(px(18.))
            .occlude()
            .shadow_xl();
        let title = match &p.edit {
            None => "Raccourcis",
            Some(e) => match e.step {
                Step::Edit if e.index.is_none() => "Nouveau raccourci",
                Step::Edit => "Modifier le raccourci",
                Step::Action => "Choisir une action",
                Step::Profiles => "Profils Neuron",
                Step::Devices => "Appareils sources",
                Step::Delete => "Supprimer le raccourci ?",
            },
        };
        card = card.child(
            row().gap(px(10.)).child(icon("keyboard", 20., t.sub)).child(bold(title, 19., t.text)).child(gap()).child(
                button("shortcuts-close", "Fermer", cx, Self::back_shortcuts)
                    .size(px(32.))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .child(icon("x", 16., t.sub))
                    .tooltip(|w, cx| Tooltip::new("Fermer").build(w, cx)),
            ),
        );
        if let Some(e) = &p.edit {
            card = match e.step {
                Step::Edit => card.child(self.shortcut_form(e, cx)),
                Step::Action => card.child(self.shortcut_actions(e, cx)),
                Step::Devices | Step::Profiles => card.child(self.shortcut_scope(e, cx)),
                Step::Delete => {
                    card.child(text(format!("« {} » ne déclenchera plus cette action.", e.combination()), 14., t.sub))
                }
            };
        } else if p.error.is_none() {
            card = card.child(self.shortcut_list(p, cx));
        }
        if let Some(error) = &p.error {
            card = card.child(text(error.clone(), 13., t.text).max_h(px(60.)).overflow_hidden());
        }
        if let Some(e) = &p.edit {
            let delete = e.step == Step::Delete;
            let mut bottom = row().gap(px(10.));
            if e.index.is_some() && e.step == Step::Edit {
                bottom = bottom.child(
                    button("shortcut-remove", "Supprimer", cx, |s, _, _| s.change_shortcut(|e| e.step = Step::Delete))
                        .h(px(36.))
                        .px(px(10.))
                        .hover(move |d| d.bg(rgb(t.hover)))
                        .child(icon("trash", 15., t.sub))
                        .child(text("Supprimer", 13., t.sub)),
                );
            }
            bottom = bottom.child(gap());
            if delete || e.step == Step::Edit {
                let ready = delete || (e.combo.is_some() && e.action.is_some());
                let label = if delete { "Supprimer" } else { "Enregistrer" };
                bottom = bottom
                    .child(
                        button("shortcut-cancel", "Annuler", cx, Self::back_shortcuts)
                            .h(px(36.))
                            .px(px(12.))
                            .hover(move |d| d.bg(rgb(t.hover)))
                            .child(bold("Annuler", 13., t.sub)),
                    )
                    .child(
                        button("shortcut-save", label, cx, Self::save_shortcut)
                            .h(px(36.))
                            .px(px(16.))
                            .bg(rgb(t.text))
                            .when(!ready, |d| d.opacity(0.35).cursor_default())
                            .child(bold(label, 13., t.bg)),
                    );
            } else {
                bottom = bottom.child(
                    button("shortcut-back", "Retour", cx, Self::back_shortcuts)
                        .h(px(36.))
                        .px(px(16.))
                        .bg(rgb(t.raised))
                        .child(bold("Retour", 13., t.text)),
                );
            }
            card = card.child(line(t)).child(bottom);
        }
        row()
            .absolute()
            .size_full()
            .justify_center()
            .child(
                div()
                    .id("shortcuts-shade")
                    .absolute()
                    .size_full()
                    .occlude()
                    .bg(rgba(0x040608a8))
                    .when(p.edit.is_none(), |d| d.on_click(cx.listener(|s, _, w, cx| s.back_shortcuts(w, cx)))),
            )
            .child(card)
    }

    fn shortcut_list(&self, p: &Panel, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let query = navigation::searchable(self.filter.read(cx).value().trim());
        let filtering = !query.is_empty();
        let mut list = col().id("shortcut-list").h(px(338.)).overflow_y_scroll().gap(px(5.));
        let mut count = 0;
        for (i, item) in p.saved.shortcuts.iter().enumerate() {
            let keys = combination(item.key, item.modifiers);
            let name = self.shortcut_label(&item.action, item.profiles.as_deref());
            let on = trigger_name(item.on);
            let profiles = self.profile_scope(item.profiles.as_deref(), filtering);
            let devices = self.device_scope(item.devices.as_deref(), filtering);
            if filtering {
                let terms = navigation::searchable(&format!("{keys} {on} {name} {profiles} {devices}"));
                if !query.split_whitespace().all(|word| terms.contains(word)) {
                    continue;
                }
            }
            let scope = format!("{profiles}  ·  {devices}");
            count += 1;
            list = list.child(
                button(("shortcut", i), format!("{keys} · {on} · {name} · {scope}"), cx, move |s, w, cx| {
                    s.edit_shortcut(Some(i), w, cx)
                })
                .h(px(62.))
                .px(px(14.))
                .gap(px(16.))
                .justify_start()
                .bg(rgb(t.raised))
                .hover(move |d| d.bg(rgb(t.hover)))
                .when(filtering, |row| {
                    let detail = scope.clone();
                    row.tooltip(move |w, cx| Tooltip::new(detail.clone()).build(w, cx))
                })
                .child(
                    col().w(px(144.)).gap(px(2.)).child(bold(keys, 15., t.text).truncate()).child(text(on, 12., t.sub)),
                )
                .child(icon("arrow-right", 15., t.dim))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(bold(name, 14., t.text).truncate())
                        .child(text(scope, 12., t.sub).truncate()),
                )
                .child(icon("chevron-right", 15., t.dim)),
            );
        }
        if count == 0 {
            let msg = if query.is_empty() {
                "Crée un raccourci pour déclencher une action depuis le clavier."
            } else {
                "Aucun raccourci trouvé."
            };
            list = list.child(text(msg, 14., t.sub).mt(px(80.)).text_center());
        }
        col()
            .gap(px(14.))
            .child(
                row()
                    .gap(px(12.))
                    .child(
                        div().flex_1().child(
                            Input::new(&self.filter)
                                .cleanable(true)
                                .prefix(icon("search", 14., t.dim))
                                .aria_label("Rechercher un raccourci"),
                        ),
                    )
                    .child(
                        button("shortcut-add", "Nouveau raccourci", cx, |s, w, cx| s.edit_shortcut(None, w, cx))
                            .h(px(34.))
                            .px(px(14.))
                            .bg(rgb(t.text))
                            .child(icon("plus", 14., t.bg))
                            .child(bold("Nouveau", 13., t.bg)),
                    ),
            )
            .child(list)
            .child(text(
                "Les raccourcis s’appliquent après les assignations Neuron, sur toutes les couches.",
                12.,
                t.dim,
            ))
    }

    fn shortcut_form(&self, e: &Draft, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let mut modes = row().gap(px(6.));
        for (i, on) in [Trigger::Press, Trigger::Release, Trigger::Double].into_iter().enumerate() {
            let selected = on == e.on;
            let name = trigger_name(on);
            modes = modes.child(
                button(("shortcut-on", i), name, cx, move |s, _, _| s.change_shortcut(|e| e.set_trigger(on)))
                    .aria_selected(selected)
                    .h(px(33.))
                    .flex_1()
                    .bg(rgb(if selected { t.text } else { t.raised }))
                    .child(bold(name, 13., if selected { t.bg } else { t.sub })),
            );
        }
        let hint = match e.on {
            Trigger::Press => "La combinaison exacte déclenche l’action et remplace la frappe.",
            Trigger::Release => "La touche est transmise. L’action se déclenche à chaque relâchement.",
            Trigger::Double => "Appuie deux fois sur la touche seule. Les deux frappes sont transmises.",
        };
        let action = e
            .action
            .as_ref()
            .map_or_else(|| "Choisir une action".into(), |a| self.shortcut_label(a, e.profiles.as_deref()));
        let kind = inspector::kind(e.action.as_ref());
        let mut scopes = row().gap(px(10.));
        for (id, step, label, glyph) in [
            ("shortcut-profiles", Step::Profiles, self.profile_scope(e.profiles.as_deref(), false), "layers"),
            ("shortcut-devices", Step::Devices, self.device_scope(e.devices.as_deref(), false), "cpu"),
        ] {
            scopes = scopes.child(
                button(id, label.clone(), cx, move |s, _, _| s.change_shortcut(|e| e.step = step))
                    .flex_1()
                    .min_w_0()
                    .h(px(42.))
                    .px(px(12.))
                    .bg(rgb(t.raised))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .child(icon(glyph, 16., t.sub))
                    .child(bold(label, 13., t.text).truncate())
                    .child(gap())
                    .child(icon("chevron-down", 14., t.dim)),
            );
        }
        let change =
            |s: &mut Studio, _: &mut Window, _: &mut Context<Studio>| s.change_shortcut(|e| e.step = Step::Action);
        col()
            .gap(px(16.))
            .child(
                col()
                    .gap(px(9.))
                    .child(section("Déclenchement", t))
                    .child(modes)
                    .child(
                        row()
                            .gap(px(8.))
                            .child(
                                button("shortcut-key", "Choisir une touche", cx, |s, w, cx| {
                                    s.open_trigger(false, w, cx)
                                })
                                .flex_1()
                                .h(px(46.))
                                .px(px(14.))
                                .bg(rgb(t.raised))
                                .hover(move |d| d.bg(rgb(t.hover)))
                                .child(bold(e.combination(), 15., t.text))
                                .child(gap())
                                .child(icon("chevron-down", 14., t.dim)),
                            )
                            .child(
                                button("shortcut-capture", "Capturer", cx, |s, w, cx| s.open_trigger(true, w, cx))
                                    .h(px(46.))
                                    .px(px(16.))
                                    .bg(rgb(t.raised))
                                    .hover(move |d| d.bg(rgb(t.hover)))
                                    .child(icon("circle-dot", 15., t.sub))
                                    .child(bold("Capturer", 13., t.text)),
                            ),
                    )
                    .child(text(hint, 12., t.sub)),
            )
            .child(
                col().gap(px(9.)).child(section("Action", t)).child(
                    row()
                        .gap(px(8.))
                        .child(
                            button("shortcut-action", action.clone(), cx, move |s, w, cx| {
                                if matches!(kind, Kind::Inherit | Kind::Off) {
                                    change(s, w, cx)
                                } else {
                                    s.open_picker(kind, w, cx)
                                }
                            })
                            .flex_1()
                            .min_w_0()
                            .h(px(44.))
                            .px(px(14.))
                            .bg(rgb(t.raised))
                            .hover(move |d| d.bg(rgb(t.hover)))
                            .child(bold(action, 14., t.text).truncate())
                            .child(gap())
                            .child(icon("chevron-right", 14., t.dim)),
                        )
                        .when(e.action.is_some(), |r| {
                            r.child(
                                button("shortcut-change", "Changer d’action", cx, change)
                                    .h(px(44.))
                                    .px(px(14.))
                                    .bg(rgb(t.raised))
                                    .hover(move |d| d.bg(rgb(t.hover)))
                                    .child(bold("Changer", 13., t.text)),
                            )
                        }),
                ),
            )
            .child(col().gap(px(9.)).child(section("Appliquer à", t)).child(scopes))
    }

    fn shortcut_actions(&self, e: &Draft, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let mut grid = col().gap(px(8.));
        for group in ACTIONS.chunks(3) {
            let mut r = row().gap(px(8.));
            for &(kind, glyph, name) in group {
                let selected = inspector::kind(e.action.as_ref()) == kind;
                r = r.child(
                    button(format!("shortcut-{glyph}"), name, cx, move |s, w, cx| {
                        if kind == Kind::Off {
                            s.set_shortcut_action(Binding::Disabled);
                        } else {
                            s.open_picker(kind, w, cx);
                        }
                    })
                    .aria_selected(selected)
                    .h(px(72.))
                    .flex_1()
                    .flex_col()
                    .border_1()
                    .border_color(rgb(if selected { t.accent } else { t.stroke }))
                    .bg(rgb(t.raised))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .child(icon(glyph, 18., t.sub))
                    .child(bold(name, 13., t.text)),
                );
            }
            grid = grid.child(r);
        }
        grid
    }

    fn shortcut_scope(&self, e: &Draft, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let devices = e.step == Step::Devices;
        let selected = if devices { e.devices.is_none() } else { e.profiles.is_none() };
        let label = if devices { "Tous les appareils" } else { "Tous les profils" };
        let mut list = col()
            .id("scope-list")
            .gap(px(5.))
            .max_h(px(354.))
            .overflow_y_scroll()
            .child(
                button("scope-all", label, cx, move |s, _, _| {
                    s.change_shortcut(|e| if devices { e.devices = None } else { e.profiles = None })
                })
                .aria_selected(selected)
                .h(px(38.))
                .px(px(12.))
                .bg(rgb(t.raised))
                .child(bold(label, 13., t.text))
                .child(gap())
                .when(selected, |d| d.child(icon("check", 16., t.text))),
            )
            .child(line(t));
        let mut entries: Vec<(String, String)> = if devices {
            self.session
                .units
                .iter()
                .filter(|u| !u.id.0.contains('@'))
                .map(|u| (u.id.0.clone(), source_title(u)))
                .collect()
        } else {
            self.session.saved_profiles.iter().map(|(id, name)| (id.clone(), name.clone())).collect()
        };
        let ids: Vec<&String> = if devices {
            e.devices.iter().flatten().map(|id| &id.0).collect()
        } else {
            e.profiles.iter().flatten().collect()
        };
        for id in &ids {
            if !entries.iter().any(|(key, _)| key == *id) {
                let name = if devices { self.missing_source(id) } else { "Profil indisponible".into() };
                entries.push(((*id).clone(), name));
            }
        }
        for (i, (id, name)) in entries.into_iter().enumerate() {
            let on = ids.contains(&&id);
            list = list.child(
                button(("scope", i), name.clone(), cx, move |s, _, _| {
                    s.change_shortcut(|e| {
                        if devices {
                            toggle(&mut e.devices, DeviceId(id.clone()))
                        } else {
                            toggle(&mut e.profiles, id.clone())
                        }
                    })
                })
                .aria_selected(on)
                .h(px(38.))
                .px(px(12.))
                .bg(rgb(if on { t.tint } else { t.panel }))
                .hover(move |d| d.bg(rgb(t.hover)))
                .child(text(name, 14., t.text).truncate())
                .child(gap())
                .when(on, |d| d.child(icon("check", 16., t.text))),
            );
        }
        col()
            .gap(px(12.))
            .child(text("Sélection multiple · « Tous » inclut aussi les ajouts futurs.", 13., t.sub))
            .child(list)
    }
}
