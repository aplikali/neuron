//! Device inventories and background refreshes.
use super::*;
use model::{Control, Unit, key_label};
use neuron_core::{DeviceId, Signal};
use neuron_devices::razer::mapping::Action;
use neuron_io::scan::KeyboardTransport;
use neuron_runtime::{DeviceStatus, Inventory, Reader, changes::HostStatus};
use std::collections::BTreeMap;
use std::time::Duration;

#[derive(PartialEq, Eq)]
pub enum State {
    Ready,
    Sleeping,
    Denied,
    Unavailable,
    Disconnected,
}
impl State {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Ready => "Connecté",
            Self::Denied => "Accès refusé",
            Self::Sleeping => "En veille",
            Self::Unavailable => "Lecture incomplète",
            Self::Disconnected => "Déconnecté",
        }
    }
}

#[derive(Clone, Copy)]
struct MousePreview {
    profile: Option<u8>,
    layer: usize,
}

pub struct Reading {
    pub urls: api_urls::Catalog,
    pub stats: Vec<String>,
    pub connection: &'static str,
    pub status: State,
    pub address: String,
    pub issue: Option<String>,
    pub model: String,
    pub french_keyboard: bool,
    pub via_usb: bool,
    pub via: standard_keyboard::via::Preview,
    pub razer: Option<razer::Profiles>,
    deferred_mouse_preview: Option<MousePreview>,
    pub supports_stick_edit: bool,
    pub keymaps: Option<neuron_devices::razer::tartarus::Keymaps>,
    pub active: Option<u8>,
    pub codes: Vec<Vec<u16>>,
    pub mouse: bool,
    pub serial_confirmed: bool,
    pub bluetooth: bool,
    pub polling_hz: Option<u16>,
    pub mouse_settings: neuron_devices::razer::mouse::Settings,
    pub can_edit_mouse: bool,
    pub naga_plate_buttons: Option<u8>,
    pub dpi: Option<u16>,
    pub live_dpi_y: Option<u16>,
    pub stages: Vec<u16>,
    pub live_stage_y: Vec<u16>,
    pub can_select_dpi_stage: bool,
    pub stage: Option<u8>,
    pub layers: Vec<(String, Vec<Control>)>,
    pub base: Vec<Control>,
}

impl Reading {
    fn restore_razer(&mut self, old: Self, layer: usize, kind: Device) -> usize {
        let same = self.address == old.address;
        let preview = old.deferred_mouse_preview.unwrap_or_else(|| MousePreview {
            profile: old.razer.as_ref().and_then(razer::Profiles::explicit_profile),
            layer,
        });
        if let Some(profiles) = &mut self.razer {
            profiles.restore_selection(preview.profile);
            if same
                && old.status == State::Ready
                && self.keymaps.as_ref().map(|m| m.active) == old.keymaps.as_ref().map(|m| m.active)
                && let Some(previous) = old.razer
            {
                profiles.restore_inactive(previous, self.naga_plate_buttons == old.naga_plate_buttons);
            }
        } else if same && self.status == State::Sleeping && old.razer.is_some() {
            // A sleeping receiver cannot list its slots. Keep the last reading until it wakes.
            self.razer = old.razer;
        } else if kind.is_mouse() {
            // The connection can identify a mouse even when DPI and slot reads fail.
            // Remember only navigation, never mappings or outstanding reads.
            self.deferred_mouse_preview = Some(preview);
        }
        preview.layer
    }
}

pub(super) fn signal_name(signal: Signal) -> String {
    match signal {
        Signal::Key(key) => key_label(key),
        Signal::Button(n) => model::button_name(n),
        Signal::StickClick => "Clic · XInput".into(),
        Signal::StickDiagonal(diagonal) => {
            use neuron_core::Diagonal::*;
            match diagonal {
                UpLeft => "↖",
                UpRight => "↗",
                DownLeft => "↙",
                DownRight => "↘",
            }
            .into()
        }
        Signal::Stick(axis) | Signal::Wheel(axis) => match axis {
            neuron_core::Cardinal::Up => "↑",
            neuron_core::Cardinal::Down => "↓",
            neuron_core::Cardinal::Left => "←",
            neuron_core::Cardinal::Right => "→",
        }
        .into(),
    }
}

pub(super) fn action_name(action: &Action) -> String {
    match action {
        Action::Disabled => "Désactivé".into(),
        Action::Key { .. } => action.signals().into_iter().map(signal_name).collect::<Vec<_>>().join(" "),
        Action::MouseButton { button } => model::button_name(*button),
        Action::Dpi { step: 1 } => "DPI +".into(),
        Action::Dpi { step: 2 } => "DPI −".into(),
        Action::Dpi { .. } => "Cycle DPI".into(),
        Action::DpiClutch { x, y } if x != y => format!("{x} × {y} DPI"),
        Action::DpiClutch { x, .. } => format!("{x} DPI"),
        Action::Profile { step: 3 } => "Profil précédent".into(),
        Action::Profile { .. } => "Profil suivant".into(),
        Action::Hypershift => "Hypershift".into(),
        Action::ScrollMode => "Mode de la molette".into(),
        Action::SideScroll { direction: 0x68, .. } => "Défilement continu à gauche".into(),
        Action::SideScroll { direction: 0x69, .. } => "Défilement continu à droite".into(),
        Action::SideScroll { .. } => "Défilement continu".into(),
        Action::Unknown { .. } => "Non reconnu".into(),
        Action::Media { media } => model::media_label(*media).into(),
    }
}

/// Positional names, like the event tap. Caps Lock uses a separate system
/// remap. Exclude Fn and media. External keyboards can also have a keypad and F13–20.
fn standard_controls(kind: Device) -> Vec<Control> {
    (0x04..=0xe7)
        .filter(|&usage| {
            kind == Device::ExternalKeyboard || matches!(usage, 0x04..=0x45 | 0x4f..=0x52 | 0x64 | 0xe0..=0xe7)
        })
        .filter_map(|usage| {
            let key = Key(usage);
            let signal = Signal::Key(key);
            if !neuron_runtime::observable(&signal) {
                return None;
            }
            let native = key_label(key);
            let digit;
            let name = match key.name()? {
                "caps_lock" => "Verr. maj.",
                "left_shift" => "Maj gauche",
                "right_shift" => "Maj droite",
                "left_alt" => "Option gauche",
                "right_alt" => "Option droite",
                "left_gui" => "Commande gauche",
                "right_gui" => "Commande droite",
                "left_control" => "Contrôle gauche",
                "right_control" => "Contrôle droit",
                "escape" => "Échap",
                "tab" => "Tabulation",
                "enter" => "Entrée",
                "backspace" => "Effacer",
                "up" => "Flèche haut",
                "down" => "Flèche bas",
                "left" => "Flèche gauche",
                "right" => "Flèche droite",
                "intl_backslash" => "Section ISO",
                "insert" => "Insertion",
                "home" => "Début",
                "end" => "Fin",
                "page_up" => "Page précédente",
                "page_down" => "Page suivante",
                "delete" => "Supprimer",
                "num_lock" => "Verr. num.",
                "num_enter" => "Pavé · Entrée",
                "num_slash" => "Pavé · /",
                "num_asterisk" => "Pavé · *",
                "num_minus" => "Pavé · −",
                "num_plus" => "Pavé · +",
                "num_period" => "Pavé · .",
                "num_equal" => "Pavé · =",
                name if name.starts_with("num_") => {
                    digit = format!("Pavé · {}", &name[4..]);
                    &digit
                }
                _ => &native,
            }
            .to_owned();
            Some(Control { id: signal.into(), name, signal: Some(signal), native, position: usage.into() })
        })
        .collect()
}

fn defy_controls(keys: &[Option<Signal>]) -> Vec<Control> {
    use neuron_devices::defy::{KEYS_PER_LAYER, is_key};
    (0..KEYS_PER_LAYER)
        .filter(|&p| is_key(p))
        .map(|position| {
            let signal = keys.get(position).copied().flatten();
            let name = signal.map(signal_name).unwrap_or_else(|| if keys.is_empty() { "?".into() } else { "·".into() });
            let id = signal.map(Into::into).unwrap_or_else(|| format!("position-{position}").as_str().into());
            Control { position, id, name: name.clone(), native: name, signal }
        })
        .collect()
}

fn razer_controls(device: &DeviceStatus, model: &neuron_core::DeviceModel) -> Vec<Control> {
    let onboard = device.onboard.as_ref();
    let effective = onboard.map(|o| model.as_set(&o.sends()));
    model
        .inputs
        .iter()
        .enumerate()
        .map(|(i, input)| {
            let action = onboard.and_then(|o| {
                let item = o.buttons.iter().find(|b| Some(b.button) == input.button);
                item.map(|b| &b.normal).or_else(|| o.items.iter().find(|i| i.input == input.id)?.action.as_ref())
            });
            // Only fixed inputs (Tartarus Pro and stick axes) can use their model
            // signal without reading an assignment from the active slot.
            let signal = if input.button.is_none() {
                input.signal
            } else {
                action.and_then(|_| effective.as_ref()?.input(&input.id)?.signal)
            };
            Control {
                position: input.button.map_or(i + 1, usize::from),
                id: input.id.clone(),
                name: match (Device::from_connection(&device.connection), input.id.0.as_str()) {
                    (Device::Naga, "forward") => "Sensibilité +".into(),
                    (Device::Naga, "back") => "Sensibilité −".into(),
                    (Device::Naga, "dpi") => "Bouton central".into(),
                    _ => model::control_name(input),
                },
                signal,
                native: action.map(action_name).or_else(|| signal.map(signal_name)).unwrap_or_else(|| "Non lu".into()),
            }
        })
        .collect()
}

pub(super) fn read_unit(
    device: DeviceStatus,
    names: Option<&BTreeMap<u8, String>>,
    known: &neuron_io::units::Units,
) -> Unit {
    let identified = !device.id.contains('@') && (!device.id.starts_with("razer:") || known.confirmed(&device));
    let kind = match Device::from_connection(&device.connection) {
        Device::Other if device.kind == Some(neuron_runtime::DeviceKind::StandardKeyboard) => Device::ExternalKeyboard,
        kind => kind,
    };
    let connection = match device.connection.as_str() {
        neuron_io::units::BUILT_IN_KEYBOARD => "Interne",
        _ if kind == Device::ExternalKeyboard => match device.keyboard_transport {
            Some(KeyboardTransport::Usb) => "USB",
            Some(KeyboardTransport::Bluetooth) => "Bluetooth",
            Some(KeyboardTransport::Both) => "USB et Bluetooth",
            None => "Externe",
        },
        _ if device.bluetooth => "Bluetooth",
        "1532:00ab" | "1532:00e8" => "HyperSpeed",
        _ => "USB",
    };
    let status = if device.asleep {
        State::Sleeping
    } else if device.error.as_deref().is_some_and(|e| e.contains("0xE00002E2")) {
        // IOHIDDeviceOpen returned kIOReturnNotPermitted.
        State::Denied
    } else if device.error.is_some() {
        State::Unavailable
    } else {
        State::Ready
    };
    let mut stats = vec![connection.to_string()];
    if status != State::Ready {
        stats.push(status.label().to_string());
    }
    let naga_plate_buttons = if kind == Device::Naga && status == State::Ready {
        stats.push(match device.naga_plate_buttons {
            Some(0) => "Aucune plaque".into(),
            Some(n) => format!("Plaque {n} boutons"),
            None => "Plaque non identifiée".into(),
        });
        device.naga_plate_buttons
    } else {
        None
    };
    if let Some(b) = device.battery {
        stats.push(format!("{b} %"));
    }
    if let Some(b) = device.battery_left {
        stats.push(format!("G {b} %"));
    }
    if let Some(b) = device.battery_right {
        stats.push(format!("D {b} %"));
    }
    if let Some(hz) = device.polling_hz {
        stats.push(format!("{hz} Hz"));
    }
    let layer_name = |n: u8| {
        names
            .and_then(|m| m.get(&n))
            .cloned()
            .unwrap_or_else(|| if kind == Device::Keyboard { format!("Couche {n}") } else { format!("Profil {n}") })
    };
    let mut razer = None;
    let mut layers = vec![];
    let base = if kind.standard_keyboard() {
        standard_controls(kind)
    } else if kind == Device::Keyboard {
        for (i, keys) in device.layer_keys.iter().enumerate() {
            layers.push((layer_name(i as u8 + 1), defy_controls(keys)));
        }
        defy_controls(&device.keys)
    } else {
        let model = neuron_devices::models::builtin().into_iter().find(|(id, _)| id.0 == device.connection);
        if let Some((_, model)) = model {
            let base = razer_controls(&device, &model);
            if let Some(o) = &device.onboard {
                razer = razer::Profiles::new(o, model, &base, layer_name);
            }
            base
        } else {
            Vec::new()
        }
    };
    let native_layer = device.active_layer.filter(|&n| n < layers.len()).unwrap_or(0);
    let last_key = if kind.standard_keyboard() {
        0
    } else {
        base.iter().position(|c| matches!(c.id.0.as_str(), "back" | "key:w")).unwrap_or(0)
    };
    let reading = Reading {
        urls: api_urls::Catalog::new(&device, names),
        can_select_dpi_stage: device.can_select_dpi_stage(),
        can_edit_mouse: device.can_edit_mouse(),
        serial_confirmed: neuron_io::units::read_by_serial(&device),
        supports_stick_edit: neuron_runtime::HardwareCommand::supports_stick_edit(&device),
        stats,
        connection,
        status,
        address: device.address(),
        issue: device.error,
        model: device.name,
        french_keyboard: device.french_keyboard,
        via: standard_keyboard::via::Preview::new(device.via_connection),
        via_usb: device.keyboard_transport == Some(KeyboardTransport::Usb) && device.id == neuron_devices::via::AIR75,
        razer,
        deferred_mouse_preview: None,
        keymaps: device.keymaps,
        active: device.onboard.as_ref().map(|o| o.active).or_else(|| device.active_layer.map(|i| i as u8 + 1)),
        codes: device.layer_codes,
        mouse: device.kind == Some(neuron_runtime::DeviceKind::Mouse),
        bluetooth: device.bluetooth,
        polling_hz: device.polling_hz,
        mouse_settings: device.mouse_settings,
        naga_plate_buttons,
        dpi: device.dpi,
        live_dpi_y: device.live_dpi_y,
        stages: device.dpi_stages,
        live_stage_y: device.live_stage_y,
        stage: device.dpi_stage,
        layers,
        base,
    };
    Unit {
        kind,
        id: DeviceId(device.id),
        identified,
        switching: Default::default(),
        stick_tuning: Default::default(),
        shared_switching: false,
        name: reading.model.clone(),
        native_layer,
        last_key,
        reading: Some(reading),
    }
}

impl Session {
    // Include disconnected units still visible in the rail. Never edit or save
    // a serial suffix added solely to distinguish otherwise identical titles.
    fn update_device_titles(&mut self) {
        let titles = neuron_runtime::distinct_device_titles(self.units.iter().map(|u| {
            let model = u.reading.as_ref().map_or(u.name.as_str(), |r| r.model.as_str());
            let name = self
                .device_names
                .get(&u.id.0)
                .map_or_else(|| model.trim_start_matches("Razer ").trim_start_matches("Dygma "), String::as_str);
            (u.id.0.as_str(), name)
        }));
        for (u, title) in self.units.iter_mut().zip(titles) {
            u.name = match neuron_io::units::split_address(&u.id.0) {
                Some((_, Some(port))) => format!("{title} · {port:08X}"),
                _ => title,
            };
        }
    }

    fn apply_preference(&mut self, preference: Preference) {
        let (id, name) = match preference {
            Preference::Stick(draft) => {
                if let Some(unit) = self.units.iter_mut().find(|u| u.id == draft.id)
                    && unit.reading.as_ref().and_then(|r| r.active) == Some(draft.slot)
                {
                    unit.stick_tuning = draft.tuning;
                }
                return;
            }
            Preference::Switching(draft) => {
                if let Some(unit) = self.units.iter_mut().find(|u| u.id == draft.id) {
                    unit.switching = draft.rule;
                }
                return;
            }
            Preference::Name(id, name) => (id, name),
        };
        if name.is_empty() {
            self.device_names.remove(&id.0);
        } else {
            self.device_names.insert(id.0, name);
        }
        self.update_device_titles();
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum InventoryRead {
    Cached,
    Scan,
}

pub struct Live {
    pub(super) reader: Option<Reader>,
    pub(super) preview_token: u64,
    loaded: bool,
    pub(super) busy: bool,
    pub(super) next_read: Option<InventoryRead>,
    #[cfg(test)]
    pub(super) test_scans: usize,
    pub docs: documents::Documents,
    pub known: neuron_io::units::Units,
    pub host: HostStatus,
    #[cfg(test)]
    pub test_command: Option<neuron_runtime::HardwareCommand>,
    pub pending: Option<&'static str>,
    errors: Vec<String>,
}

impl Live {
    fn new() -> Self {
        Self {
            #[cfg(test)]
            test_command: None,
            pending: None,
            reader: None,
            preview_token: 0,
            loaded: false,
            busy: false,
            next_read: None,
            #[cfg(test)]
            test_scans: 0,
            docs: Default::default(),
            known: Default::default(),
            host: HostStatus::Unknown,
            errors: vec![],
        }
    }

    pub(super) fn update(&mut self, s: &mut Session, mut inventory: Inventory) {
        self.docs.merge(s, &mut inventory);
        self.errors = inventory.errors;
        let mut old_id = s.units.get(s.slot).map(|u| u.id.clone());
        if let Some(unit) = s.units.get_mut(s.slot) {
            unit.last_key = s.selected;
        }
        let mut units: Vec<_> = inventory
            .devices
            .into_iter()
            .map(|d| {
                let names = inventory.layer_names.get(&d.id);
                let switching = inventory.switching.get(&d.id).copied().unwrap_or_default();
                // Inventory already migrates connection rules with just one known owner.
                let shared_switching = d.id != d.connection
                    && inventory.switching.contains_key(&d.connection)
                    && inventory.units.iter().any(|m| m.connection == d.connection && m.unit != d.id);
                let mut unit = Unit { switching, shared_switching, ..read_unit(d, names, &inventory.units) };
                if unit.identified
                    && let Some(slot) = unit.reading.as_ref().and_then(|r| r.active)
                    && let Some(tuning) = inventory.stick_tuning.get(&unit.id.0).and_then(|slots| slots.get(&slot))
                {
                    unit.stick_tuning = *tuning;
                }
                unit
            })
            .collect();
        self.known = inventory.units;
        for old in s.units.drain(..) {
            // An unrecognized receiver acquires a serial once the mouse wakes up.
            if let Some(new) = units.iter_mut().find(|u| {
                u.id == old.id || u.reading.as_ref().is_some_and(|r| old.id.0.contains('@') && r.address == old.id.0)
            }) {
                if old_id.as_ref() == Some(&old.id) {
                    old_id = Some(new.id.clone());
                }
                let read = new.reading.as_mut().unwrap();
                if let Some(previous) = &old.reading
                    && read.status == State::Ready
                    && read.via_usb
                    && previous.via_usb
                    && previous.status == State::Ready
                    && read.via.connection == previous.via.connection
                {
                    read.via = previous.via.clone();
                }
                let layer = if let Some(previous) = old.reading
                    && old.id == new.id
                {
                    read.restore_razer(previous, old.native_layer, new.kind)
                } else {
                    old.native_layer
                };
                new.last_key = old.last_key.min(read.base.len().saturating_sub(1));
                if layer < read.layers().len() {
                    new.native_layer = layer;
                }
            } else if let Some(mut reading) = old.reading {
                // Keep the last reading clearly marked until this unit returns.
                reading.via = standard_keyboard::via::Preview::default();
                reading.status = State::Disconnected;
                reading.naga_plate_buttons = None;
                reading.urls = Default::default();
                reading.mouse_settings.clear();
                reading.can_edit_mouse = false;
                reading.issue = None;
                reading.stats = vec!["Déconnecté".into(), "Dernière lecture".into()];
                units.push(Unit { reading: Some(reading), ..old });
            }
        }
        s.slot = units
            .iter()
            .position(|u| Some(&u.id) == old_id.as_ref())
            .or_else(|| {
                units.iter().position(|u| {
                    u.kind != Device::Other && u.reading.as_ref().is_some_and(|r| r.status == State::Ready)
                })
            })
            .or_else(|| units.iter().position(|u| u.kind != Device::Other))
            .unwrap_or(0);
        s.units = units;
        // A wheel change may have overtaken the background inventory.
        if let Some(reader) = &self.reader {
            s.sync_wheels(|id, address| reader.engine.cached_wheel(id, address));
        }
        s.device_names = inventory.device_names;
        s.update_device_titles();
        s.selected = s.units.get(s.slot).map_or(0, |u| u.last_key);
        // The workspace is a navigation choice. A sleeping receiver must not
        // change it or route the next edit to a Neuron profile.
        if s.units.get(s.slot).is_some_and(|u| u.kind.neuron_only()) {
            s.native = false;
        } else if !self.loaded && s.profiles.is_empty() && !s.units.is_empty() {
            s.native = true;
        }
        self.loaded = true;
    }
}

impl Session {
    /// Preserve the preview and drafts. Rebuilding the inventory would reload
    /// both button layers of an inactive slot on each wheel switch.
    pub(super) fn sync_wheels(&mut self, cached: impl Fn(&str, &str) -> Option<u16>) {
        use neuron_devices::razer::mouse::Setting::Wheel;
        for unit in &mut self.units {
            let Some(r) = unit.reading.as_mut().filter(|r| r.can_edit_mouse && r.status == State::Ready) else {
                continue;
            };
            let value = cached(&unit.id.0, &r.address);
            r.urls.sync_wheel(value);
            if let Some(value) = value {
                r.mouse_settings.insert(Wheel, value);
            } else {
                r.mouse_settings.remove(&Wheel);
            }
        }
    }
}

pub(super) enum Preference {
    Name(DeviceId, String),
    Stick(stick::Draft),
    Switching(switching::Draft),
}

impl Preference {
    fn id(&self) -> &DeviceId {
        match self {
            Self::Name(id, _) => id,
            Self::Stick(draft) => &draft.id,
            Self::Switching(draft) => &draft.id,
        }
    }

    fn failed(self, error: String) -> editor::Op {
        match self {
            Self::Stick(mut draft) => {
                draft.error = Some(error);
                editor::Op::Stick(draft)
            }
            Self::Switching(mut draft) => {
                draft.error = Some(error);
                editor::Op::Automatic(draft)
            }
            Self::Name(..) => editor::Op::Error(error),
        }
    }
}

impl Studio {
    pub(super) fn save_preference(&mut self, preference: Preference, cx: &mut Context<Self>) {
        if self.page != Page::Configure
            || self.is_saving()
            || self.session.units.get(self.session.slot).is_none_or(|u| !u.identified || &u.id != preference.id())
        {
            return;
        }
        let Some(live) = &mut self.live else {
            self.session.apply_preference(preference);
            return;
        };
        let Some(reader) = live.reader.clone() else {
            self.modal = Some(preference.failed("Le moteur est indisponible.".into()));
            return;
        };
        // Discard any older inventory still in flight. No hardware scan is needed.
        live.docs.epoch += 1;
        live.pending = Some("Enregistrement des réglages…");
        let task = cx.background_spawn(async move {
            let routing = &reader.engine.routing;
            let result = match &preference {
                Preference::Name(id, name) => routing.set_device_name(&id.0, name),
                Preference::Stick(draft) => {
                    routing.set_stick_tuning(&draft.id.0, draft.slot, draft.original, draft.tuning)
                }
                Preference::Switching(draft) => routing.set_device_switching(&draft.id.0, draft.rule),
            };
            (preference, result)
        });
        cx.spawn(async move |view, cx| {
            let (preference, result) = task.await;
            let _ = view.update(cx, |studio, cx| {
                let Some(live) = &mut studio.live else { return };
                live.pending = None;
                match result {
                    Ok(()) => {
                        studio.session.apply_preference(preference);
                        if let Some(tx) = &studio.menu {
                            let _ = tx.try_send(background::Event::Inventory);
                        }
                        studio.inventory_changed(cx);
                    }
                    Err(error) => studio.modal = Some(preference.failed(error)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    // Keep only the request, never a snapshot that could become stale while a picker is open.
    pub(super) fn inventory_changed(&mut self, cx: &mut Context<Self>) {
        if let Some(live) = &mut self.live
            && live.next_read.is_none()
        {
            live.next_read = Some(InventoryRead::Cached);
            cx.notify();
        }
    }

    pub(super) fn inventory_pending(&self) -> bool {
        self.live.as_ref().is_some_and(|live| live.busy || live.next_read.is_some())
    }

    pub(super) fn inventory_blocked(&self) -> bool {
        self.page == Page::Test
            || self.popup.is_some()
            || self.modal.is_some()
            || self.switcher.is_some()
            || self.shortcuts.is_some()
            || self.picker.is_some()
            || self.is_saving()
    }

    pub(super) fn prepare_live(&mut self) {
        self.live = Some(Live::new());
        self.session.connected = true;
        self.session.native = false;
        self.session.slot = 0;
        self.session.layer = 0;
        self.session.units.clear();
        self.session.device_names.clear();
        self.session.profiles.clear();
        self.session.saved_profiles.clear();
        self.session.profile = 0;
        self.session.selected = 0;
    }

    pub fn start_live(&mut self, reader: Reader, w: &mut Window, cx: &mut Context<Self>) {
        self.prepare_live();
        self.live.as_mut().unwrap().reader = Some(reader);
        // Closing the last overlay or finishing a save notifies the view, even when hidden.
        cx.observe_self(|studio, cx| {
            if let Some(read) = studio.live.as_ref().and_then(|l| l.next_read) {
                studio.read_inventory(read, cx);
            }
        })
        .detach();
        cx.observe_window_activation(w, |this, w, cx| {
            if w.is_window_active() {
                this.read_inventory(InventoryRead::Scan, cx);
            }
        })
        .detach();
        self.read_inventory(InventoryRead::Scan, cx);
        cx.spawn_in(w, async move |view, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(20)).await;
                if view
                    .update_in(cx, |studio, w, cx| {
                        if w.is_window_active() && studio.switcher.is_none() {
                            studio.read_inventory(InventoryRead::Scan, cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn refresh(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let position = self.via_comparison_position();
        if let Some(p) = self.via_preview_mut() {
            p.refresh(position);
            if position.is_some() || self.key_focus == ControlFocus::SharedViaSignal {
                self.key_focus = ControlFocus::None;
                if self.popup.is_some() {
                    self.close_inspector(w, cx);
                }
            }
        }
        // Explicit refreshes take precedence over a queued cache read. Automatic
        // scans above remain best-effort so a busy editor never builds a backlog.
        if let Some(live) = &mut self.live {
            live.next_read = Some(InventoryRead::Scan);
            cx.notify();
        }
    }

    fn read_inventory(&mut self, read: InventoryRead, cx: &mut Context<Self>) {
        if self.inventory_blocked() {
            return;
        }
        let Some(live) = &mut self.live else { return };
        if live.busy {
            return;
        }
        let Some(reader) = live.reader.clone() else { return };
        live.next_read = None;
        let scan = read == InventoryRead::Scan;
        #[cfg(test)]
        if scan {
            live.test_scans += 1;
            return;
        }
        if scan && !neuron_io::input::input_monitoring_granted() {
            live.errors = vec!["Autorise Neuron dans Surveillance de l’entrée, puis relance l’app.".into()];
            live.loaded = true;
            cx.notify();
            return;
        }
        live.busy = true;
        let epoch = live.docs.epoch;
        let task = cx.background_spawn(async move {
            let start = std::time::Instant::now();
            let inventory = if scan { reader.refresh() } else { reader.cached() };
            if scan && std::env::args_os().any(|arg| arg == "--diagnostics") {
                eprintln!(
                    "Scan in {:.2?}: {} devices, {} profiles, {} file errors",
                    start.elapsed(),
                    inventory.devices.len(),
                    inventory.profiles.len(),
                    inventory.errors.len()
                );
                for device in &inventory.devices {
                    eprintln!(
                        "{}: asleep={}, error={}, buttons={}, layers={}, onboard={:?}",
                        device.connection,
                        device.asleep,
                        device.error.as_deref().unwrap_or("none"),
                        device.onboard.as_ref().map_or(0, |o| o.buttons.len()),
                        device.layer_keys.len(),
                        device.onboard.as_ref().map(|o| (&o.profiles, o.active))
                    );
                }
            }
            (reader.profile_store(), inventory)
        });
        cx.spawn(async move |view, cx| {
            let (store, inventory) = task.await;
            let _ = view.update(cx, |studio, cx| {
                studio.finish_inventory(epoch, store, inventory, cx);
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn finish_inventory(
        &mut self,
        epoch: u64,
        store: neuron_runtime::ProfileStore,
        inventory: Inventory,
        cx: &mut Context<Self>,
    ) {
        let blocked = self.inventory_blocked();
        let Some(live) = &mut self.live else { return };
        live.busy = false;
        if epoch == live.docs.epoch && !live.docs.saving && live.pending.is_none() {
            live.host = store.host_status();
        }
        live.docs.store = Some(store);
        // A write or newer device event may have overtaken this read. Reuse the
        // engine cache after the interaction instead of rescanning hardware.
        if blocked || epoch != live.docs.epoch || live.next_read.is_some() {
            live.next_read.get_or_insert(InventoryRead::Cached);
        } else {
            self.apply_inventory(inventory, cx);
        }
        cx.notify();
    }

    pub(super) fn apply_inventory(&mut self, inventory: Inventory, cx: &mut Context<Self>) {
        let Some(live) = &mut self.live else { return };
        let previous = self.session.slot;
        let connection = self.session.via_preview().map(|p| p.connection);
        live.update(&mut self.session, inventory);
        if connection != self.session.via_preview().map(|p| p.connection) {
            self.key_focus = ControlFocus::None;
        }
        if let Some(tx) = &self.menu {
            let _ = tx.try_send(background::Event::Inventory);
        }
        if previous != self.session.slot {
            self.device_scroll.scroll_to_item(self.session.slot);
        }
        self.hovered = None;
        self.load_preview(cx);
    }

    pub fn routing_button(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let host = self.live.as_ref().unwrap().host;
        let (glyph, label) = match host {
            HostStatus::Active => ("pause", "Mettre en pause"),
            HostStatus::Paused => ("play", "Reprendre le routage"),
            HostStatus::Interrupted => ("play", "Retester pendant 15 s"),
            HostStatus::NeedsAccess => ("lock", "Vérifier les accès"),
            HostStatus::Failed => ("refresh-cw", "Relancer le routage"),
            _ => return div(),
        };
        div().child(
            button("routing-toggle", label, cx, |s, _, _| {
                if let Some(tx) = &s.menu {
                    let _ = tx.try_send(background::Event::Menu("pause".into()));
                }
            })
            .w_full()
            .h(px(34.))
            .gap(px(8.))
            .bg(rgb(t.raised))
            .hover(move |d| d.bg(rgb(t.hover)))
            .child(icon(glyph, 15., t.text))
            .child(bold(label, 12., t.text)),
        )
    }

    pub fn live_header(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let live = self.live.as_ref().unwrap();
        let state = if live.busy {
            "Lecture…".to_owned()
        } else if !live.errors.is_empty() {
            "Erreur de lecture".into()
        } else {
            let count = self
                .session
                .units
                .iter()
                .filter(|u| u.reading.as_ref().is_some_and(|r| r.status != State::Disconnected))
                .count();
            if count == 1 { "1 détecté".into() } else { format!("{count} détectés") }
        };
        let hint = if live.errors.is_empty() {
            "Actualisation automatique toutes les 20 s au premier plan.".to_string()
        } else {
            live.errors.join("\n")
        };
        row()
            .gap(px(5.))
            .child(div().id("status").tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx)).child(text(
                state,
                12.,
                if live.errors.is_empty() { t.sub } else { t.accent },
            )))
            .child(tool("refresh-cw", "Actualiser   ⌘R", t, cx, Studio::refresh))
    }

    pub fn empty_inventory(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let loading = self.live.as_ref().is_some_and(|l| !l.loaded);
        col()
            .flex_1()
            .h_full()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .child(icon("plug", 30., t.dim))
            .child(bold(if loading { "Recherche des appareils…" } else { "Aucun appareil détecté" }, 21., t.text))
            .child(text("Connecte ou réveille un appareil Razer ou Dygma.", 14., t.sub))
            .when(!loading, |d| {
                d.child(
                    button("retry", "Actualiser", cx, Studio::refresh)
                        .px(px(18.))
                        .h(px(36.))
                        .bg(rgb(t.raised))
                        .child(bold("Actualiser", 13., t.text)),
                )
            })
    }

    pub fn live_inspector(&self, mut pane: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let s = &self.session;
        let r = s.unit().reading.as_ref().unwrap();
        let t = self.theme;
        if s.native
            && s.unit().kind == Device::TartarusV2
            && s.device_ready()
            && matches!(s.control().signal, Some(Signal::Stick(_) | Signal::StickDiagonal(_) | Signal::StickClick))
        {
            return pane
                .child(
                    text(
                        "Ouvre les dispositions pour voir le mode du stick et les réglages disponibles sur le pavé.",
                        13.,
                        t.sub,
                    )
                    .p(px(8.))
                    .line_height(px(19.)),
                )
                .child(self.disposition("stick-keymaps", cx));
        }
        if let Some(suggestion) = s.suggested_button() {
            let layer = &s.native_layers()[s.unit().native_layer].0;
            let name = action_name(&suggestion.action);
            let label = format!("Préparer {name}");
            let current = s.native_label(s.selected);
            return pane
                .child(
                    col()
                        .p(px(8.))
                        .gap(px(5.))
                        .child(bold(format!("{} · {layer}", s.native_name()), 13., t.text).truncate())
                        .child(
                            text(
                                format!("Remplace « {current} » par {name} pour que Neuron détecte ce bouton."),
                                13.,
                                t.sub,
                            )
                            .line_height(px(19.)),
                        ),
                )
                .when_some(suggestion.note, |pane, note| {
                    pane.child(text(note, 13., t.text).mx(px(8.)).mb(px(8.)).line_height(px(19.)))
                })
                .child(
                    button("prepare-signal", label.clone(), cx, move |studio, _, cx| {
                        if studio.session.suggested_button().as_ref() == Some(&suggestion) {
                            studio.set_workspace(true, cx);
                            studio.session.stage(native::Value::Button(suggestion.action.clone()));
                        }
                    })
                    .h(px(34.))
                    .bg(rgb(t.text))
                    .hover(|d| d.opacity(0.88))
                    .child(bold(label, 13., t.bg)),
                );
        }
        let message = if r.status != State::Ready {
            r.status.label()
        } else if s.unit().id.0.contains('@') {
            "Cet appareil n’est pas encore identifié."
        } else if s.native
            && let Some(reason) = s.keypad_blocked()
        {
            reason
        } else if s.native_profiles().is_some_and(|p| p.shown().state != razer::Load::Ready) {
            "Lecture du profil incomplète."
        } else if s.native {
            "Affectation native indisponible."
        } else if s.profiles.is_empty() {
            "Crée un profil Neuron pour ajouter une assignation."
        } else {
            "Cette commande ne transmet pas de signal isolé à Neuron. Sélectionne l’appareil au-dessus du schéma pour la modifier."
        };
        pane = pane.child(text(message, 13., t.sub).p(px(8.)).line_height(px(19.)));
        if let Some(issue) = &r.issue {
            let hint = match (issue.as_str(), &r.status) {
                (_, State::Denied) => {
                    "macOS refuse l’accès à cette interface USB. Vérifie Neuron dans « Surveillance de l’entrée », puis relance l’app."
                }
                (_, State::Sleeping) => "Réveille l’appareil, puis actualise avec ⌘R.",
                ("no Razer control interface", _) => {
                    "Aucune interface Razer ne répond. Vérifie la connexion et les autorisations de macOS."
                }
                _ => "Impossible de lire toutes les informations. Réessaie avec ⌘R.",
            };
            let detail = issue.clone();
            pane = pane.child(
                text(hint, 13., t.sub)
                    .mt(px(8.))
                    .id("issue")
                    .tooltip(move |w, cx| Tooltip::new(detail.clone()).build(w, cx)),
            );
        }
        if r.status == State::Denied {
            pane = pane.child(
                button("permissions", "Ouvrir les réglages macOS", cx, |_, _, cx| {
                    cx.open_url("x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent");
                })
                .mt(px(12.))
                .h(px(36.))
                .bg(rgb(t.raised))
                .hover(move |d| d.bg(rgb(t.hover)))
                .child(icon("lock", 14., t.sub))
                .child(bold("Réglages macOS", 13., t.text)),
            );
        }
        if r.status == State::Ready
            && s.native_profiles().is_some_and(|p| matches!(p.shown().state, razer::Load::Failed(_)))
        {
            pane = pane.child(
                button("retry-native", "Actualiser le profil", cx, |s, _, cx| {
                    s.popup = None;
                    s.load_preview(cx)
                })
                .h(px(32.))
                .bg(rgb(t.raised))
                .child(text("Réessayer", 12., t.sub)),
            );
        }
        pane
    }
}
