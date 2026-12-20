//! Razer slot previews are shared by both editors. Only explicit commands activate a slot.
use super::*;
use live::{Reading, State};
use model::Control;
use neuron_core::{DeviceId, InputId};
use neuron_devices::razer::mapping::Action;
use neuron_runtime::{ButtonActions, OnboardStatus};
use std::collections::BTreeMap;

pub struct Profiles {
    pub slots: Vec<Slot>,
    pub selected: usize,
    pub active: u8,
    pub(super) explicit: bool,
    pub buttons: BTreeMap<InputId, u8>,
    pub capacity: u8,
    pub(super) suggestions: BTreeMap<InputId, Action>,
}

pub struct Slot {
    pub demo_presets: Option<neuron_devices::razer::presets::Presets>,
    pub number: u8,
    pub name: String,
    pub layers: [(String, Vec<Control>); 2],
    pub state: Load,
    pub mappings: Vec<ButtonActions>,
}

#[derive(PartialEq, Eq)]
pub enum Load {
    Unread,
    Pending(u64),
    Ready,
    Failed(String),
}

impl Profiles {
    pub fn new(
        onboard: &OnboardStatus,
        model: neuron_core::DeviceModel,
        base: &[Control],
        name: impl Fn(u8) -> String,
    ) -> Option<Self> {
        // Keep model defaults separate from what the selected profile actually sends.
        let suggestions = model
            .inputs
            .iter()
            .filter_map(|input| {
                let (_, action) = neuron_io::onboard::revealing(input)?;
                Some((input.id.clone(), action))
            })
            .collect();
        let buttons = model.inputs.into_iter().filter_map(|input| Some((input.id, input.button?))).collect();
        let mut slots = Vec::new();
        // The device reports occupied slot numbers, which need not be consecutive.
        for &number in onboard.profiles.iter().chain([&onboard.active]) {
            if number == 0 || slots.iter().any(|slot: &Slot| slot.number == number) {
                continue;
            }
            let mut slot = Slot {
                demo_presets: None,
                number,
                name: name(number),
                layers: [("Standard".into(), vec![]), ("Hypershift".into(), vec![])],
                state: Load::Unread,
                mappings: vec![],
            };
            if number == onboard.active {
                if onboard.buttons.is_empty() {
                    // A partial scan may still know individual normal-layer assignments.
                    slot.layers[0].1 = base.to_vec();
                } else {
                    slot.populate(base, &buttons, &onboard.buttons);
                }
            }
            slots.push(slot);
        }
        if slots.is_empty() {
            return None;
        }
        let selected = slots.iter().position(|p| p.number == onboard.active).unwrap_or_default();
        Some(Self {
            slots,
            selected,
            capacity: onboard.slots,
            active: onboard.active,
            explicit: false,
            buttons,
            suggestions,
        })
    }

    pub fn shown(&self) -> &Slot {
        &self.slots[self.selected]
    }

    pub(super) fn explicit_profile(&self) -> Option<u8> {
        self.explicit.then(|| self.shown().number)
    }

    pub(super) fn restore_selection(&mut self, profile: Option<u8>) {
        if let Some(shown) = profile
            && let Some(i) = self.slots.iter().position(|p| p.number == shown)
        {
            self.selected = i;
            self.explicit = true;
        }
    }

    pub(super) fn restore_inactive(&mut self, old: Self, same_plate: bool) {
        for previous in old.slots {
            if let Some(slot) = self.slots.iter_mut().find(|p| p.number == previous.number && p.number != self.active) {
                // Keep the last reading visible while the next selected slot is refreshed.
                // A late reply can only populate its own device, slot and request.
                slot.layers = previous.layers;
                slot.mappings = previous.mappings;
                if same_plate && let Load::Pending(token) = previous.state {
                    slot.state = Load::Pending(token);
                }
            }
        }
    }
}

impl Slot {
    pub(super) fn populate(&mut self, base: &[Control], buttons: &BTreeMap<InputId, u8>, mappings: &[ButtonActions]) {
        for (i, (_, controls)) in self.layers.iter_mut().enumerate() {
            *controls = base.to_vec();
            for c in controls {
                let Some(number) = buttons.get(&c.id) else { continue };
                let action = mappings
                    .iter()
                    .find(|m| m.button == *number)
                    .map(|m| if i == 0 { &m.normal } else { &m.hypershift });
                c.native = action.map(live::action_name).unwrap_or_else(|| "Non lu".into());
                c.signal = action.and_then(|a| a.signal());
            }
        }
        self.mappings = mappings.to_vec();
        self.state = Load::Ready;
    }
}

impl Reading {
    pub fn layers(&self) -> &[(String, Vec<Control>)] {
        self.razer.as_ref().map_or(&self.layers, |p| &p.shown().layers)
    }
}

impl Session {
    pub fn native_profiles(&self) -> Option<&Profiles> {
        self.units.get(self.slot)?.reading.as_ref()?.razer.as_ref()
    }

    pub fn finish_preview(
        &mut self,
        id: &DeviceId,
        number: u8,
        token: u64,
        result: Result<Vec<ButtonActions>, String>,
    ) {
        let Some(read) = self.units.iter_mut().find(|u| &u.id == id).and_then(|u| u.reading.as_mut()) else { return };
        let Some(profiles) = &mut read.razer else { return };
        let Some(slot) = profiles.slots.iter_mut().find(|p| p.number == number && p.state == Load::Pending(token))
        else {
            return;
        };
        if read.status != State::Ready {
            slot.state = Load::Unread;
            return;
        }
        match result {
            Ok(buttons) if !buttons.is_empty() => slot.populate(&read.base, &profiles.buttons, &buttons),
            Ok(_) => slot.state = Load::Failed("Aucun bouton lu.".into()),
            Err(e) => slot.state = Load::Failed(e),
        }
    }
}

impl Studio {
    pub fn select_native_profile(&mut self, i: usize, cx: &mut Context<Self>) {
        let s = &mut self.session;
        let Some(p) = s.units[s.slot].reading.as_mut().and_then(|r| r.razer.as_mut()) else { return };
        p.selected = i;
        p.explicit = true;
        self.load_preview(cx);
    }

    pub fn load_preview(&mut self, cx: &mut Context<Self>) {
        if self.session.device_ready() && self.via_available() {
            return self.load_via_preview(cx);
        }
        let s = &mut self.session;
        let Some(live) = &mut self.live else { return };
        let Some(unit) = s.units.get_mut(s.slot) else { return };
        let Some(read) = &mut unit.reading else { return };
        if read.status != State::Ready {
            return;
        }
        let Some(profiles) = &mut read.razer else { return };
        let slot = &mut profiles.slots[profiles.selected];
        if matches!(slot.state, Load::Ready | Load::Pending(_)) {
            return;
        }
        live.preview_token += 1;
        let token = live.preview_token;
        slot.state = Load::Pending(token);
        // Snapshot and interaction fixtures supply the completion without a transport.
        let Some(reader) = live.reader.clone() else { return };
        let id = unit.id.clone();
        let number = slot.number;
        let task = cx.background_spawn(async move {
            let result = reader.razer_buttons(&id.0, number);
            (id, result)
        });
        cx.spawn(async move |view, cx| {
            let (id, result) = task.await;
            let _ = view.update(cx, |studio, cx| {
                studio.session.finish_preview(&id, number, token, result);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
