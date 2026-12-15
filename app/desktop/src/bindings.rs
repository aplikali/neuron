//! Inspect the draft directly, including inputs with no current device or diagram.
use super::*;
use editor::Op;
use gpui_kit::component::input::Input;
use neuron_core::{DeviceId, InputId, LayerId, Signal};
use neuron_io::units;
use std::collections::BTreeSet;

#[derive(Clone, PartialEq, Eq)]
pub struct Entry {
    profile: String,
    layer: LayerId,
    device: DeviceId,
    input: InputId,
    layer_name: String,
    device_name: String,
    status: Option<&'static str>,
    source: String,
    action: String,
    search: String,
}

impl Entry {
    pub fn summary(&self, profile: &str, t: Palette) -> Div {
        let device = match self.status {
            Some(status) => format!("{} · {status}", self.device_name),
            None => self.device_name.clone(),
        };
        col()
            .gap(px(6.))
            .p(px(14.))
            .rounded(px(9.))
            .bg(rgb(t.bg))
            .child(text(format!("{profile}  /  {}", self.layer_name), 13., t.sub).truncate())
            .child(text(device, 13., t.sub).truncate())
            .child(bold(format!("{}  →  {}", self.source, self.action), 15., t.text))
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct List {
    entries: Vec<Entry>,
    pub cursor: usize,
}

fn input_name(id: &InputId, model: Option<&neuron_core::DeviceModel>) -> String {
    if let Ok(signal) = id.0.parse::<Signal>()
        && InputId::from(signal) == *id
    {
        return match signal {
            Signal::Wheel(_) => format!("Molette {}", live::signal_name(signal)),
            Signal::Stick(_) | Signal::StickDiagonal(_) => format!("Stick {}", live::signal_name(signal)),
            Signal::Button(n) => format!("Bouton {n}"),
            _ => live::signal_name(signal),
        };
    }
    // Preserve the distinction between an old physical ID and a signal on the same button.
    model.and_then(|m| m.input(id)).map_or_else(|| id.0.clone(), model::control_name)
}

impl List {
    fn new(s: &Session, live: &live::Live) -> Self {
        let models = neuron_devices::models::builtin();
        let serials: BTreeSet<_> = s
            .neuron_layers()
            .iter()
            .flat_map(|layer| layer.devices.keys())
            .filter_map(|id| id.0.strip_prefix("razer:"))
            .collect();
        let mut entries = vec![];
        for layer in s.neuron_layers() {
            for (device, bindings) in &layer.devices {
                let unit = s.units.iter().find(|u| u.id == *device);
                let connection = live.known.connection_of(&device.0).unwrap_or_else(|| units::connection(&device.0));
                let model = models.iter().find(|(id, _)| id.0 == connection).map(|(_, m)| m);
                let kind = unit.map_or_else(|| Device::from_connection(connection), |u| u.kind);
                let name = match kind {
                    Device::Other => "Appareil",
                    _ => kind.name(),
                };
                let device_name = if let Some(unit) = unit {
                    unit.name.clone()
                } else if let Some(given) = s.device_names.get(&device.0) {
                    given.clone()
                } else if let Some(serial) = device.0.strip_prefix("razer:") {
                    let others: Vec<_> = serials.iter().copied().filter(|&other| other != serial).collect();
                    let end = neuron_runtime::serial_end(serial, &others);
                    if end == serial {
                        // A short ID or a collision up to the first character would reveal the entire serial.
                        let number = serials.range(..serial).count() + 1;
                        format!("{name} · n° {number}")
                    } else {
                        format!("{name} · {end}")
                    }
                } else if let Some((_, Some(port))) = units::split_address(&device.0) {
                    format!("{name} · {port:08X}")
                } else if kind == Device::Other {
                    format!("{name} · {}", device.0)
                } else {
                    name.to_owned()
                };
                let legacy = units::split_address(&device.0).is_some()
                    && (live.known.on(connection, None).is_some()
                        || s.units.iter().any(|u| {
                            u.id.0.starts_with("razer:")
                                && u.reading.as_ref().is_some_and(|r| units::connection(&r.address) == connection)
                        }));
                let status = match unit.and_then(|u| u.reading.as_ref()) {
                    Some(r) if r.status == live::State::Ready => None,
                    _ if legacy => Some("Ancien identifiant"),
                    Some(r) => Some(r.status.label()),
                    None => Some("Déconnecté"),
                };
                for (id, binding) in bindings {
                    let source = input_name(id, model);
                    let action = s.action_label(binding);
                    let search = navigation::searchable(&format!(
                        "{} {device_name} {name} {} {source} {id} {action}",
                        layer.name,
                        status.unwrap_or_default()
                    ));
                    entries.push(Entry {
                        profile: live.docs.id(s.profile).to_owned(),
                        layer: layer.id.clone(),
                        device: device.clone(),
                        input: id.clone(),
                        layer_name: layer.name.clone(),
                        device_name: device_name.clone(),
                        status,
                        source,
                        action,
                        search,
                    });
                }
            }
        }
        Self { entries, cursor: 0 }
    }

    fn results(&self, query: &str) -> Vec<usize> {
        let query = navigation::searchable(query);
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, e)| query.split_whitespace().all(|word| e.search.contains(word)))
            .map(|(i, _)| i)
            .collect()
    }
}

impl Studio {
    pub(super) fn open_bindings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(live) = &self.live else { return };
        let list = List::new(&self.session, live);
        self.dialog_scroll = ScrollHandle::new();
        self.open_op(Op::Bindings(list), w, cx);
        self.filter.update(cx, |f, cx| {
            f.set_value("", w, cx);
            f.focus(w, cx);
        });
    }

    pub(super) fn binding_key(&mut self, key: &str, held: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Op::Bindings(list)) = &mut self.modal else { return };
        let results = list.results(&self.filter.read(cx).value());
        let n = results.len();
        if n == 0 {
            return;
        }
        if key == "enter" {
            if !held && let Some(&i) = results.get(list.cursor) {
                self.ask_remove_binding(i, w, cx);
            }
        } else {
            list.cursor = (list.cursor + if key == "up" { n - 1 } else { 1 }) % n;
            self.dialog_scroll.scroll_to_item(list.cursor);
            cx.notify();
        }
    }

    fn ask_remove_binding(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Op::Bindings(list)) = &self.modal else { return };
        let entry = list.entries[index].clone();
        self.open_op(Op::RemoveBinding(Box::new(entry)), w, cx);
    }

    pub(super) fn remove_binding(&mut self, entry: &Entry, cx: &mut Context<Self>) {
        let Some(live) = &mut self.live else { return };
        let s = &mut self.session;
        if s.native || live.docs.id(s.profile) != entry.profile {
            return;
        }
        let Some(index) = s.profile().layer_index(&entry.layer) else { return };
        // Remove exactly the stored key. Resolving a signal could remove a shadowed alias too.
        live.docs.change(s, |s| {
            let devices = &mut s.profiles[s.profile].layers[index].devices;
            if let Some(bindings) = devices.get_mut(&entry.device) {
                bindings.remove(&entry.input);
                if bindings.is_empty() {
                    devices.remove(&entry.device);
                }
            }
        });
        self.reconcile_list_focus();
        cx.notify();
    }

    pub(super) fn bindings_panel(&self, list: &List, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let results = list.results(&self.filter.read(cx).value());
        let mut rows =
            col().id("binding-list").track_scroll(&self.dialog_scroll).overflow_y_scroll().max_h(px(326.)).gap(px(3.));
        if results.is_empty() {
            let message = if list.entries.is_empty() {
                "Aucune affectation dans ce profil"
            } else {
                "Aucune affectation trouvée"
            };
            rows = rows.child(text(message, 14., t.dim).py(px(26.)).text_center());
        }
        for (pos, i) in results.into_iter().enumerate() {
            let e = &list.entries[i];
            let on = list.cursor == pos;
            let name = format!("Retirer {} · {} · {} · {}", e.device_name, e.layer_name, e.source, e.action);
            rows = rows.child(
                button(("profile-binding", i), name, cx, move |s, w, cx| s.ask_remove_binding(i, w, cx))
                    .aria_selected(on)
                    .px(px(12.))
                    .h(px(56.))
                    .gap(px(12.))
                    .when(on, |d| d.bg(rgb(t.tint)))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .child(
                        col().w(px(182.)).gap(px(2.)).child(bold(e.device_name.clone(), 13., t.text).truncate()).child(
                            text(
                                match e.status {
                                    Some(status) => format!("{} · {status}", e.layer_name),
                                    None => e.layer_name.clone(),
                                },
                                12.,
                                t.sub,
                            )
                            .truncate(),
                        ),
                    )
                    .child(bold(e.source.clone(), 13., t.text).w(px(115.)).truncate())
                    .child(icon("arrow-right", 14., t.dim))
                    .child(text(e.action.clone(), 13., t.sub).flex_1().truncate())
                    .child(icon("trash", 15., if on { t.accent } else { t.dim })),
            );
        }
        col()
            .gap(px(12.))
            .child(text(self.session.profile().name.clone(), 13., t.sub).truncate())
            .child(Input::new(&self.filter).aria_label("Rechercher une affectation"))
            .child(rows)
            .child(line(t))
            .child(text("Sélectionne une affectation pour la retirer du brouillon.", 12., t.sub))
    }
}
