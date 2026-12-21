//! Live controls target the physical device. Choosing a slot for editing is
//! independent of switching the slot in use. Only explicit actions call run.
use super::*;
use editor::Op;
use gpui_kit::base::TestSupportExt;
use gpui_kit::component::input::Input;
use neuron_core::{DeviceId, DpiStep};
use neuron_io::DpiChange;
use neuron_runtime::{HardwareCommand as Cmd, Inventory};

/// Shared by the live sensitivity, saved stage and onboard clutch editors. Each caller
/// validates the pair against its own device command before applying it.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct DpiAxes {
    pub x: Entity<InputState>,
    pub(super) y: Option<Entity<InputState>>,
    // Keep the text, including incomplete edits, only for reversing a link in this form.
    before_link: Option<(SharedString, SharedString)>,
}

impl DpiAxes {
    pub fn new((x, y): (u16, u16), w: &mut Window, cx: &mut Context<Studio>) -> Self {
        Self {
            x: Studio::editor_field(x, w, cx),
            y: (x != y).then(|| Studio::editor_field(y, w, cx)),
            before_link: None,
        }
    }

    fn parsed(&self, cx: &App) -> (Option<u16>, Option<u16>) {
        let x = Studio::read_dpi(&self.x, cx);
        let y = self.y.as_ref().map_or(x, |field| Studio::read_dpi(field, cx));
        (x, y)
    }

    pub fn values(&self, cx: &App) -> Option<(u16, u16)> {
        let (x, y) = self.parsed(cx);
        x.zip(y)
    }

    // Hints only. Live changes write both axes, while a saved stage can keep
    // either axis unchanged, even when linking X and Y changes just one.
    pub(super) fn invalid_axes(&self, saved: Option<(u16, u16)>, cx: &App) -> Option<&'static str> {
        let (x, y) = self.parsed(cx);
        let valid = |value: Option<u16>, old| {
            value.is_some_and(|n| Some(n) == old || ((100..=30_000).contains(&n) && n.is_multiple_of(50)))
        };
        match (valid(x, saved.map(|a| a.0)), valid(y, saved.map(|a| a.1))) {
            (true, true) => None,
            (false, true) => Some("X"),
            (true, false) if self.y.is_none() => Some("Y copié depuis X"),
            (true, false) => Some("Y"),
            (false, false) => Some("X et Y"),
        }
    }

    pub(super) fn restorable_y(&self, cx: &App) -> Option<SharedString> {
        let (x, y) = self.before_link.as_ref()?;
        (*x == self.x.read(cx).value()).then(|| y.clone())
    }

    pub(super) fn toggle(&mut self, w: &mut Window, cx: &mut Context<Studio>) {
        let field = if let Some(y) = self.y.take() {
            let x = self.x.read(cx).value();
            let y = y.read(cx).value();
            self.before_link = (x != y).then_some((x, y));
            &self.x
        } else {
            let draft = self.restorable_y(cx).unwrap_or_else(|| self.x.read(cx).value());
            self.before_link = None;
            self.y.insert(Studio::editor_field(draft, w, cx))
        };
        field.update(cx, |f, cx| {
            f.focus(w, cx);
            f.select_all(w, cx);
        });
    }

    pub fn fields(&self, t: Palette, cx: &Context<Studio>, axes: fn(&mut Studio) -> Option<&mut Self>) -> Div {
        let field = |f, label| div().w(px(84.)).child(Input::new(f).aria_label(label));
        let mut fields = row().gap(px(8.));
        let label = if let Some(y) = &self.y {
            fields = fields
                .child(bold("X", 13., t.sub))
                .child(field(&self.x, "DPI X"))
                .child(bold("Y", 13., t.sub))
                .child(field(y, "DPI Y"));
            "Lier Y à X"
        } else {
            fields = fields.child(field(&self.x, "DPI X et Y"));
            "Séparer X et Y"
        };
        fields.child(bold("DPI", 13., t.sub)).child(gap()).child(
            button("dpi-axes", label, cx, move |studio, w, cx| {
                if let Some(axes) = axes(studio) {
                    axes.toggle(w, cx);
                }
            })
            .h(px(32.))
            .px(px(10.))
            .bg(rgb(t.raised))
            .hover(move |h| h.bg(rgb(t.hover)))
            .child(bold(label, 13., t.text)),
        )
    }
}

pub(super) fn dpi_hint(t: Palette, invalid: &str, note: &'static str) -> Div {
    col()
        .when(!invalid.is_empty(), |d| {
            let message = format!("À corriger · {invalid}");
            d.child(bold(message.clone(), 13., t.accent).id("dpi-error").test_support().aria_label(message))
        })
        .child(text("Saisie dans Neuron · 100 à 30 000 DPI par pas de 50.", 13., t.sub))
        .child(text(note, 13., t.sub))
}

#[derive(Clone, PartialEq, Eq)]
pub struct Sensitivity {
    id: DeviceId,
    profile: u8,
    stage: u8,
    before: (u16, u16),
    pub axes: DpiAxes,
}

impl Sensitivity {
    pub fn available(&self, s: &Session) -> bool {
        s.units.get(s.slot).is_some_and(|unit| {
            unit.id == self.id
                && unit.identified
                && unit.reading.as_ref().and_then(live::Reading::editable_dpi)
                    == Some((self.profile, self.stage, self.before))
        })
    }

    pub fn change(&self, s: &Session, cx: &App) -> Option<DpiChange> {
        if !self.available(s) {
            return None;
        }
        let after = self.axes.values(cx)?;
        let change = DpiChange { profile: self.profile, stage: self.stage, before: self.before, after };
        change.valid().then_some(change)
    }
}

impl live::Reading {
    pub fn choices(&self) -> Vec<(u8, &str)> {
        if let Some(p) = &self.razer {
            p.slots.iter().map(|slot| (slot.number, slot.name.as_str())).collect()
        } else {
            self.layers.iter().enumerate().map(|(i, l)| (i as u8 + 1, l.0.as_str())).collect()
        }
    }
    pub fn active_name(&self) -> Option<&str> {
        let n = self.active?;
        if let Some(p) = &self.razer {
            p.slots.iter().find(|slot| slot.number == n).map(|slot| slot.name.as_str())
        } else {
            self.layers.get(usize::from(n.checked_sub(1)?)).map(|l| l.0.as_str())
        }
    }
    pub fn status_parts(&self) -> Vec<String> {
        if self.status != live::State::Ready {
            return self.stats.clone();
        }
        let mut parts = Vec::new();
        if let Some(active) = self.active_name() {
            let state = if self.razer.is_some() { "Actif" } else { "Active" };
            parts.push(format!("{state} · {active}"));
        }
        if let Some(maps) = &self.keymaps {
            parts.push(format!("Disposition {}", maps.active));
        }
        if let Some(dpi) = self.dpi {
            parts.push(self.dpi_label(dpi));
        }
        parts.extend_from_slice(&self.stats);
        parts
    }
    pub fn adjustable_dpi(&self) -> Option<u16> {
        self.dpi.filter(|_| self.editable_dpi().is_some() || self.can_step(DpiStep::Up) || self.can_step(DpiStep::Down))
    }
    pub fn dpi_label(&self, dpi: u16) -> String {
        match self.live_dpi_y {
            Some(y) if y != dpi => format!("{dpi} × {y} DPI"),
            _ => format!("{dpi} DPI"),
        }
    }
    // A temporary sensitivity can differ from the selected stage. Keep the
    // table read-only and show each axis only when the device supplied both.
    pub(super) fn dpi_table(&self, t: Palette) -> Option<Div> {
        let (_, active, _) = self.editable_dpi()?;
        if self.live_stage_y.len() != self.stages.len() || self.stages.len() > 5 {
            return None;
        }
        let split = self.stages != self.live_stage_y;
        let headings = col()
            .gap(px(4.))
            .w(px(52.))
            .child(text("Palier", 12., t.sub))
            .child(text(if split { "DPI X" } else { "DPI" }, 13., t.sub))
            .when(split, |d| d.child(text("DPI Y", 13., t.sub)));
        let mut table = row().gap(px(3.)).child(headings);
        for (i, (&x, &y)) in self.stages.iter().zip(&self.live_stage_y).enumerate() {
            let number = i + 1;
            let selected = number == usize::from(active);
            let state = if selected { " actif" } else { "" };
            let value = if split { format!("X {x}, Y {y}") } else { x.to_string() };
            let ink = if selected { t.green } else { t.text };
            table = table.child(
                col()
                    .id(("dpi-stage", number))
                    .test_support()
                    .aria_label(format!("Palier {number}{state} · {value} DPI"))
                    .flex_1()
                    .items_center()
                    .gap(px(4.))
                    .py(px(6.))
                    .rounded(px(7.))
                    .when(selected, |d| d.bg(rgb(t.raised)))
                    .child(row().gap(px(5.)).when(selected, |d| d.child(dot(t.green))).child(bold(
                        number.to_string(),
                        12.,
                        if selected { ink } else { t.sub },
                    )))
                    .child(bold(x.to_string(), 13., ink))
                    .when(split, |d| d.child(bold(y.to_string(), 13., ink))),
            );
        }
        Some(table)
    }

    fn demo_stage(&mut self, index: usize) {
        self.dpi = self.stages.get(index).copied();
        self.live_dpi_y = self.live_stage_y.get(index).copied().or(self.dpi);
    }

    pub(super) fn editable_dpi(&self) -> Option<(u8, u8, (u16, u16))> {
        let stage = self.stage?;
        if self.bluetooth
            || !self.mouse
            || self.status != live::State::Ready
            || self.active_name().is_none()
            || !(1..=self.stages.len()).contains(&usize::from(stage))
        {
            return None;
        }
        Some((self.active?, stage, (self.dpi?, self.live_dpi_y?)))
    }
    pub fn can_step(&self, step: DpiStep) -> bool {
        if self.bluetooth || !self.mouse || self.status != live::State::Ready {
            return false;
        }
        self.stage.is_some_and(|n| match step {
            DpiStep::Up => n > 0 && (n as usize) < self.stages.len(),
            DpiStep::Down => n > 1 && (n as usize) <= self.stages.len(),
            DpiStep::Cycle => false,
        })
    }
}

impl Session {
    pub fn can_create_slot(&self) -> bool {
        self.device_ready()
            && self
                .unit()
                .reading
                .as_ref()
                .is_some_and(|r| r.mouse && r.razer.as_ref().is_some_and(|p| p.slots.len() < p.capacity as usize))
    }
    pub fn can_delete_slot(&self) -> bool {
        self.device_ready()
            && self.native_count() == 0
            && self.unit().reading.as_ref().is_some_and(|r| {
                r.mouse
                    && r.razer.as_ref().is_some_and(|p| {
                        p.shown().number != p.active && p.slots.len() > 1 && (!r.bluetooth || p.shown().number != 1)
                    })
            })
    }
}

impl Studio {
    pub fn edit_dpi(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let unit = self.session.unit();
        let Some((profile, stage, before)) = unit.reading.as_ref().and_then(live::Reading::editable_dpi) else {
            return;
        };
        if !unit.identified || self.page != Page::Configure || self.is_saving() {
            return;
        }
        let axes = DpiAxes::new(before, w, cx);
        let x = axes.x.clone();
        self.open_op(Op::Sensitivity(Sensitivity { id: unit.id.clone(), profile, stage, before, axes }), w, cx);
        x.update(cx, |field, cx| {
            field.focus(w, cx);
            field.select_all(w, cx);
        });
    }

    pub fn activate(&mut self, to: u8, cx: &mut Context<Self>) {
        let Some(from) = self.session.unit().reading.as_ref().and_then(|r| r.active) else { return };
        if from != to {
            self.run(Cmd::Activate { from, to }, cx);
        }
    }
    pub fn run(&mut self, command: Cmd, cx: &mut Context<Self>) {
        if self.page != Page::Configure || self.is_saving() || !self.session.device_ready() {
            return;
        }
        if let Cmd::MouseSetting(edit) = &command
            && !self.can_apply_mouse(edit)
        {
            return;
        }
        if self.live.is_none() {
            let slot = self.session.slot;
            let r = self.session.units[slot].reading.as_mut().unwrap();
            match command {
                Cmd::Activate { to, .. } => {
                    r.active = Some(to);
                    if r.mouse
                        && let Some(i) = r.stage.and_then(|n| n.checked_sub(1))
                    {
                        r.demo_stage(usize::from(i));
                    }
                    if let Some(p) = &mut r.razer {
                        p.active = to;
                    }
                }
                Cmd::Dpi(step) if r.can_step(step) => {
                    let stage = r.stage.unwrap();
                    let n = if step == DpiStep::Up { stage + 1 } else { stage - 1 };
                    r.stage = Some(n);
                    r.demo_stage(n as usize - 1);
                }
                Cmd::MouseSetting(edit) => {
                    r.mouse_settings.insert(edit.setting, edit.after);
                }
                Cmd::Polling(_, hz) => {
                    r.polling_hz = Some(hz);
                    if let Some(item) = r.stats.iter_mut().find(|s| s.ends_with(" Hz")) {
                        *item = format!("{hz} Hz");
                    }
                }
                Cmd::SavePresets(target, edit) => {
                    if let Some(p) =
                        r.razer.as_mut().and_then(|p| p.slots.iter_mut().find(|p| p.number == target.profile))
                    {
                        p.demo_presets = Some(edit.after().clone());
                    }
                }
                Cmd::SetDpi(change) => {
                    // The demo keeps the original presets when setting current sensitivity.
                    r.dpi = Some(change.after.0);
                    r.live_dpi_y = Some(change.after.1);
                }
                _ => {}
            }
            cx.notify();
            return;
        }
        let s = &self.session;
        let id = s.unit().id.clone();
        let address = s.unit().reading.as_ref().unwrap().address.clone();
        let Some(live) = &mut self.live else { return };
        let text = match command {
            Cmd::Activate { .. } => "Activation sur l’appareil…",
            Cmd::Dpi(_) => "Changement de palier DPI…",
            Cmd::SetStick(_) => "Sauvegarde et modification du Tartarus… Ne débranche pas le pavé.",
            Cmd::SetDpi(_) => "Réglage de la sensibilité…",
            Cmd::PadLighting(_) => "Application et vérification de l’éclairage… Garde le pavé connecté.",
            Cmd::LiveLighting(_) => "Application et vérification de l’éclairage… Garde la souris connectée.",
            Cmd::MouseSetting(_) => "Réglage et vérification de la souris…",
            Cmd::Polling(..) => "Réglage et vérification de la fréquence…",
            Cmd::SavePresets(..) => "Sauvegarde et écriture des paliers DPI… Ne débranche pas la souris.",
            Cmd::Create => "Création du profil sur l’appareil…",
            Cmd::Delete(_) => "Sauvegarde et suppression du profil…",
            Cmd::Rename { .. } => "Enregistrement du nom…",
            Cmd::Buttons { .. } | Cmd::Keys(_) => "Écriture sur l’appareil… Ne le débranche pas.",
        };
        #[cfg(test)]
        if live.reader.is_none() {
            live.test_command = Some(command);
            cx.notify();
            return;
        }
        let Some(reader) = live.reader.clone() else { return };
        live.docs.epoch += 1;
        live.pending = Some(text);
        let task = cx.background_spawn(async move {
            let result = reader.run_hardware(&id.0, &address, command.clone());
            // A failed write can be partial. Always read back the device, including
            // on error, retaining the original patches so retry remains checked.
            let inventory = reader.refresh_device(Some(&id.0));
            (id, command, result, inventory)
        });
        cx.spawn(async move |view, cx| {
            let (id, command, result, inventory) = task.await;
            let _ = view.update(cx, |studio, cx| {
                studio.complete_command(id, command, result, inventory, cx);
            });
        })
        .detach();
        cx.notify();
    }
    pub fn complete_command(
        &mut self,
        id: DeviceId,
        command: Cmd,
        result: Result<Option<u8>, String>,
        inventory: Inventory,
        cx: &mut Context<Self>,
    ) {
        let Some(live) = &mut self.live else { return };
        live.pending = None;
        let s = &mut self.session;
        let previous = s.slot;
        live.update(s, inventory);
        if let Some(tx) = &self.menu {
            let _ = tx.try_send(background::Event::Inventory);
        }
        if matches!(command, Cmd::Dpi(_)) && (result.is_err() || !s.device_ready() || s.unit().id != id) {
            self.switcher = None;
        }
        if previous != s.slot {
            self.device_scroll.scroll_to_item(s.slot);
        }
        if result.is_ok() {
            match command {
                Cmd::Keys(_) => {
                    s.drafts.remove(&(id.clone(), 0, None));
                }
                Cmd::Delete(slot) | Cmd::Buttons { slot, .. } => {
                    let map = if let Cmd::Buttons { keymap, .. } = command { keymap } else { None };
                    s.drafts.remove(&(id.clone(), slot, map));
                    if let Some(unit) = s.units.iter_mut().find(|u| u.id == id)
                        && let Some(p) = unit.reading.as_mut().and_then(|r| r.razer.as_mut())
                        && slot != p.active
                        && let Some(slot) = p.slots.iter_mut().find(|p| p.number == slot)
                    {
                        for (_, layer) in &mut slot.layers {
                            layer.clear();
                        }
                        slot.mappings.clear();
                        slot.state = razer::Load::Unread;
                    }
                }
                _ => {}
            }
        }
        match result {
            Err(e) => self.modal = Some(Op::Error(e)),
            Ok(Some(number)) => {
                if let Some(index) = s.native_profiles().and_then(|p| p.slots.iter().position(|v| v.number == number)) {
                    s.units[s.slot].native_layer = 0;
                    self.select_native_profile(index, cx);
                } else {
                    self.modal = Some(Op::Error(format!("Le profil {number} a été créé. Actualise pour le relire.")));
                }
            }
            Ok(None) if let Cmd::PadLighting(edit) = command => self.modal = Some(Op::PadApplied(*edit)),
            Ok(None) if let Cmd::LiveLighting(edit) = command => self.modal = Some(self.lighting.applied(&edit)),
            Ok(None) if let Cmd::SavePresets(target, _) = command => {
                self.modal = Some(Op::PresetsSaved(target.profile));
            }
            Ok(None) if matches!(command, Cmd::SetStick(_)) && s.device_ready() && s.unit().id == id => {
                self.modal = Some(Op::TartarusKeymaps);
            }
            Ok(None) => {}
        }
        self.load_preview(cx);
        cx.notify();
    }

    pub fn device_title(&self, width: f32, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let s = &self.session;
        let unit = s.unit();
        let name = &unit.name;
        let mut title = row()
            .min_w_0()
            .gap(px(6.))
            .child(bold(name.to_owned(), if width < 920. { 18. } else { 21. }, t.text).min_w_0().truncate());
        let block = col().min_w_0().flex_1().gap(px(3.));
        let Some(r) = &unit.reading else { return block.child(title) };
        if self.page == Page::Configure
            && s.device_ready()
            && (r.active_name().is_some() || r.adjustable_dpi().is_some() || self.lighting_entry().is_some())
        {
            title = title.child(
                button("device-settings", "Réglages de l’appareil", cx, |studio, w, cx| {
                    studio.open_library(Library::DeviceSettings, w, cx)
                })
                .size(px(28.))
                .hover(move |d| d.bg(rgb(t.hover)))
                .tooltip(|w, cx| Tooltip::new("Réglages de l’appareil").build(w, cx))
                .child(icon("settings", 16., t.sub)),
            );
        } else if self.page == Page::Configure && unit.identified {
            title = title.child(
                button("rename-device", "Renommer l’appareil", cx, Self::rename_device)
                    .size(px(28.))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .tooltip(|w, cx| Tooltip::new("Renommer l’appareil").build(w, cx))
                    .child(icon("pen-line", 15., t.sub)),
            );
        }
        if let Some(target) = self.lighting_entry() {
            title = title.child(
                button_with_click("device-lighting", "Éclairage", cx, move |studio, event, w, cx| {
                    if event.click_count() == 1 {
                        studio.open_light_entry(&target, w, cx);
                    }
                })
                .size(px(28.))
                .hover(move |d| d.bg(rgb(t.hover)))
                .tooltip(|w, cx| Tooltip::new("Éclairage").build(w, cx))
                .child(icon("sun", 16., t.sub)),
            );
        }
        if self.page == Page::Configure && !r.urls.is_empty() {
            title = title.child(
                button("device-urls", "API locale · Stream Deck", cx, Self::open_api_urls)
                    .size(px(28.))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .tooltip(|w, cx| Tooltip::new("Copier une URL · API locale et Stream Deck").build(w, cx))
                    .child(icon("terminal", 16., t.sub)),
            );
        }
        let parts = r.status_parts();
        let detail = parts.join(" · ");
        // Keep only whole readings on the first line. The tooltip retains the full status.
        let mut status = row().min_w_0().flex_wrap().h(px(17.)).overflow_hidden();
        for (index, part) in parts.into_iter().enumerate() {
            status = status.child(if index == 0 {
                text(part, 12., t.sub).truncate().max_w_full()
            } else {
                text(format!(" · {part}"), 12., t.sub).whitespace_nowrap().flex_shrink_0()
            });
        }
        block.child(title).child(
            row()
                .gap(px(6.))
                .child(dot(if r.status == live::State::Ready { t.green } else { t.dim }).flex_shrink_0())
                .child(status)
                .id("device-summary")
                .tooltip(move |w, cx| Tooltip::new(detail.clone()).build(w, cx)),
        )
    }

    pub fn dpi_controls(&self, dpi: u16, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let r = self.session.unit().reading.as_ref().unwrap();
        let step = |id, icon_name, desc, step| {
            let enabled = r.can_step(step);
            button(id, desc, cx, move |s, _, cx| {
                if enabled {
                    s.run(Cmd::Dpi(step), cx)
                }
            })
            .size(px(30.))
            .when(enabled, |d| d.hover(move |h| h.bg(rgb(t.hover))))
            .when(!enabled, |d| d.opacity(0.35).cursor_default())
            .tooltip(move |w, cx| Tooltip::new(desc).build(w, cx))
            .child(icon(icon_name, 15., t.sub))
        };
        let value = bold(r.dpi_label(dpi), 13., t.text);
        let edit = self.session.unit().identified && r.editable_dpi().is_some();
        row().px(px(5.)).child(bold("Sensibilité", 13., t.sub)).child(gap()).child(
            row()
                .gap(px(3.))
                .bg(rgb(t.raised))
                .rounded(px(8.))
                .child(step("dpi-down", "minus", "Palier DPI précédent", DpiStep::Down))
                .child(if edit {
                    button("dpi-edit", "Régler la sensibilité", cx, Self::edit_dpi)
                        .h(px(30.))
                        .px(px(4.))
                        .gap(px(5.))
                        .hover(move |d| d.bg(rgb(t.hover)))
                        .child(value)
                        .child(icon("pen-line", 13., t.sub))
                        .into_any_element()
                } else {
                    value.into_any_element()
                })
                .child(step("dpi-up", "plus", "Palier DPI suivant", DpiStep::Up)),
        )
    }
}
