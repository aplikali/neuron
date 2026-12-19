//! Separate undo logs per physical unit, onboard slot and Tartarus keymap. Each patch retains the
//! original firmware assignment even when an inventory scan replaces the view.
mod mouse_copy;
pub(super) use mouse_copy::action_at;

use super::*;
use neuron_core::{DeviceId, InputId, LayerMode, Signal};
use neuron_devices::{
    defy::{KeymapKey as K, SpecialKind},
    razer::mapping::Action as R,
};
use neuron_runtime::{ButtonChange, HardwareCommand, KeyChange};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Button(R),
    Key(K),
}

#[derive(PartialEq, Eq)]
pub struct ButtonSuggestion {
    pub action: R,
    pub note: Option<&'static str>,
}

impl Value {
    pub(super) fn signal(&self) -> Option<Signal> {
        match self {
            Self::Button(a) => a.signal(),
            Self::Key(k) => neuron_devices::defy::signal(k.code().ok()?),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Button(b) => live::action_name(b),
            Self::Key(k) => match k {
                K::Keys { keys } => keys.iter().copied().map(model::key_label).collect::<Vec<_>>().join(" "),
                K::Layer { layer, mode } => format!(
                    "{} · {layer}",
                    match mode {
                        LayerMode::Hold => "Maintenir",
                        LayerMode::Toggle => "Basculer",
                        LayerMode::MoveTo => "Aller à",
                        LayerMode::OneShot => "Une fois",
                    }
                ),
                K::Media { media } => model::media_label(*media).into(),
                K::Transparent => "Transparent".into(),
                K::Disabled => "Désactivé".into(),
                K::Macro { number } => format!("Macro {number}"),
                K::Superkey { number } => format!("Superkey {number}"),
                K::Special { code, kind } => {
                    let name = match kind {
                        SpecialKind::DualUse => "Double fonction",
                        SpecialKind::OneShot => "À usage unique",
                        SpecialKind::Led => "Effet lumineux",
                        SpecialKind::Other => "Spécial",
                    };
                    format!("{name} · {code}")
                }
            },
        }
    }

    // Diagrams abbreviate commands that must stay distinct when reviewing a write.
    pub(super) fn detail(&self) -> String {
        use neuron_core::MediaKey;
        fn key_name(key: Key) -> String {
            match key.name() {
                Some("right_shift") => "Maj droite".into(),
                Some("right_alt") => "Option droite".into(),
                Some("right_control") => "Contrôle droit".into(),
                Some("right_gui") => "Commande droite".into(),
                _ => model::key_label(key),
            }
        }
        match self {
            Self::Button(R::Media { media }) | Self::Key(K::Media { media }) => match media {
                MediaKey::PreviousTrack => "Piste précédente".into(),
                MediaKey::NextTrack => "Piste suivante".into(),
                _ => self.label(),
            },
            Self::Key(K::Keys { keys }) => keys.iter().copied().map(key_name).collect::<Vec<_>>().join(" + "),
            Self::Button(action @ R::Key { .. }) => action
                .signals()
                .into_iter()
                .map(|signal| match signal {
                    Signal::Key(key) => key_name(key),
                    _ => live::signal_name(signal),
                })
                .collect::<Vec<_>>()
                .join(" + "),
            Self::Button(R::SideScroll { interval, .. }) => format!("{} · Intervalle {interval}", self.label()),
            _ => self.label(),
        }
    }

    pub fn combo(keys: Vec<Key>, defy: bool) -> Result<Self, String> {
        if defy {
            let key = K::Keys { keys };
            key.code().map_err(|_| "Le Defy ne peut pas enregistrer cette combinaison.")?;
            Ok(Self::Key(key))
        } else {
            let (&key, held) = keys.split_last().ok_or("Choisis une touche.")?;
            let modifiers = held.iter().try_fold(0u8, |bits, k| {
                if !k.is_modifier() {
                    return Err("Choisis une seule touche avec ses modificateurs.");
                }
                Ok(bits | 1 << (k.usage() - 0xe0))
            })?;
            let b = R::Key { modifiers, key };
            b.check().map_err(|_| "Touche incompatible avec cet appareil.")?;
            Ok(Self::Button(b.as_held()))
        }
    }
}

// Slot zero denotes the Defy keymap, saved as a single unit across all layers.
pub type Target = (DeviceId, u8, Option<u8>);
pub(super) type Location = (usize, usize); // layer index, physical position or Razer button number
#[derive(Clone, Debug, PartialEq, Eq)]
struct Patch {
    was: Value,
    now: Value,
}
type Changes = BTreeMap<Location, Patch>;
// A confirmation belongs to the exact edits and connection the user reviewed.
#[derive(Clone, PartialEq, Eq)]
pub struct Review {
    pub(super) target: Target,
    address: String,
    changes: Changes,
}

impl Review {
    pub(super) fn matches(&self, s: &Session) -> bool {
        s.can_save_native()
            && s.target().as_ref() == Some(&self.target)
            && s.unit().reading.as_ref().is_some_and(|r| r.address == self.address)
            && s.draft().is_some_and(|d| d.current == self.changes)
    }
}

#[derive(Default)]
pub struct Draft {
    current: Changes,
    undo: Vec<Changes>,
    redo: Vec<Changes>,
}
pub type Drafts = BTreeMap<Target, Draft>;

impl Draft {
    pub fn count(&self) -> usize {
        self.current.len()
    }
    pub(super) fn changes(&self) -> impl Iterator<Item = (Location, &Value, &Value)> {
        self.current.iter().map(|(&at, patch)| (at, &patch.was, &patch.now))
    }
    pub fn touches_layer(&self, layer: usize) -> bool {
        self.current.keys().any(|(l, _)| *l == layer)
    }
    pub fn can_undo(&self, redo: bool) -> bool {
        if redo { !self.redo.is_empty() } else { !self.undo.is_empty() }
    }
    fn change(&mut self, location: Location, read: Value, value: Value) {
        // Restoring a key accepts the latest device reading, even after an
        // external change. A different edit still checks the original value.
        let restore = read == value;
        match self.current.get(&location) {
            None if restore => return,
            Some(p) if !restore && p.now == value => return,
            _ => {}
        }
        self.checkpoint();
        let was = self.current.remove(&location).map_or(read, |p| p.was);
        if !restore && was != value {
            self.current.insert(location, Patch { was, now: value });
        }
    }
    fn checkpoint(&mut self) {
        if self.undo.len() >= 80 {
            self.undo.remove(0);
        }
        self.undo.push(self.current.clone());
        self.redo.clear();
    }
    pub fn removes_click(&self) -> bool {
        self.current.get(&(0, 1)).is_some_and(|p| matches!(&p.now,Value::Button(a) if *a!=R::MouseButton{button:1}))
    }
    fn command(&self, slot: u8, keymap: Option<u8>) -> Option<HardwareCommand> {
        if self.current.is_empty() {
            return None;
        }
        let mut keys = vec![];
        let mut buttons = vec![];
        for (&(layer, pos), p) in &self.current {
            match (&p.was, &p.now) {
                (Value::Key(was), Value::Key(key)) if slot == 0 => {
                    keys.push(KeyChange { layer: layer as u8 + 1, position: pos, was: was.clone(), key: key.clone() })
                }
                (Value::Button(was), Value::Button(action)) if slot > 0 => buttons.push(ButtonChange {
                    button: pos as u8,
                    hypershift: layer == 1,
                    was: was.clone(),
                    action: action.clone(),
                }),
                _ => return None,
            }
        }
        Some(if slot == 0 {
            HardwareCommand::Keys(keys)
        } else {
            HardwareCommand::Buttons { slot, keymap, changes: buttons }
        })
    }
}
impl Session {
    pub fn target(&self) -> Option<Target> {
        let unit = self.units.get(self.slot)?;
        let r = unit.reading.as_ref()?;
        let n = if unit.kind == Device::Keyboard { 0 } else { r.razer.as_ref()?.shown().number };
        if self.keypad_blocked().is_some() {
            return None;
        }
        Some((unit.id.clone(), n, r.keymaps.as_ref().map(|m| m.active)))
    }

    // Firmware 1.02 can return the live keymap's actions even for an inactive profile.
    pub fn keypad_blocked(&self) -> Option<&'static str> {
        let u = self.units.get(self.slot)?;
        if u.kind != Device::TartarusV2 {
            return None;
        }
        let r = u.reading.as_ref()?;
        if r.keymaps.is_none() {
            return Some("Disposition inconnue. Actualise le pavé avec ⌘R avant de modifier ses touches.");
        }
        if self.native_number() != r.active {
            return Some(
                "Les touches peuvent refléter la disposition active. Active ce profil dans les réglages du pavé pour le modifier.",
            );
        }
        None
    }
    pub fn draft(&self) -> Option<&Draft> {
        self.drafts.get(&self.target()?)
    }
    pub(super) fn native_drafts(&self) -> impl Iterator<Item = (&Target, &Draft)> {
        self.drafts.iter().filter(|(_, d)| d.count() > 0)
    }
    pub fn native_dirty(&self) -> bool {
        self.native_drafts().next().is_some()
    }
    pub fn native_count(&self) -> usize {
        self.draft().map_or(0, Draft::count)
    }
    pub fn undo_native(&mut self, redo: bool) {
        let Some(target) = self.target() else { return };
        if let Some(d) = self.drafts.get_mut(&target) {
            let (from, to) = if redo { (&mut d.redo, &mut d.undo) } else { (&mut d.undo, &mut d.redo) };
            if let Some(c) = from.pop() {
                to.push(std::mem::replace(&mut d.current, c));
            }
        }
    }
    pub fn device_ready(&self) -> bool {
        self.units.get(self.slot).is_some_and(|u| {
            !u.id.0.contains('@') && u.reading.as_ref().is_some_and(|r| r.status == live::State::Ready)
        })
    }
    pub fn native_number(&self) -> Option<u8> {
        if self.units.get(self.slot)?.kind == Device::Keyboard {
            Some(self.unit().native_layer as u8 + 1)
        } else {
            Some(self.native_profiles()?.shown().number)
        }
    }
    pub fn native_name(&self) -> String {
        if let Some(p) = self.native_profiles() {
            p.shown().name.clone()
        } else {
            self.unit()
                .reading
                .as_ref()
                .and_then(|r| r.layers.get(self.unit().native_layer))
                .map_or_else(String::new, |l| l.0.clone())
        }
    }
    fn location(&self, i: usize) -> Option<Location> {
        let control = self.controls().get(i)?;
        let position =
            if let Some(p) = self.native_profiles() { *p.buttons.get(&control.id)? as usize } else { control.position };
        Some((self.unit().native_layer, position))
    }
    pub fn original(&self, i: usize) -> Option<Value> {
        self.read_assignment(self.location(i)?)
    }
    fn read_assignment(&self, (layer, pos): Location) -> Option<Value> {
        let read = self.unit().reading.as_ref()?;
        if let Some(p) = &read.razer {
            let b = p.shown().mappings.iter().find(|b| b.button as usize == pos)?;
            Some(Value::Button(if layer == 0 { b.normal.clone() } else { b.hypershift.clone() }))
        } else {
            Some(Value::Key(K::from_code(*read.codes.get(layer)?.get(pos)?)))
        }
    }
    pub fn native_change(&self, i: usize) -> Option<&Value> {
        self.draft()?.current.get(&self.location(i)?).map(|p| &p.now)
    }
    fn assignment(&self, at: Location) -> Option<(Value, bool)> {
        if let Some(patch) = self.draft().and_then(|d| d.current.get(&at)) {
            return Some((patch.now.clone(), true));
        }
        Some((self.read_assignment(at)?, false))
    }
    pub(super) fn native_detail(&self, i: usize) -> String {
        if self.native
            && let Some((value, _)) = self.location(i).and_then(|at| self.assignment(at))
        {
            return value.detail();
        }
        self.native_label(i)
    }
    pub(super) fn razer_layer_assignments(&self) -> Option<[(String, bool); 2]> {
        let slot = self.native_profiles()?.shown();
        if !self.native_editable() {
            return None;
        }
        let (_, button) = self.location(self.selected)?;
        let assignment = |layer: usize| {
            // The inspector keeps its physical selection across the two previews.
            if slot.layers[layer].1.get(self.selected)?.id != self.control().id {
                return None;
            }
            let (value, modified) = self.assignment((layer, button))?;
            Some((value.detail(), modified))
        };
        Some([assignment(0)?, assignment(1)?])
    }

    // Match actual keys in chords. The D in "⇧ D" denotes the right Shift key.
    pub(super) fn native_has_letter(&self, index: usize, letter: Key) -> bool {
        self.location(index).is_some_and(|at| self.assignment_has_letter(at, letter))
    }
    pub(super) fn assignment_has_letter(&self, at: Location, letter: Key) -> bool {
        match self.assignment(at) {
            Some((Value::Button(R::Key { key, .. }), _)) => key == letter,
            Some((Value::Key(K::Keys { keys }), _)) => keys.contains(&letter),
            _ => false,
        }
    }

    /// Use the same physical position on every layer, even when two keys send
    /// the same signal. Transparent and disabled are distinct stored values.
    pub(super) fn defy_assignment(&self, layer: usize, position: usize) -> (String, bool) {
        self.assignment((layer, position))
            .map_or_else(|| ("Non lu".into(), false), |(value, modified)| (value.detail(), modified))
    }
    /// Profile inputs that no position on any known Defy layer can currently edit.
    pub(super) fn offboard_keys(&self) -> Vec<Key> {
        if !self.can_configure_neuron() || self.unit().kind != Device::Keyboard {
            return vec![];
        }
        let mut keys = BTreeSet::new();
        for layer in self.neuron_layers().iter().take(self.layer + 1) {
            if let Some(bindings) = layer.devices.get(&self.unit().id) {
                for id in bindings.keys() {
                    if let Ok(signal @ Signal::Key(key)) = id.0.parse::<Signal>()
                        && InputId::from(signal) == *id
                    {
                        keys.insert(key);
                    }
                }
            }
        }
        if keys.is_empty() {
            return vec![];
        }
        let draft = self.draft();
        let layers = self.native_layers();
        for layer in 0..layers.len().max(1) {
            let controls = layers.get(layer).map_or_else(|| self.controls(), |(_, c)| c.as_slice());
            for c in controls {
                let signal = match draft.and_then(|d| d.current.get(&(layer, c.position))) {
                    Some(patch) => patch.now.signal(),
                    None => c.signal,
                };
                // Only hide bindings that can be edited on the diagram. A key
                // such as F21 can exist in the keymap without a macOS key code.
                if let Some(sig @ Signal::Key(k)) = signal
                    && keys.contains(&k)
                    && neuron_runtime::observable(&sig)
                {
                    keys.remove(&k);
                    if keys.is_empty() {
                        return vec![];
                    }
                }
            }
        }
        keys.into_iter().collect()
    }
    /// Propose only a model signal that another button cannot already send in
    /// this slot. Include chords, both layers, and the edits saved together.
    pub fn suggested_button(&self) -> Option<ButtonSuggestion> {
        let p = self.native_profiles()?;
        if !self.can_configure_neuron()
            || self.keypad_blocked().is_some()
            || self.signal(self.selected).is_some()
            || self.native_change(self.selected).is_some()
            || matches!(self.original(self.selected)?, Value::Button(R::Unknown { .. }))
        {
            return None;
        }
        let button = *p.buttons.get(&self.control().id)?;
        let action = p.suggestions.get(&self.control().id)?;
        let signal = action.signal().filter(neuron_runtime::observable)?;
        let draft = self.draft();
        let mut note = None;
        for mapping in &p.shown().mappings {
            for (layer, read) in [&mapping.normal, &mapping.hypershift].into_iter().enumerate() {
                let edit = draft.and_then(|d| d.current.get(&(layer, mapping.button as usize)));
                let effective = match edit.map(|patch| &patch.now) {
                    Some(Value::Button(a)) => a,
                    _ => read,
                };
                if mapping.button != button {
                    if effective.signals().contains(&signal) {
                        return None;
                    }
                } else if layer == 0 && self.unit().native_layer == 0 && *effective == R::Hypershift {
                    note = Some("Ce bouton n’activera plus Hypershift. Vérifie qu’un autre bouton le permet.");
                } else if layer != self.unit().native_layer && effective.signal() == Some(signal) && note.is_none() {
                    note = Some("Ce bouton déclenchera la même action Neuron en Standard et en Hypershift.");
                }
            }
        }
        Some(ButtonSuggestion { action: action.clone(), note })
    }

    pub fn native_editable(&self) -> bool {
        self.native
            && self.device_ready()
            && self.keypad_blocked().is_none()
            && self.native_profiles().is_none_or(|p| p.shown().state == razer::Load::Ready)
            && self.original(self.selected).is_some()
    }
    pub fn stage(&mut self, value: Value) {
        if !self.native_editable() {
            return;
        }
        let target = self.target().unwrap();
        let at = self.location(self.selected).unwrap();
        let was = self.original(self.selected).unwrap();
        // A live profile change must never move the user away from an edit in progress.
        if let Some(p) = self.units[self.slot].reading.as_mut().and_then(|r| r.razer.as_mut()) {
            p.explicit = true;
        }
        self.drafts.entry(target).or_default().change(at, was, value);
    }
    pub fn can_save_native(&self) -> bool {
        self.native
            && self.device_ready()
            && self.has_native()
            && self.native_count() > 0
            && self.native_profiles().is_none_or(|p| p.shown().state == razer::Load::Ready)
    }
    pub(super) fn native_review(&self) -> Option<Review> {
        if !self.can_save_native() {
            return None;
        }
        Some(Review {
            target: self.target()?,
            address: self.unit().reading.as_ref()?.address.clone(),
            changes: self.draft()?.current.clone(),
        })
    }

    pub(super) fn remove_native_change(&mut self, review: &Review, at: Location) -> bool {
        if review.matches(self)
            && let Some(draft) = self.drafts.get_mut(&review.target)
            && draft.current.contains_key(&at)
        {
            draft.checkpoint();
            draft.current.remove(&at);
            return true;
        }
        false
    }

    // Mirror the write guards, including retries after a partial write. The
    // service still reads the device again immediately before writing.
    pub(super) fn native_conflict(&self, at: Location, was: &Value, now: &Value) -> Option<String> {
        let Some(read) = self.read_assignment(at) else { return Some("Non lu".into()) };
        let matches = match (&read, was, now) {
            (Value::Button(actual), Value::Button(old), Value::Button(new)) => {
                *actual == old.as_held() || *actual == new.as_held()
            }
            (Value::Key(actual), Value::Key(old), Value::Key(new)) => {
                let raw = self.unit().reading.as_ref()?.codes[at.0][at.1];
                actual == old || new.code() == Ok(raw)
            }
            _ => false,
        };
        (!matches).then(|| read.detail())
    }
    pub(super) fn native_conflicts(&self) -> bool {
        self.draft().is_some_and(|d| d.changes().any(|(at, was, now)| self.native_conflict(at, was, now).is_some()))
    }

    pub fn native_save(&self) -> Option<HardwareCommand> {
        if !self.can_save_native() || self.native_conflicts() {
            return None;
        }
        let (_, slot, keymap) = self.target()?;
        self.draft()?.command(slot, keymap)
    }
}
