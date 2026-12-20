//! Compare stored slots independently of the live table and pending edits.
//! Buttons go to a native draft. DPI stages use their own review and confirmation.
mod copies;
mod dpi;
mod filters;
use super::*;
pub(super) use copies::Copies;
use editor::Op;
use filters::Filters;
use gpui_kit::base::TestSupportExt;
use naga::Area;
use neuron_devices::razer::{mapping::Action, presets::Presets};
use neuron_io::PresetTarget;
use neuron_runtime::ButtonActions;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Saved {
    pub buttons: Vec<ButtonActions>,
    pub dpi: Presets,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Comparison {
    targets: [PresetTarget; 2],
    token: u64,
    result: Option<Result<[Saved; 2], String>>,
    filters: Filters,
    snapshot: Option<String>,
    selected: BTreeSet<native::Location>,
}

const STALE: &str = "La souris ou les profils ont changé. Ferme cette fenêtre et actualise avec ⌘R.";

struct Button {
    area: Area,
    name: String,
}

struct Entry {
    at: Option<native::Location>,
    group: &'static str,
    area: Area,
    name: String,
    values: [String; 2],
    different: bool,
    incomplete: bool,
}

fn entries(pair: &[Saved; 2], names: &BTreeMap<u8, Button>) -> Vec<Entry> {
    let [a, b] = pair;
    let mut rows = vec![Entry {
        at: None,
        group: "Sensibilité",
        area: Area::All,
        name: "Palier sélectionné".into(),
        values: [a, b].map(|p| format!("Palier {}", p.dpi.selected())),
        different: a.dpi.selected() != b.dpi.selected(),
        incomplete: false,
    }];
    for i in 0..a.dpi.axes().len().max(b.dpi.axes().len()) {
        let values = [a, b].map(|p| p.dpi.axes().nth(i));
        rows.push(Entry {
            at: None,
            group: "Sensibilité",
            area: Area::All,
            name: format!("Palier {} · DPI", i + 1),
            different: values[0] != values[1],
            incomplete: false,
            values: values.map(|v| v.map_or_else(|| "Absent".into(), presets::label)),
        });
    }
    let buttons: BTreeSet<_> = pair.iter().flat_map(|p| p.buttons.iter().map(|b| b.button)).collect();
    let mut buttons: Vec<_> = buttons.into_iter().collect();
    buttons.sort_by_key(|id| {
        let area = names.get(id).map(|b| b.area);
        (area.is_none(), area)
    });
    for (layer, group) in ["Standard", "Hypershift"].into_iter().enumerate() {
        for &id in &buttons {
            let at = (layer, usize::from(id));
            let actions = [a, b].map(|p| native::action_at(&p.buttons, at));
            let incomplete = actions.iter().any(|a| matches!(a, Err(_) | Ok(Action::Unknown { .. })));
            let button = names.get(&id);
            rows.push(Entry {
                at: Some(at),
                group,
                area: button.map_or(Area::All, |b| b.area),
                name: button.map(|b| b.name.clone()).unwrap_or_else(|| format!("Bouton 0x{id:02X}")),
                different: !incomplete && actions[0] != actions[1],
                incomplete,
                values: actions.map(|a| a.map_or_else(String::from, |a| native::Value::Button(a.clone()).detail())),
            });
        }
    }
    rows
}

impl Saved {
    fn read(reader: &neuron_runtime::Reader, t: &PresetTarget) -> Result<Self, String> {
        // Pin the USB route. A unit lookup could follow a reconnect to Bluetooth.
        let buttons = reader
            .razer_buttons(&t.address, t.profile)
            .map_err(|_| format!("Impossible de lire les boutons du profil {}.", t.profile))?;
        // Check the serial, occupied slots and active profile after the button read.
        let dpi = reader
            .dpi_presets(t.clone())
            .map_err(|_| format!("Impossible de confirmer la souris et les paliers du profil {}.", t.profile))?;
        Ok(Saved { buttons, dpi })
    }
}

impl Comparison {
    pub(super) fn title(&self) -> &'static str {
        if self.snapshot.is_some() { "Comparer avec une copie locale" } else { "Comparer les profils embarqués" }
    }

    fn direction(&self) -> String {
        let [left, right] = &self.targets;
        if self.snapshot.is_some() {
            format!("Copie locale → Profil {}", left.profile)
        } else {
            format!("Profil {} → Profil {}", right.profile, left.profile)
        }
    }
}

impl Studio {
    pub(super) fn mouse_comparison_button(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let t = self.theme;
        let other = self.default_comparison()?;
        Some(
            button("compare-mouse", "Comparer les profils embarqués", cx, move |s, w, cx| {
                s.compare_mouse(other, w, cx);
            })
            .w_full()
            .h(px(34.))
            .px(px(8.))
            .hover(move |d| d.bg(rgb(t.raised)))
            .child(icon("layers", 15., t.sub))
            .child(bold("Comparer les profils", 13., t.text))
            .child(gap())
            .child(icon("chevron-right", 14., t.dim)),
        )
    }

    fn default_comparison(&self) -> Option<u8> {
        if self.inventory_pending() {
            return None;
        }
        let p = self.session.native_profiles()?;
        let source = self.preset_target(p.shown().number)?;
        p.slots
            .iter()
            .map(|s| s.number)
            .filter(|&n| n != source.profile && self.preset_target(n).is_some())
            .min_by_key(|&n| (n != source.active, n))
    }

    fn comparison_current(&self, pair: &[PresetTarget; 2], local: bool) -> bool {
        !self.inventory_pending()
            && self.session.native_number() == Some(pair[0].profile)
            && (if local { pair[0] == pair[1] } else { pair[0].profile != pair[1].profile })
            && pair.iter().all(|t| self.preset_target(t.profile).as_ref() == Some(t))
    }

    pub(super) fn compare_mouse(&mut self, other: u8, w: &mut Window, cx: &mut Context<Self>) {
        if self.is_saving() || self.inventory_pending() {
            return;
        }
        let Some(source) = self.session.native_number().and_then(|n| self.preset_target(n)) else { return };
        let Some(right) = self.preset_target(other) else { return };
        let targets = [source, right];
        if !self.comparison_current(&targets, false) {
            return self.open_op(Op::Error(STALE.into()), w, cx);
        }
        let filters = match &self.modal {
            Some(Op::CompareMouse(d)) => d.filters,
            _ => Filters::default(),
        };
        self.dialog_scroll = ScrollHandle::new();
        let mut data = Comparison {
            targets: targets.clone(),
            token: 0,
            result: None,
            filters,
            snapshot: None,
            selected: BTreeSet::new(),
        };
        let Some(live) = &mut self.live else {
            let slots = &self.session.native_profiles().unwrap().slots;
            data.result = Some(Ok(targets.map(|t| {
                let slot = slots.iter().find(|p| p.number == t.profile).unwrap();
                Saved {
                    buttons: slot.mappings.clone(),
                    dpi: slot.demo_presets.clone().unwrap_or_else(|| demo::presets(t.profile)),
                }
            })));
            return self.open_op(Op::CompareMouse(Box::new(data)), w, cx);
        };
        live.preview_token += 1;
        let token = live.preview_token;
        data.token = token;
        let reader = live.reader.clone();
        self.open_op(Op::CompareMouse(Box::new(data)), w, cx);
        if cfg!(test) {
            return;
        }
        let Some(reader) = reader else { return self.open_op(Op::Error("Le moteur est indisponible.".into()), w, cx) };
        let task =
            cx.background_spawn(
                async move { Ok([Saved::read(&reader, &targets[0])?, Saved::read(&reader, &targets[1])?]) },
            );
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |studio, cx| {
                studio.finish_mouse_comparison(token, result);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn finish_mouse_comparison(&mut self, token: u64, result: Result<[Saved; 2], String>) {
        let Some(Op::CompareMouse(data)) = &mut self.modal else { return };
        if data.token != token || data.result.is_some() {
            return;
        }
        data.result = Some(result.and_then(|pair| {
            if pair.iter().zip(&data.targets).any(|(p, t)| p.dpi.profile() != t.profile || p.buttons.is_empty()) {
                return Err("Lecture incomplète.".into());
            }
            Ok(pair)
        }));
    }

    fn stage_comparison(&mut self, expected: &Comparison, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Op::CompareMouse(current)) = &self.modal else { return };
        if current.as_ref() != expected
            || self.is_saving()
            || !self.comparison_current(&expected.targets, expected.snapshot.is_some())
        {
            return;
        }
        let Some(Ok(pair)) = &expected.result else { return };
        if self.session.stage_mouse_buttons(pair, &expected.selected) {
            self.close_op(w, cx);
            self.reconcile_list_focus();
        } else {
            self.open_op(Op::Error("Le profil ou le brouillon a changé. Aucun bouton copié.".into()), w, cx);
        }
    }

    pub(super) fn mouse_comparison_panel(&self, data: &Comparison, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let s = &self.session;
        if self.inventory_pending() {
            return col().child(text(
                "Actualisation en attente. Ferme cette fenêtre, puis rouvre la comparaison.",
                14.,
                t.sub,
            ));
        }
        if !self.comparison_current(&data.targets, data.snapshot.is_some()) {
            return col().child(text(STALE, 14., t.sub));
        }
        let p = s.native_profiles().unwrap();
        let [left, right] = &data.targets;
        let mut slots = segments(t);
        for slot in &p.slots {
            let n = slot.number;
            if data.snapshot.is_some() || n == left.profile || self.preset_target(n).is_none() {
                continue;
            }
            let on = n == right.profile;
            slots = slots.child(
                segment(
                    t,
                    on,
                    ("compare-slot", usize::from(n)),
                    format!("Comparer avec le profil {n}"),
                    cx,
                    move |s, w, cx| {
                        if !on {
                            s.compare_mouse(n, w, cx);
                        }
                    },
                )
                .px(px(12.))
                .child(bold(n.to_string(), 13., t.segment_ink(on))),
            );
        }
        let panel = col().gap(px(8.)).child(
            row()
                .gap(px(10.))
                .child(if let Some(stamp) = data.snapshot.clone() {
                    div()
                        .id("copy-title")
                        .test_support()
                        .aria_label(stamp.clone())
                        .min_w_0()
                        .flex_1()
                        .child(text(format!("Profil {} · {stamp}", left.profile), 13., t.sub).truncate())
                        .tooltip(move |w, cx| Tooltip::new(stamp.clone()).build(w, cx))
                        .into_any_element()
                } else {
                    row()
                        .gap(px(10.))
                        .child(text(format!("Profil {} comparé au profil", left.profile), 13., t.sub))
                        .child(slots)
                        .into_any_element()
                })
                .when(data.snapshot.is_none(), |d| d.child(gap()))
                .child(data.filters.differences(t, cx)),
        );
        let pair = match &data.result {
            None => return panel.child(text("Lecture des deux profils sur la souris…", 14., t.sub)),
            Some(Err(message)) => {
                return panel.child(text(
                    format!("{message} Ferme cette fenêtre, puis actualise la souris avec ⌘R."),
                    14.,
                    t.sub,
                ));
            }
            Some(Ok(pair)) => pair,
        };
        // The editor's preview may still be loading. Physical labels belong to
        // the model, not to the assignments in either of the compared slots.
        let names = s
            .unit()
            .reading
            .as_ref()
            .unwrap()
            .base
            .iter()
            .filter_map(|c| {
                let number = p.buttons.get(&c.id)?;
                let button = if s.unit().kind == Device::Naga {
                    Button { area: c.naga_position().0, name: c.naga_title() }
                } else {
                    Button { area: Area::All, name: c.name.clone() }
                };
                Some((*number, button))
            })
            .collect();
        let panel = panel.child(data.filters.categories(s.unit().kind == Device::Naga, t, cx));
        let copying = self.can_select_buttons();
        let expected = Rc::new(data.clone());
        let mut visible = Vec::new();
        let mut count = 0;
        let mut missing = 0;
        let mut hidden = data.selected.len();
        let mut header = row()
            .px(px(10.))
            .gap(px(10.))
            .child(bold(if data.snapshot.is_some() { "Affectation" } else { "En mémoire" }, 13., t.sub).w(px(208.)));
        for (index, target) in data.targets.iter().enumerate() {
            if index == 1 && data.snapshot.is_some() {
                header = header.child(bold("Copie locale", 14., t.text).flex_1().min_w_0());
                continue;
            }
            let n = target.profile;
            let name = &p.slots.iter().find(|slot| slot.number == n).unwrap().name;
            let label = if name == &format!("Profil {n}") { name.clone() } else { format!("{n} · {name}") };
            header = header.child(
                row()
                    .flex_1()
                    .min_w_0()
                    .gap(px(7.))
                    .child(bold(label, 14., t.text).min_w_0().truncate())
                    .when(n == target.active, |d| d.child(text("Actif", 12., t.green).flex_shrink_0())),
            );
        }
        let mut list = col()
            .id("mouse-compare-list")
            .overflow_y_scroll()
            .track_scroll(&self.dialog_scroll)
            .max_h(px(276.))
            .gap(px(3.));
        let mut group = "";
        for (i, r) in entries(pair, &names).into_iter().enumerate() {
            if !data.filters.includes(&r) {
                continue;
            }
            count += usize::from(r.different);
            missing += usize::from(r.incomplete);
            if group != r.group {
                group = r.group;
                list = list.child(if r.at.is_none() {
                    self.stage_heading(data, pair, cx)
                } else {
                    section(group, t).py(px(8.)).flex_shrink_0()
                });
            }
            let mut hint = format!("{} · {} · {} / {}", group, r.name, r.values[0], r.values[1]);
            let location = r.at.filter(|&at| {
                if !copying || !r.different {
                    return false;
                }
                if let Err(reason) = s.can_copy_mouse_button(pair, at) {
                    hint.push_str(&format!(" · {reason}"));
                    return false;
                }
                true
            });
            let checked = location.is_some_and(|at| data.selected.contains(&at));
            hidden -= usize::from(checked);
            let mut name = row().w(px(208.)).gap(px(8.));
            if let Some(at) = location {
                visible.push(at);
                name = name.child(
                    div()
                        .size(px(16.))
                        .flex_shrink_0()
                        .rounded(px(4.))
                        .border_1()
                        .border_color(rgb(if checked { t.text } else { t.dim }))
                        .when(checked, |d| d.bg(rgb(t.text)).child(icon("check", 14., t.bg))),
                );
            }
            let mut item = row()
                .id(("comparison-row", i))
                .test_support()
                .aria_label(hint.clone())
                .h(px(34.))
                .flex_shrink_0()
                .px(px(10.))
                .gap(px(10.))
                .rounded(px(7.))
                .when(r.different, |d| d.bg(rgb(t.raised)))
                .when_some(location, |d, at| {
                    let expected = expected.clone();
                    d.role(Role::CheckBox)
                        .aria_toggled(if checked { accesskit::Toggled::True } else { accesskit::Toggled::False })
                        .cursor_pointer()
                        .hover(move |d| d.bg(rgb(t.hover)))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.check_buttons(&expected, &[at], !checked);
                            cx.notify();
                        }))
                })
                .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                .child(name.child(text(r.name.clone(), 13., t.sub).min_w_0().truncate()));
            for value in &r.values {
                item = item.child(
                    bold(value.clone(), 13., if r.incomplete { t.dim } else { t.text }).flex_1().min_w_0().truncate(),
                );
            }
            list = list.child(item);
        }
        if group.is_empty() {
            let empty = if data.filters.all {
                "Aucune ligne pour ces filtres."
            } else if !data.filters.scoped() {
                "Aucune différence entre les affectations et les paliers lus."
            } else {
                "Aucune différence pour ces filtres."
            };
            list = list.child(text(empty, 14., t.sub).py(px(24.)).text_center());
        }
        let mut summary = match count {
            0 if data.filters.scoped() => "Aucune différence confirmée pour ces filtres".to_owned(),
            0 => "Aucune différence confirmée".to_owned(),
            1 => "1 différence".to_owned(),
            n => format!("{n} différences"),
        };
        if missing > 0 {
            summary.push_str(&format!(" · {missing} à vérifier"));
        }
        let actions = self.comparison_actions(&expected, &visible, summary, cx);
        let mut footer = row().h(px(34.)).gap(px(10.));
        let n = data.selected.len();
        if n > 0 {
            footer = footer.child(self.selection_count(&expected, hidden, cx));
        }
        footer = footer.child(gap());
        if n > 0 && copying && data.selected.iter().all(|&at| s.can_copy_mouse_button(pair, at).is_ok()) {
            let label = format!("Ajouter au brouillon ({n})");
            footer = footer.child(text(data.direction(), 13., t.sub)).child(
                button("stage-comparison", label.clone(), cx, move |s, w, cx| {
                    s.stage_comparison(&expected, w, cx);
                })
                .h(px(34.))
                .px(px(12.))
                .bg(rgb(t.text))
                .child(bold(label, 13., t.bg)),
            );
        } else {
            let hint = if !s.native {
                "Pour copier des boutons ou des paliers, ouvre l’éditeur de la souris."
            } else if n > 0 || !copying {
                "Vérifie le profil et son brouillon avant de copier."
            } else if !visible.is_empty() {
                if data.snapshot.is_some() {
                    "Coche les boutons à reprendre depuis la copie locale."
                } else {
                    "Coche les boutons à copier du profil de droite vers celui de gauche."
                }
            } else {
                "Comparaison des valeurs enregistrées · Brouillons exclus"
            };
            footer = footer.child(text(hint, 12., t.sub));
        }
        panel.child(line(t)).child(header).child(list).child(line(t)).child(actions).child(footer)
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, Area, BTreeMap, Button, ButtonActions, Saved, demo, entries};

    #[test]
    fn groups_physical_areas_and_flags_duplicate_records() {
        let button = |button| ButtonActions { button, normal: Action::Disabled, hypershift: Action::Disabled };
        let a = Saved { buttons: vec![button(4), button(4), button(106)], dpi: demo::presets(1) };
        let b = Saved { buttons: vec![button(106)], dpi: demo::presets(2) };
        let names = BTreeMap::from([
            (4, Button { area: Area::Plate(2), name: "Plate".into() }),
            (106, Button { area: Area::Top, name: "Top".into() }),
        ]);
        let rows = entries(&[a, b], &names);
        let mut standard = rows.iter().filter(|r| r.group == "Standard");
        assert_eq!(standard.next().unwrap().name, "Top");
        let plate = standard.next().unwrap();
        assert_eq!(plate.values, ["Ambigu", "Non lu"]);
        assert!(plate.incomplete && !plate.different);
    }

    #[test]
    fn compares_saved_axes_and_layers_by_id_without_equating_unknowns() {
        let button = |button| ButtonActions { button, normal: Action::Disabled, hypershift: Action::Hypershift };
        let a = Saved { buttons: vec![button(4), button(5), button(6)], dpi: demo::presets(1) };
        let mut b = Saved {
            buttons: vec![button(5), button(4)],
            dpi: demo::presets(2).edit(&[(400, 450), (800, 800)]).unwrap().after().clone(),
        };
        b.buttons[0].normal = Action::Unknown { kind: 0x11, data: vec![0] };
        b.buttons[1].hypershift = Action::ScrollMode;
        let rows = entries(&[a, b], &BTreeMap::new());
        assert_eq!(rows[0].values, ["Palier 3", "Palier 2"]);
        assert_eq!(rows[1].values, ["400", "400 × 450"]);
        assert_eq!(rows[3].values, ["1600", "Absent"]);
        assert_eq!(rows.iter().filter(|r| r.different).count(), 6);
        assert_eq!(rows.iter().filter(|r| r.incomplete).count(), 3);
        assert!(rows.iter().any(|r| r.group == "Hypershift" && r.name == "Bouton 0x04" && r.different));
    }
}
