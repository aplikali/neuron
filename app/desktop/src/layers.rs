//! Both views project the same native slot, layer and pending draft.
use super::*;
use neuron_core::{Action, Signal};

impl Session {
    pub fn has_native(&self) -> bool {
        !self.native_layers().is_empty()
    }
    pub fn native_layers(&self) -> &[(String, Vec<model::Control>)] {
        self.units.get(self.slot).and_then(|u| u.reading.as_ref()).map_or(&[], live::Reading::layers)
    }
    pub fn neuron_layers(&self) -> &[neuron_core::Layer] {
        self.profiles.get(self.profile).map_or(&[], |p| &p.layers)
    }
    pub fn layer_count(&self) -> usize {
        if self.native { self.native_layers().len() } else { self.neuron_layers().len() }
    }
    pub fn layer_name(&self, i: usize) -> &str {
        if self.native { &self.native_layers()[i].0 } else { &self.neuron_layers()[i].name }
    }
    pub fn active_layer(&self) -> usize {
        if self.native { self.unit().native_layer } else { self.layer }
    }
    pub fn signal(&self, i: usize) -> Option<Signal> {
        let signal = match self.native_change(i) {
            Some(value) => value.signal()?,
            None => self.controls().get(i)?.signal?,
        };
        neuron_runtime::observable(&signal).then_some(signal)
    }
    pub fn native_label(&self, i: usize) -> String {
        if self.native && self.unit().kind == Device::Keyboard && self.has_native() {
            return self
                .native_change(i)
                .cloned()
                .or_else(|| self.original(i))
                .map_or_else(|| "Non lu".into(), |value| value.label());
        }
        if let Some(now) = self.native_change(i) {
            return now.label();
        }
        if self.native
            && self.controls()[i].signal == Some(Signal::StickClick)
            && self.unit().native_layer == 0
            && self.keypad_blocked().is_none()
            && let Some(key) = self.keymaps().and_then(|m| m.click)
        {
            return model::key_label(key);
        }
        if self.unit().kind == Device::Keyboard
            && (self.native || self.signal(i).is_none())
            && let Some(key) = self.original(i)
        {
            return key.label();
        }
        self.controls()[i].native.clone()
    }
    pub fn visible_binding(&self, i: usize) -> Option<&Action> {
        if self.native { None } else { self.resolve(i, self.layer).map(|(_, a)| a) }
    }
    pub fn visible_label(&self, i: usize) -> String {
        if self.native { self.native_label(i) } else { self.display(i, self.layer) }
    }
    pub fn preview_layer(&mut self, i: usize) {
        if i < self.native_layers().len() {
            self.units[self.slot].native_layer = i;
        }
    }
}
