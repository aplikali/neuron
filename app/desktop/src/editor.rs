//! Editor dialogs for profile drafts, local preferences and explicit writes.
use super::*;
use gpui_kit::base::TestSupportExt;
use neuron_runtime::{HardwareCommand as Cmd, changes::HostStatus};

#[derive(Clone, PartialEq, Eq)]
pub enum Op {
    Preferences { cursor: Option<preferences::Row>, return_to: FocusHandle },
    Applications(applications::Draft),
    Automatic(switching::Draft),
    Stick(stick::Draft),
    StickMonitor(Entity<stick_monitor::Monitor>),
    Via(standard_keyboard::via::Panel),
    TartarusKeymaps,
    CenterKey,
    Directions(Box<keymaps::Directions>),
    EditStick(keymaps::StickEdit),
    ReadingKeymaps(u64),
    TartarusSticks(keymaps::Comparison),
    CompareMouse(Box<mouse_comparison::Comparison>),
    MouseCopies(Box<mouse_comparison::Copies>),
    ReadingPresets(u64),
    Presets(Box<presets::Draft>),
    PresetsSaved(u8),
    Brightness(neuron_io::LightingTarget, brightness::State),
    ReviewLighting(Box<brightness::LightReview>),
    LightingApplied(neuron_io::LightingTarget),
    PadLighting(String),
    PadBacklight(Box<brightness::PadReview>),
    PadApplied(neuron_io::PadEdit),
    LightingPreview(neuron_io::LightingTarget, brightness::State),
    LightingComparison(neuron_io::LightingTarget, neuron_io::MouseLighting),
    Polling(neuron_io::PollingTarget, u16),
    MouseSetting(neuron_io::MouseEdit),
    Sensitivity(hardware::Sensitivity),
    RenameDevice(neuron_core::DeviceId),
    ManageNative,
    CreateNative,
    DeleteNative,
    RenameNative,
    SaveNative(native::Review),
    NativeDrafts,
    DiscardNative { target: native::Target, from_list: bool },
    Profiles,
    ApiUrls(api_urls::List),
    Bindings(bindings::List),
    RemoveBinding(Box<bindings::Entry>),
    Layers,
    AddProfile,
    CopyProfile,
    RenameProfile,
    DeleteProfile,
    Discard,
    AddLayer,
    CopyLayer,
    RenameLayer,
    DeleteLayer,
    AddModule,
    DeleteModule,
    DiscardModule,
    Quit(Option<Box<keymaps::Directions>>),
    Error(String),
    SyncFailed(String),
}
use Op::*;

impl Op {
    pub fn needs_name(&self) -> bool {
        matches!(
            self,
            RenameDevice(_)
                | AddModule
                | RenameNative
                | AddProfile
                | CopyProfile
                | RenameProfile
                | AddLayer
                | CopyLayer
                | RenameLayer
        )
    }
    fn title(&self) -> &'static str {
        match self {
            Preferences { .. } => "Réglages",
            Applications(_) => "Applications liées",
            Automatic(_) => "Changement automatique",
            Stick(_) => "Stick dans Neuron",
            StickMonitor(_) => "Stick en direct",
            EditStick(d) if matches!(d.change.edit, neuron_devices::razer::tartarus::StickAction::Keymap(_)) => {
                "Changer de disposition"
            }
            EditStick(_) => "Modifier le stick sur le pavé",
            Directions(_) => "Directions du stick · Neuron",
            CenterKey => "Clic du stick · Standard",
            Via(_) => "NuPhy Air75 V2 · Mémoire du clavier",
            TartarusKeymaps | ReadingKeymaps(_) => "Dispositions du Tartarus",
            TartarusSticks(_) => "Stick par profil embarqué",
            CompareMouse(data) => data.title(),
            MouseCopies(_) => "Copies locales du profil",
            ReadingPresets(_) | Presets(_) => "Paliers DPI enregistrés",
            PadBacklight(_) | PadApplied(_) => "Éclairage global",
            PadLighting(_) | Brightness(..) | LightingPreview(..) | LightingComparison(..) => "Éclairage",
            Polling(..) => "Fréquence d’interrogation",
            MouseSetting(edit) => mouse_settings::Group::of(edit.setting).title(),
            ReviewLighting(_) => "Appliquer l’éclairage ?",
            LightingApplied(_) => "Éclairage",
            PresetsSaved(_) => "Paliers DPI vérifiés",
            Sensitivity(_) => "Sensibilité de la souris",
            RenameDevice(_) => "Renommer l’appareil",
            ManageNative => "Mémoire de l’appareil",
            CreateNative => "Nouveau profil natif",
            DeleteNative => "Supprimer le profil natif",
            RenameNative => "Renommer dans Neuron",
            SaveNative(_) => "Écrire sur l’appareil ?",
            NativeDrafts => "Brouillons natifs",
            DiscardNative { from_list: true, .. } => "Modifications du brouillon",
            DiscardNative { .. } => "Abandonner le brouillon natif",
            Profiles => "Gérer le profil",
            ApiUrls(_) => "API locale · Stream Deck",
            Bindings(_) => "Affectations du profil",
            RemoveBinding(_) => "Retirer cette affectation ?",
            Layers => "Gérer les couches",
            AddProfile => "Nouveau profil",
            CopyProfile => "Dupliquer le profil",
            RenameProfile => "Renommer le profil",
            DeleteProfile => "Supprimer le profil",
            Discard => "Abandonner les modifications",
            AddLayer => "Nouvelle couche",
            CopyLayer => "Dupliquer la couche",
            RenameLayer => "Renommer la couche",
            DeleteLayer => "Supprimer la couche",
            AddModule => "Nouveau module",
            DeleteModule => "Supprimer le module ?",
            DiscardModule => "Abandonner les modifications ?",
            Quit(_) => "Quitter Neuron ?",
            Error(_) => "Opération impossible",
            SyncFailed(_) => "Profil enregistré sur le Mac",
        }
    }
}

impl Studio {
    pub(super) fn rename_device(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let unit = self.session.unit();
        if self.page == Page::Configure && unit.identified && !self.is_saving() {
            self.open_op(RenameDevice(unit.id.clone()), w, cx);
        }
    }

    pub fn is_saving(&self) -> bool {
        self.live.as_ref().is_some_and(|l| l.docs.saving || l.pending.is_some())
            || matches!(&self.startup, Some(startup::Startup::Recovery(r)) if r.saving())
    }
    pub fn allow_close(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.is_saving() {
            return false;
        }
        if matches!(self.modal, Some(Quit(_))) {
            return false;
        }
        if let Some(Directions(draft)) = &self.modal
            && draft.changed()
        {
            self.open_op(Quit(Some(draft.clone())), w, cx);
            return false;
        }
        if self.live.as_ref().is_some_and(|l| {
            self.session.native_dirty()
                || l.docs.unsaved(&self.session)
                || self.shortcut_edit().is_some()
                || self.modules.dirty(cx)
        }) {
            self.open_op(Quit(None), w, cx);
            return false;
        }
        true
    }
    pub fn open_op(&mut self, op: Op, w: &mut Window, cx: &mut Context<Self>) {
        self.popup = None;
        self.switcher = None;
        self.picker = None;
        self.hovered = None;
        if op.needs_name() {
            let s = &self.session;
            let name = match op {
                RenameDevice(ref id) => s.device_names.get(&id.0).cloned().unwrap_or_default(),
                RenameNative => s.native_name(),
                RenameProfile => s.profile().name.clone(),
                CopyProfile => format!("{} — copie", s.profile().name),
                RenameLayer => s.profile().layers[s.layer].name.clone(),
                CopyLayer => format!("{} — copie", s.profile().layers[s.layer].name),
                _ => String::new(),
            };
            self.draft_name.update(cx, |field, cx| {
                field.set_value(name, w, cx);
                field.focus(w, cx);
            });
        } else {
            w.focus(&self.focus, cx);
        }
        self.modal = Some(op);
        cx.notify();
    }
    pub fn close_op(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.lighting.close_library();
        match self.modal.take() {
            Some(DiscardNative { from_list: true, .. }) if self.session.native_dirty() => {
                return self.open_op(NativeDrafts, w, cx);
            }
            Some(Quit(Some(draft))) => return self.open_op(Directions(draft), w, cx),
            Some(Preferences { return_to, .. }) => w.focus(&return_to, cx),
            _ => w.focus(&self.focus, cx),
        }
        cx.notify();
    }
    fn unchanged_name(&self, op: &Op, name: &str) -> bool {
        matches!(op, RenameDevice(id) if self.session.device_names.get(&id.0).map_or("", String::as_str) == name)
    }
    fn name_error(&self, op: &Op, name: &str) -> Option<&'static str> {
        if !op.needs_name() {
            return None;
        }
        if let RenameDevice(id) = op {
            if self.session.units.get(self.session.slot).is_none_or(|u| u.id != *id || !u.identified) {
                return Some("Sélectionne à nouveau l’appareil.");
            }
            if name.chars().any(char::is_control) {
                return Some("Utilise un nom sur une seule ligne.");
            }
            return None;
        }
        if name.is_empty() {
            return Some("Saisis un nom pour continuer.");
        }
        let s = &self.session;
        let same = |other: &str| other.trim().to_lowercase() == name.to_lowercase();
        let taken = match op {
            AddModule => return self.modules.name_error(name),
            RenameNative => s
                .unit()
                .reading
                .as_ref()
                .unwrap()
                .choices()
                .into_iter()
                .any(|(slot, n)| Some(slot) != s.native_number() && same(n)),
            AddProfile | RenameProfile | CopyProfile => {
                s.profiles.iter().enumerate().any(|(i, p)| (*op != RenameProfile || i != s.profile) && same(&p.name))
            }
            _ => s
                .profile()
                .layers
                .iter()
                .enumerate()
                .any(|(i, l)| (*op != RenameLayer || i != s.layer) && same(&l.name)),
        };
        taken.then_some("Ce nom est déjà utilisé.")
    }
    pub fn confirm_op(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(op) = self.modal.clone() else { return };
        if matches!(op, PadLighting(_) | PadBacklight(_) | PadApplied(_)) {
            return;
        }
        if let SaveNative(review) = &op {
            if !self.is_saving()
                && self.live.is_some()
                && review.matches(&self.session)
                && let Some(cmd) = self.session.native_save()
            {
                self.close_op(w, cx);
                self.run(cmd, cx);
            }
            return;
        }
        if let DiscardNative { target, .. } = &op {
            // The list can point at a different device, profile or keymap than the editor.
            if !self.is_saving() {
                self.session.drafts.remove(target);
                self.reconcile_list_focus();
                self.close_op(w, cx);
            }
            return;
        }
        if let EditStick(draft) = &op {
            if draft.available(&self.session) && !self.is_saving() && self.live.is_some() {
                self.close_op(w, cx);
                self.run(Cmd::SetStick(draft.change), cx);
            }
            return;
        }
        if let Sensitivity(draft) = &op {
            if let Some(change) = draft.change(&self.session, cx) {
                self.close_op(w, cx);
                self.run(Cmd::SetDpi(change), cx);
            }
            return;
        }
        if matches!(&op, Applications(draft) if !draft.dirty()) {
            return;
        }
        if let Automatic(draft) = &op
            && !draft.can_save(&self.session)
        {
            return;
        }
        if matches!(&op, Stick(draft) if !draft.can_save(&self.session)) {
            return;
        }
        let name = self.draft_name.read(cx).value().trim().to_owned();
        if self.name_error(&op, &name).is_some() || self.unchanged_name(&op, &name) {
            return;
        }
        self.close_op(w, cx);
        match op {
            Preferences { .. } => return,
            Applications(draft) => return self.save_applications(draft, cx),
            RenameDevice(id) => return self.save_preference(live::Preference::Name(id, name), cx),
            Automatic(draft) => return self.save_preference(live::Preference::Switching(draft), cx),
            Stick(draft) => return self.save_preference(live::Preference::Stick(draft), cx),
            AddModule => return self.add_module(name, w, cx),
            DeleteModule => return self.write_module(true, w, cx),
            DiscardModule => return self.load_modules(true, w, cx),
            _ => {}
        }
        let Some(live) = &mut self.live else { return };
        let s = &mut self.session;
        match op {
            AddProfile | CopyProfile => live.docs.add(s, name, op == CopyProfile),
            DeleteProfile => self.persist(true, cx),
            RemoveBinding(entry) => self.remove_binding(&entry, cx),
            ManageNative
            | NativeDrafts
            | CompareMouse(_)
            | Brightness(..)
            | PadLighting(_)
            | PadBacklight(_)
            | PadApplied(_)
            | LightingPreview(..)
            | ReviewLighting(_)
            | LightingApplied(_)
            | LightingComparison(..)
            | MouseCopies(_) => (),
            CreateNative => {
                if s.can_create_slot() {
                    self.run(Cmd::Create, cx)
                }
            }
            RenameNative => {
                let slot = s.native_number().unwrap();
                self.run(Cmd::Rename { slot, name }, cx);
            }
            DeleteNative => {
                if s.can_delete_slot() {
                    let n = s.native_number().unwrap();
                    self.run(Cmd::Delete(n), cx)
                }
            }
            Discard => {
                live.docs.discard(s);
                self.refresh(w, cx);
            }
            Quit(_) => cx.quit(),
            Error(_) | SyncFailed(_) | Layers | Profiles | ApiUrls(_) | Bindings(_) | Directions(_) | CenterKey
            | Via(_) | TartarusKeymaps | ReadingKeymaps(_) | TartarusSticks(_) | StickMonitor(_) => (),
            _ => {
                if let Err(e) = live.docs.edit_layer(s, op, name) {
                    self.modal = Some(Error(e));
                }
            }
        }
        cx.notify();
    }

    pub fn activation_button(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = self.theme;
        let retry = self.live.as_ref().is_some_and(|l| l.docs.sync_failed(self.session.profile));
        let hint = if retry {
            "Relire le profil enregistré sans changer de profil actif"
        } else if self.live.is_some() {
            "Charger et activer le profil enregistré dans Neuron"
        } else {
            "Simuler l’activation de ce profil Neuron"
        };
        button("activate-profile", hint, cx, |s, _, cx| s.activate_profile(cx))
            .h(px(33.))
            .px(px(13.))
            .bg(rgb(t.raised))
            .hover(move |d| d.bg(rgb(t.hover)))
            .tooltip(move |w, cx| Tooltip::new(hint).build(w, cx))
            .child(bold(if retry { "Réessayer" } else { "Activer" }, 13., t.text))
    }
    pub fn editor_bar(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let i = self.session.profile;
        let live = self.live.as_ref().unwrap();
        let docs = &live.docs;
        if self.via_mode() {
            return row();
        }
        if self.session.native {
            return self.native_bar(cx);
        }
        if self.session.profiles.is_empty() {
            return row();
        }
        let dirty = self.dirty(i);
        let mut bar = row().gap(px(4.));
        for (id, name, redo) in [("undo-2", "Annuler   ⌘Z", false), ("redo-2", "Rétablir   ⇧⌘Z", true)] {
            bar = bar.child(if docs.can_undo(i, redo) {
                tool(id, name, t, cx, move |s, _, cx| s.undo(redo, cx)).into_any_element()
            } else {
                row().justify_center().size(px(32.)).opacity(0.38).child(icon(id, 16., t.dim)).into_any_element()
            });
        }
        let retry = docs.sync_failed(i);
        let state = if live.host == HostStatus::NeedsAccess {
            button("routing-access", "Autoriser Neuron dans Accessibilité", cx, |_, _, cx| {
                cx.open_url("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility");
            })
            .h(px(32.))
            .px(px(6.))
            .gap(px(5.))
            .bg(rgb(t.raised))
            .hover(move |d| d.bg(rgb(t.hover)))
            .child(icon("lock", 14., t.text))
            .child(bold("Accès requis", 12., t.text))
            .tooltip(|w, cx| {
                Tooltip::new("Les assignations sont inactives. Autorise Neuron dans Accessibilité.").build(w, cx)
            })
            .into_any_element()
        } else {
            let (status, hint) = match live.host {
                HostStatus::Interrupted => {
                    ("Pause de sécurité", "Vérifie les accès de Neuron et relance le test en bas à gauche.")
                }
                HostStatus::Paused => ("En pause", "Reprends le routage en bas à gauche."),
                HostStatus::Unavailable => ("Hors ligne", "Le moteur est indisponible. Relance Neuron."),
                HostStatus::Failed => ("Erreur", "Le routage a échoué. Vérifie le menu de Neuron."),
                _ if dirty => ("Brouillon", "Enregistre le profil pour appliquer tes modifications.   ⌘S"),
                _ if retry || live.host == HostStatus::Unknown => {
                    ("À vérifier", "État du moteur inconnu. Actualise avec ⌘R.")
                }
                _ if docs.active(i) => ("Profil actif", "Enregistrer met à jour le profil actif dans Neuron."),
                _ => ("Aperçu", "Active ce profil pour utiliser ses assignations dans Neuron."),
            };
            let running = live.host == HostStatus::Active && docs.active(i) && !dirty && !retry;
            row()
                .w(px(89.))
                .gap(px(7.))
                .id("profile-state")
                .test_support()
                .tooltip(move |w, cx| Tooltip::new(hint).build(w, cx))
                .child(dot(if running {
                    t.green
                } else if dirty || retry {
                    t.accent
                } else {
                    t.dim
                }))
                .child(text(status, 12., t.sub))
                .into_any_element()
        };
        let save = button("save", "Enregistrer le profil", cx, |s, _, cx| s.persist(false, cx))
            .tooltip(|w, cx| Tooltip::new("Enregistrer ce profil   ⌘S").build(w, cx))
            .px(px(14.))
            .h(px(33.))
            .bg(rgb(if dirty { t.text } else { t.raised }))
            .when(!dirty, |d| d.cursor_default())
            .when(dirty, |d| d.hover(|h| h.opacity(0.88)))
            .child(bold("Enregistrer", 13., if dirty { t.bg } else { t.dim }));
        bar.child(div().mx(px(10.)).w(px(1.)).h(px(16.)).bg(rgb(t.stroke))).child(state).when_else(
            !dirty && (retry || !docs.active(i)),
            |d| d.child(self.activation_button(cx)),
            |d| d.child(save),
        )
    }
    pub fn editor_dialog(&self, cx: &Context<Self>) -> Div {
        // Keep the interaction guard during refresh without flashing a modal over the editor.
        if self.refreshing_modules() {
            return div().absolute().size_full().occlude();
        }
        let t = self.theme;
        let s = &self.session;
        let mut shade = div().id("edit-shade").absolute().size_full().occlude().bg(rgba(0x040608a8));
        if !self.is_saving() {
            shade = shade.on_click(cx.listener(|s, _, w, cx| s.close_op(w, cx)));
        }
        let frame = row().absolute().size_full().justify_center().child(shade);
        let mut panel = col()
            .occlude()
            .w(px(414.))
            .bg(rgb(t.panel))
            .border_1()
            .border_color(rgb(t.stroke))
            .rounded(px(15.))
            .p(px(22.))
            .gap(px(14.))
            .shadow_lg();
        let Some(op) = &self.modal else {
            return frame.child(panel.child(bold(
                self.live.as_ref().and_then(|l| l.pending).unwrap_or("Écriture du profil…"),
                15.,
                t.text,
            )));
        };
        let mut title = row().gap(px(12.)).child(bold(op.title(), 18., t.text)).child(gap());
        if let Brightness(target, state) | LightingPreview(target, state) = op {
            title = title.child(self.lighting_tabs(target, state, cx));
        } else if let LightingComparison(target, data) = op {
            title = title.child(self.lighting_tabs(target, &brightness::State::Ready(*data), cx));
        }
        panel = panel.child(title.child(tool("x", "Fermer", t, cx, Self::close_op)));
        if let LightingComparison(target, data) = op {
            return frame.child(panel.w(px(778.)).child(self.lighting_comparison(target, *data, cx)));
        }
        if let ReviewLighting(review) = op {
            return frame.child(panel.w(px(716.)).child(self.light_review_panel(review, cx)));
        }
        if let LightingApplied(target) = op {
            return frame.child(panel.child(self.lighting_done(target, cx)));
        }
        if let PadBacklight(review) = op {
            return frame.child(panel.w(px(570.)).child(self.pad_review_panel(review, cx)));
        }
        if let PadApplied(edit) = op {
            return frame.child(panel.child(self.pad_applied_panel(edit, cx)));
        }
        if let PadLighting(id) = op {
            return frame.child(panel.w(px(832.)).child(self.pad_lighting(id, cx)));
        }
        if let LightingPreview(target, _) = op {
            return frame.child(panel.w(px(778.)).child(self.lighting_preview(target, cx)));
        }
        if let MouseSetting(edit) = op {
            return frame.child(panel.w(px(680.)).child(self.mouse_panel(edit, cx)));
        }
        if let Brightness(target, state) = op {
            return frame.child(panel.w(px(778.)).child(self.brightness_panel(target, state, cx)));
        }
        if let Polling(target, hz) = op {
            return frame.child(panel.child(self.polling_panel(target, *hz, cx)));
        }
        if let MouseCopies(data) = op {
            return frame.child(panel.w(px(570.)).child(self.mouse_copies_panel(data, cx)));
        }
        if let CompareMouse(data) = op {
            return frame.child(panel.w(px(760.)).child(self.mouse_comparison_panel(data, cx)));
        }
        if let Presets(draft) = op {
            return frame.child(panel.w(px(540.)).child(self.preset_panel(draft, cx)));
        }
        if matches!(op, ReadingPresets(_)) {
            return frame.child(panel.child(text("Lecture du profil sur la souris…", 13., t.sub)));
        }
        if let PresetsSaved(slot) = op {
            return frame.child(panel.child(text(format!("Profil {slot} · Les paliers ont été enregistrés et relus. La sensibilité en cours peut rester différente jusqu’au prochain changement de profil."),13.,t.sub))
                .child(button("close-presets","Fermer",cx,Self::close_op).h(px(35.)).bg(rgb(t.text)).child(bold("Fermer",13.,t.bg))));
        }
        if let Preferences { cursor, .. } = op {
            return frame.child(
                panel
                    .w(px(448.))
                    .child(self.preferences_panel(*cursor, cx))
                    .when(self.is_saving(), |p| p.child(div().absolute().inset_0().occlude())),
            );
        }
        if matches!(op, NativeDrafts) {
            return frame.child(panel.w(px(520.)).child(self.native_drafts_panel(cx)));
        }
        if let ApiUrls(list) = op {
            return frame.child(panel.w(px(708.)).child(self.api_panel(list, cx)));
        }
        if let Bindings(list) = op {
            return frame.child(panel.w(px(654.)).child(self.bindings_panel(list, cx)));
        }
        if let Directions(draft) = op {
            return frame.child(panel.w(px(686.)).child(self.directions_panel(draft, cx)));
        }
        if matches!(op, CenterKey) {
            return frame.child(panel.w(px(686.)).child(self.center_keyboard(cx)));
        }
        if matches!(op, TartarusKeymaps | ReadingKeymaps(_) | EditStick(_)) {
            let contents = self
                .keymaps_panel(cx)
                .relative()
                .when(matches!(op, ReadingKeymaps(_)), |d| d.child(div().absolute().inset_0().occlude()));
            return frame.child(panel.w(px(686.)).child(contents));
        }
        if let StickMonitor(monitor) = op {
            return frame.child(
                panel
                    .w(px(468.))
                    .child(bold(s.unit().name.clone(), 13., t.sub).truncate())
                    .child(monitor.clone())
                    .child(line(t))
                    .child(self.back_to_keymaps(cx)),
            );
        }
        if let Via(data) = op {
            return frame.child(panel.w(px(846.)).child(self.via_panel(data, cx)));
        }
        if let TartarusSticks(data) = op {
            return frame.child(panel.w(px(570.)).child(self.sticks_panel(data, cx)));
        }
        if matches!(op, ManageNative | Profiles | Layers) {
            let mut items = vec![];
            let label = if *op == ManageNative {
                if s.can_create_slot() {
                    items.push(("plus", CreateNative));
                }
                items.push(("pen-line", RenameNative));
                if let Some(target) = s.target()
                    && s.native_count() > 0
                {
                    items.push(("undo-2", DiscardNative { target, from_list: false }));
                }
                if s.can_delete_slot() {
                    items.push(("trash", DeleteNative));
                }
                if let Some(p) = s.native_profiles() {
                    format!("{}   ·   {} / {} profils", s.native_name(), p.slots.len(), p.capacity)
                } else {
                    format!("{}   ·   {}", s.unit().name, s.native_name())
                }
            } else if *op == Profiles {
                items.extend([("pen-line", RenameProfile), ("copy", CopyProfile)]);
                if self.dirty(s.profile) {
                    items.push(("undo-2", Discard));
                }
                if !self.live.as_ref().unwrap().docs.active(s.profile) {
                    items.push(("trash", DeleteProfile));
                }
                s.profile().name.clone()
            } else {
                items.extend([("plus", AddLayer), ("pen-line", RenameLayer), ("copy", CopyLayer)]);
                if s.layer != 0 {
                    items.push(("trash", DeleteLayer));
                }
                format!("{}   /   {}", s.profile().name, s.profile().layers[s.layer].name)
            };
            panel = panel.child(text(label, 13., t.sub).truncate()).child(line(t));
            let mut actions = col().gap(px(3.));
            if *op == ManageNative
                && let Some(b) = self.preset_button(s.native_number(), cx)
            {
                actions = actions.child(b);
                actions = actions.children(self.mouse_comparison_button(cx)).children(self.mouse_copies_button(cx));
            }
            if *op == Profiles && !s.native {
                actions = actions.child(
                    button("profile-bindings", "Affectations du profil", cx, Self::open_bindings)
                        .justify_start()
                        .gap(px(12.))
                        .px(px(10.))
                        .h(px(39.))
                        .hover(move |d| d.bg(rgb(t.raised)))
                        .child(icon("list", 16., t.text))
                        .child(bold("Affectations du profil", 13., t.text)),
                );
            }
            if *op == Profiles
                && let Some(live) = &self.live
                && live.reader.is_some()
                && s.saved_profiles.contains_key(live.docs.id(s.profile))
            {
                actions = actions.child(
                    button("link-applications", "Applications liées", cx, Self::open_applications)
                        .justify_start()
                        .gap(px(12.))
                        .px(px(10.))
                        .h(px(39.))
                        .hover(move |d| d.bg(rgb(t.raised)))
                        .child(icon("app-window", 16., t.text))
                        .child(bold("Applications liées", 13., t.text)),
                );
            }
            for (id, action) in items {
                let color =
                    if matches!(action, DeleteNative | DiscardNative { .. } | DeleteLayer | DeleteProfile | Discard) {
                        t.accent
                    } else {
                        t.text
                    };
                let title = action.title();
                actions = actions.child(
                    button(format!("op-{id}"), title, cx, move |s, w, cx| s.open_op(action.clone(), w, cx))
                        .justify_start()
                        .gap(px(12.))
                        .px(px(10.))
                        .h(px(39.))
                        .hover(move |d| d.bg(rgb(t.raised)))
                        .child(icon(id, 16., color))
                        .child(bold(title, 13., color)),
                );
            }
            panel = panel.child(actions);
            if *op == ManageNative
                && let Some(p) = s.native_profiles()
            {
                let help = if !s.unit().reading.as_ref().unwrap().mouse {
                    "Ce pavé conserve ses profils fixes."
                } else if s.native_count() > 0 {
                    "Écris ou abandonne le brouillon avant de supprimer ce profil."
                } else if p.active == p.shown().number {
                    "Active un autre profil avant de supprimer celui-ci."
                } else if !s.can_create_slot() {
                    "Tous les emplacements sont occupés."
                } else {
                    "Les profils sont stockés sur la souris. Seul leur nom est local."
                };
                panel = panel.child(text(help, 12., t.dim));
            }
            return frame.child(panel);
        }
        let name = self.draft_name.read(cx).value();
        let error = self.name_error(op, name.trim());
        let mut enabled = error.is_none() && !self.unchanged_name(op, name.trim());
        let (confirm, detail) = match op {
            Sensitivity(draft) if !draft.available(s) => {
                enabled = false;
                ("Appliquer", "La souris ou ses réglages ont changé. Rouvre le réglage de sensibilité.".into())
            }
            Sensitivity(draft) => {
                let r = s.unit().reading.as_ref().unwrap();
                enabled = draft.change(s, cx).is_some();
                let target = format!("{} · {}", s.unit().name, r.active_name().unwrap_or_default());
                panel = panel
                    .child(bold(target, 13., t.sub).truncate())
                    .when_some(r.dpi_table(t), |panel, table| panel.child(table).child(line(t)))
                    .child(draft.axes.fields(t, cx, |studio| match &mut studio.modal {
                        Some(Op::Sensitivity(draft)) => Some(&mut draft.axes),
                        _ => None,
                    }))
                    .child(hardware::dpi_hint(
                        t,
                        draft.axes.invalid_axes(None, cx).unwrap_or_default(),
                        "La souris peut indiquer d’autres valeurs.",
                    ));
                ("Appliquer", "Ce réglage est temporaire. Un changement de palier ou de profil, ou la fin d’un maintien des DPI, peut rétablir la valeur enregistrée.".into())
            }
            Applications(draft) => {
                enabled = draft.dirty();
                panel = panel.w(px(484.)).child(self.applications_panel(draft, cx));
                ("Enregistrer", draft.hint().into())
            }
            Stick(draft) => {
                enabled = draft.can_save(s);
                panel = panel.w(px(724.)).child(self.stick_panel(draft, cx));
                ("Enregistrer", draft.hint(s).into())
            }
            Automatic(draft) if !draft.available(s) => {
                enabled = false;
                ("Enregistrer", "Sélectionne à nouveau l’appareil.".into())
            }
            Automatic(draft) => {
                enabled = draft.can_save(s);
                panel = panel.w(px(546.)).child(self.switching_panel(draft, cx));
                ("Enregistrer", draft.hint(s, self.live.is_none()).into())
            }
            RenameDevice(id) => {
                let saved = s.device_names.contains_key(&id.0);
                let device = s.units.iter().find(|u| u.id == *id).map(|u| u.name.clone()).unwrap_or_default();
                panel = panel.child(bold(device, 13., t.sub).truncate()).child(name_input(
                    "draft-name",
                    &self.draft_name,
                    "Nom de l’appareil",
                ));
                let help = if saved {
                    "Vide le champ pour rétablir le nom du modèle."
                } else if self.live.is_none() {
                    "Mode démo · Ce nom reste en mémoire."
                } else {
                    "Ce nom s’affiche uniquement dans Neuron sur ce Mac."
                };
                (if saved && name.trim().is_empty() { "Rétablir" } else { "Enregistrer" }, error.unwrap_or(help).into())
            }
            CreateNative => (
                "Créer sur l’appareil",
                format!(
                    "Créer un profil sur {} ? Tu pourras le configurer dans le premier emplacement libre avant de l’activer.",
                    s.unit().name
                ),
            ),
            DeleteNative => (
                "Supprimer",
                format!(
                    "Supprimer définitivement « {} » de {} ? Une copie des boutons sera conservée sur ce Mac.",
                    s.native_name(),
                    s.unit().name
                ),
            ),
            SaveNative(review) if !review.matches(s) => {
                enabled = false;
                ("Écrire", "La cible ou le brouillon a changé. Annule et vérifie les modifications.".into())
            }
            SaveNative(review) => {
                let valid = !s.native_conflicts();
                enabled = !self.is_saving() && self.live.is_some() && valid;
                if s.draft().is_some_and(|d| d.removes_click()) && s.unit().reading.as_ref().unwrap().mouse {
                    panel = panel.child(bold(
                        "Le bouton gauche ne fera plus de clic principal. Vérifie que tu peux encore cliquer.",
                        13.,
                        t.accent,
                    ));
                }
                panel = panel.w(px(562.)).child(self.native_draft_details(&review.target, cx));
                let count = s.native_count();
                let noun = if count == 1 { "modification" } else { "modifications" };
                (
                    "Écrire",
                    if !valid {
                        "Une affectation a changé ou n’a pas pu être lue. Retire la ligne concernée ou annule et actualise avec ⌘R.".into()
                    } else {
                        format!(
                            "Écrire {count} {noun} ? Les affectations actuelles seront sauvegardées sur ce Mac avant l’écriture."
                        )
                    },
                )
            }
            DiscardNative { target, .. } => {
                panel = panel.w(px(562.)).child(self.native_draft_details(target, cx));
                (
                    "Abandonner le brouillon",
                    "L’abandon efface ces modifications sans toucher à la mémoire de l’appareil.".into(),
                )
            }
            RemoveBinding(entry) => {
                panel = panel.child(entry.summary(&s.profile().name, t));
                ("Retirer du brouillon", "Utilise ⌘Z pour annuler et ⌘S pour enregistrer le profil.".into())
            }
            DeleteProfile => ("Supprimer", format!("Supprimer définitivement le profil « {} » ?", s.profile().name)),
            DeleteLayer => (
                "Supprimer",
                format!(
                    "Retirer « {} » et ses actions du profil « {} » ?",
                    s.profile().layers[s.layer].name,
                    s.profile().name
                ),
            ),
            Discard => (
                "Abandonner",
                format!("Abandonner le brouillon de « {} » ? Les modifications seront perdues.", s.profile().name),
            ),
            DeleteModule => (
                "Supprimer",
                format!(
                    "Supprimer définitivement « {}.js » et son brouillon ? Les actions qui l’appellent ne fonctionneront plus.",
                    self.modules.name()
                ),
            ),
            DiscardModule => (
                "Abandonner",
                format!(
                    "Abandonner les modifications de « {}.js » ? Les autres brouillons seront conservés.",
                    self.modules.name()
                ),
            ),
            Quit(_) => ("Quitter sans enregistrer", "Tous les brouillons non enregistrés seront perdus.".into()),
            Error(e) => ("Fermer", e.clone()),
            SyncFailed(e) => {
                ("Fermer", format!("{e} Clique ensuite sur « Réessayer » pour vérifier la synchronisation."))
            }
            _ => {
                panel = panel.child(name_input("draft-name", &self.draft_name, "Nom"));
                let label = match op {
                    CopyLayer | CopyProfile => "Dupliquer",
                    RenameNative | RenameLayer | RenameProfile => "Renommer",
                    _ => "Créer",
                };
                let help = if *op == AddModule {
                    "Sans extension .js. Le fichier sera créé à l’enregistrement."
                } else if *op == RenameNative {
                    "Ce nom est enregistré sur ce Mac."
                } else {
                    "Les modifications restent en brouillon jusqu’à l’enregistrement du profil."
                };
                (label, error.unwrap_or(help).into())
            }
        };
        panel = panel.child(
            text(detail, 13., if error.is_some() && !name.is_empty() { t.accent } else { t.sub }).line_height(px(19.)),
        );
        let mut footer = row().justify_end().gap(px(8.));
        if !matches!(op, Error(_) | SyncFailed(_)) {
            footer = footer.child(
                button("cancel-op", "Annuler", cx, Self::close_op)
                    .h(px(35.))
                    .px(px(13.))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .child(bold("Annuler", 13., t.sub)),
            );
        }
        let destructive = matches!(
            op,
            DeleteModule
                | DiscardModule
                | DeleteNative
                | DiscardNative { .. }
                | DeleteLayer
                | DeleteProfile
                | Quit(_)
                | Discard
                | RemoveBinding(_)
        );
        frame.child(
            panel.child(
                footer.child(
                    button("confirm-op", confirm, cx, Self::confirm_op)
                        .h(px(35.))
                        .px(px(14.))
                        .bg(rgb(if destructive { t.accent } else { t.text }))
                        .when(!enabled, |d| d.opacity(0.4).cursor_default())
                        .when(enabled, |d| d.hover(|h| h.opacity(0.88)))
                        .child(bold(confirm, 13., t.bg)),
                ),
            ),
        )
    }
}
