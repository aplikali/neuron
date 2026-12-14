//! Drafts follow profile IDs through scans. The raw disk version can differ from the
//! normalized profile displayed by the editor (legacy device and input IDs).
use super::*;
use neuron_core::{DeviceId, Layer, Profile};
use neuron_runtime::{Inventory, ProfileStore, changes::ProfileChange};
use std::collections::BTreeMap;

#[derive(Clone)]
struct Revision {
    profile: Profile,
    layer: usize,
    selection: Option<(DeviceId, usize, usize, Option<u8>)>,
}

impl Revision {
    fn capture(s: &Session) -> Self {
        Self {
            profile: s.profile().clone(),
            layer: s.layer,
            selection: s.units.get(s.slot).map(|u| (u.id.clone(), s.selected, u.native_layer, s.native_number())),
        }
    }
    fn restore(self, s: &mut Session) {
        s.profiles[s.profile] = self.profile;
        s.layer = self.layer;
        s.native = false;
        if let Some((id, index, native_layer, number)) = self.selection
            && let Some(slot) = s.units.iter().position(|u| u.id == id)
        {
            s.select_slot(slot);
            if let Some(read) = s.units[slot].reading.as_mut() {
                if let Some(p) = &mut read.razer
                    && let Some(i) = p.slots.iter().position(|v| Some(v.number) == number)
                {
                    p.selected = i;
                    p.explicit = true;
                }
                s.selected = index.min(read.base.len().saturating_sub(1));
            }
            s.preview_layer(native_layer);
        }
    }
}

struct Document {
    id: String,
    original: Option<Profile>,
    base: Profile,
    sync_failed: bool,
    undo: Vec<Revision>,
    redo: Vec<Revision>,
}

impl Document {
    fn dirty(&self, p: &Profile) -> bool {
        self.original.is_none() || self.base != *p
    }
}

#[derive(Default)]
pub struct Documents {
    entries: Vec<Document>,
    pub active: Option<String>,
    pub store: Option<ProfileStore>,
    pub epoch: u64,
    pub saving: bool,
    next: u64,
}

impl Documents {
    pub fn merge(&mut self, s: &mut Session, inventory: &mut Inventory) {
        let selected = self.entries.get(s.profile).map(|d| d.id.clone());
        let layer = s.profiles.get(s.profile).and_then(|p| p.layers.get(s.layer)).map(|l| l.id.clone());
        self.active = inventory.active.take();
        s.saved_profiles = inventory
            .profiles
            .iter()
            .filter(|(_, p)| !p.layers.is_empty())
            .map(|(id, p)| (id.clone(), p.name.clone()))
            .collect();
        let mut old: BTreeMap<_, _> =
            self.entries.drain(..).zip(s.profiles.drain(..)).map(|(d, p)| (d.id.clone(), (d, p))).collect();
        for (id, profile) in inventory.profiles.drain(..) {
            if profile.layers.is_empty() {
                inventory.errors.push(format!("Profil « {} » sans couche de base.", profile.name));
                continue;
            }
            if let Some((doc, draft)) = old.remove(&id)
                && (doc.dirty(&draft) || (doc.base == profile && doc.original.as_ref() == inventory.originals.get(&id)))
            {
                self.entries.push(doc);
                s.profiles.push(draft);
                continue;
            }
            self.entries.push(Document {
                original: inventory.originals.remove(&id),
                id,
                base: profile.clone(),
                sync_failed: false,
                undo: vec![],
                redo: vec![],
            });
            s.profiles.push(profile);
        }
        // Keep drafts of missing files so they can be duplicated or explicitly discarded.
        for (doc, draft) in old.into_values().filter(|(d, p)| d.dirty(p)) {
            self.entries.push(doc);
            s.profiles.push(draft);
        }
        let previous = self.entries.iter().position(|d| Some(&d.id) == selected.as_ref());
        s.profile =
            previous.or_else(|| self.entries.iter().position(|d| Some(&d.id) == self.active.as_ref())).unwrap_or(0);
        s.layer = previous.and_then(|_| s.profile().layer_index(&layer?)).unwrap_or(0);
    }
    pub fn saved(&self) -> impl Iterator<Item = (&str, &Profile)> {
        self.entries.iter().filter_map(|d| Some((d.id.as_str(), d.original.as_ref()?)))
    }
    pub fn id(&self, i: usize) -> &str {
        &self.entries[i].id
    }
    pub fn active(&self, i: usize) -> bool {
        self.entries.get(i).is_some_and(|d| Some(&d.id) == self.active.as_ref())
    }
    pub fn sync_failed(&self, i: usize) -> bool {
        self.entries.get(i).is_some_and(|d| d.sync_failed)
    }
    fn acknowledge(&mut self, i: usize, active: bool) {
        self.entries[i].sync_failed = false;
        if active {
            self.active = Some(self.entries[i].id.clone());
        } else if self.active(i) {
            self.active = None;
        }
    }
    pub fn dirty(&self, s: &Session, i: usize) -> bool {
        self.entries.get(i).is_some_and(|d| d.dirty(&s.profiles[i]))
    }
    pub fn unsaved(&self, s: &Session) -> bool {
        self.entries.iter().zip(&s.profiles).any(|(d, p)| d.dirty(p))
    }
    pub fn can_undo(&self, i: usize, redo: bool) -> bool {
        self.entries.get(i).is_some_and(|d| if redo { !d.redo.is_empty() } else { !d.undo.is_empty() })
    }
    pub fn undo(&mut self, s: &mut Session, redo: bool) {
        let Some(doc) = self.entries.get_mut(s.profile) else { return };
        let (from, to) = if redo { (&mut doc.redo, &mut doc.undo) } else { (&mut doc.undo, &mut doc.redo) };
        if let Some(previous) = from.pop() {
            to.push(Revision::capture(s));
            previous.restore(s);
        }
    }
    pub fn change(&mut self, s: &mut Session, edit: impl FnOnce(&mut Session)) {
        let doc = &mut self.entries[s.profile];
        let before = Revision::capture(s);
        edit(s);
        if &before.profile != s.profile() {
            if doc.undo.len() == 80 {
                doc.undo.remove(0);
            }
            doc.undo.push(before);
            doc.redo.clear();
        }
    }

    pub fn add(&mut self, s: &mut Session, name: String, duplicate: bool) {
        let layers = if duplicate { s.profile().layers.clone() } else { vec![Layer::new("base", "Base")] };
        let profile = Profile { name, layers };
        self.next += 1;
        self.entries.push(Document {
            id: format!("\0{}", self.next),
            original: None,
            base: profile.clone(),
            sync_failed: false,
            undo: vec![],
            redo: vec![],
        });
        s.profiles.push(profile);
        s.native = false;
        s.select_profile(s.profiles.len() - 1);
    }
    pub fn edit_layer(&mut self, s: &mut Session, op: super::editor::Op, name: String) -> Result<(), String> {
        use super::editor::Op::*;
        let i = s.layer;
        if op == DeleteLayer {
            if i == 0 {
                return Err("La couche de base doit être conservée.".into());
            }
            let target = &s.profile().layers[i].id;
            if s.profile().layers.iter().enumerate().any(|(j, l)| {
                i != j
                    && l.devices
                        .values()
                        .flat_map(|b| b.values())
                        .any(|a| matches!(a,Binding::Layer{layer,..} if layer==target))
            }) {
                return Err(
                    "Une action cible encore cette couche. Modifie cette action avant de supprimer la couche.".into()
                );
            }
        }
        // Keep removed IDs reserved until save. Otherwise adding a layer after
        // a deletion could silently retarget an existing global shortcut.
        let new_id = if matches!(op, AddLayer | CopyLayer) {
            let base = &self.entries[s.profile].base;
            (1..)
                .map(|n| format!("layer-{n}"))
                .find(|id| base.layers.iter().chain(&s.profile().layers).all(|l| l.id.0 != *id))
        } else {
            None
        };
        self.change(s, |s| {
            let p = &mut s.profiles[s.profile];
            match op {
                RenameProfile => p.name = name,
                RenameLayer => p.layers[i].name = name,
                DeleteLayer => {
                    p.layers.remove(i);
                    s.layer = i - 1;
                }
                AddLayer | CopyLayer => {
                    let mut layer = Layer::new(&new_id.unwrap(), &name);
                    if op == CopyLayer {
                        layer.devices = p.layers[i].devices.clone();
                    }
                    p.layers.push(layer);
                    s.layer = p.layers.len() - 1;
                }
                _ => unreachable!(),
            }
            s.native = false;
        });
        Ok(())
    }
    fn remove(&mut self, s: &mut Session) {
        s.saved_profiles.remove(&self.entries.remove(s.profile).id);
        s.profiles.remove(s.profile);
        s.profile = s.profile.min(s.profiles.len().saturating_sub(1));
        s.layer = 0;
    }
    pub fn discard(&mut self, s: &mut Session) {
        let doc = &mut self.entries[s.profile];
        if doc.original.is_none() {
            self.remove(s);
        } else {
            s.profiles[s.profile] = doc.base.clone();
            doc.undo.clear();
            doc.redo.clear();
            s.layer = 0;
        }
    }
}

impl Studio {
    pub fn dirty(&self, i: usize) -> bool {
        self.live.as_ref().is_some_and(|l| l.docs.dirty(&self.session, i))
    }
    pub fn activate_profile(&mut self, cx: &mut Context<Self>) {
        let s = &self.session;
        if self.page != Page::Configure || self.is_saving() || self.dirty(s.profile) {
            return;
        }
        let Some(live) = &mut self.live else {
            self.demo_active = s.profile;
            return;
        };
        let Some(doc) = live.docs.entries.get(s.profile) else {
            return;
        };
        let (Some(store), Some(original)) = (live.docs.store.clone(), doc.original.clone()) else {
            return;
        };
        let id = doc.id.clone();
        let retry = doc.sync_failed;
        let change = if retry { ProfileChange::Saved } else { ProfileChange::Activate };
        live.pending = Some(if retry { "Actualisation du profil…" } else { "Activation du profil…" });
        live.docs.epoch += 1;
        let task = cx.background_spawn(async move { store.sync(&id, change, Some(&original)) });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |studio, cx| {
                let live = studio.live.as_mut().unwrap();
                live.pending = None;
                match result {
                    Ok(active) => {
                        live.docs.acknowledge(studio.session.profile, active);
                        if active {
                            live.host = live.docs.store.as_ref().unwrap().host_status();
                        }
                    }
                    Err(message) => studio.modal = Some(editor::Op::Error(message)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn persist(&mut self, delete: bool, cx: &mut Context<Self>) {
        let Some(live) = &mut self.live else {
            return;
        };
        let docs = &mut live.docs;
        let s = &mut self.session;
        if docs.saving || s.profiles.is_empty() || (!delete && !docs.dirty(s, s.profile)) {
            return;
        }
        let doc = &docs.entries[s.profile];
        if delete && doc.original.is_none() {
            docs.remove(s);
            cx.notify();
            return;
        }
        if delete
            && s.profiles.iter().enumerate().any(|(i, p)| {
                i != s.profile
                    && p.layers
                        .iter()
                        .flat_map(|l| l.devices.values())
                        .flat_map(|bindings| bindings.values())
                        .any(|a| matches!(a, Binding::Profile { profile } if profile == &doc.id))
            })
        {
            self.modal = Some(editor::Op::Error("Un autre profil ou brouillon utilise encore ce profil.".into()));
            cx.notify();
            return;
        }
        let Some(store) = docs.store.clone() else {
            self.modal = Some(editor::Op::Error("Le dossier des profils est indisponible.".into()));
            cx.notify();
            return;
        };
        let id = doc.id.clone();
        let expected = doc.original.clone();
        let profile = s.profile().clone();
        docs.epoch += 1;
        docs.saving = true;
        let task = cx.background_spawn(async move {
            if delete {
                store
                    .delete(&id, expected.as_ref().unwrap())
                    .map(|_| (None, store.sync(&id, ProfileChange::Removed, None)))
            } else {
                store.save(expected.as_ref().map(|p| (id.as_str(), p)), &profile).map(|id| {
                    let sync = store.sync(&id, ProfileChange::Saved, Some(&profile));
                    (Some(id), sync)
                })
            }
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |studio, cx| {
                let live = studio.live.as_mut().unwrap();
                let docs = &mut live.docs;
                let s = &mut studio.session;
                docs.saving = false;
                match result {
                    Ok((Some(id), sync)) => {
                        let doc = &mut docs.entries[s.profile];
                        s.saved_profiles.insert(id.clone(), s.profile().name.clone());
                        doc.id = id;
                        doc.original = Some(s.profile().clone());
                        doc.base = s.profile().clone();
                        // Retry catalogue updates without overwriting later edits or creating copies.
                        match sync {
                            Ok(active) => {
                                docs.acknowledge(s.profile, active);
                                if active {
                                    live.host = live.docs.store.as_ref().unwrap().host_status();
                                }
                            }
                            Err(e) => {
                                doc.sync_failed = true;
                                studio.modal = Some(editor::Op::SyncFailed(e));
                            }
                        }
                    }
                    Ok((None, sync)) => {
                        docs.remove(s);
                        if let Err(e) = sync {
                            studio.modal = Some(editor::Op::Error(format!("Le fichier a été supprimé. {e}")));
                        }
                    }
                    Err(e) => studio.modal = Some(editor::Op::Error(e)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
