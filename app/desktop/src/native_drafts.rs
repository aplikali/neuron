//! Inspect pending edits by their original target, even when it is no longer active.
use super::*;
use gpui_kit::base::TestSupportExt;
use native::Target;

impl live::Reading {
    fn button_index(&self, pos: usize) -> Option<usize> {
        let buttons = &self.razer.as_ref()?.buttons;
        self.base.iter().position(|c| buttons.get(&c.id).copied().map(usize::from) == Some(pos))
    }
}

struct Destination<'a> {
    unit: usize,
    preview: Option<usize>,
    read: &'a live::Reading,
}

impl Destination<'_> {
    fn control(&self, (layer, pos): native::Location) -> Option<usize> {
        if let Some(profiles) = &self.read.razer {
            // Even before an inactive slot loads, its controls follow the model's order.
            profiles.slots.get(self.preview?)?.layers.get(layer)?;
            self.read.button_index(pos)
        } else {
            self.read.layers.get(layer)?.1.iter().position(|c| c.position == pos)
        }
    }
}

impl Studio {
    fn draft_destination(&self, (id, slot, map): &Target) -> Result<Destination<'_>, &'static str> {
        // An open dialog defers inventory changes. Do not focus the old keymap
        // just before a queued read can replace it.
        if self.inventory_pending() {
            return Err(
                "Lecture en attente. Ferme les brouillons avec Échap deux fois, puis rouvre-les après la lecture.",
            );
        }
        let unavailable = "Ferme les brouillons avec Échap deux fois, reconnecte l’appareil et actualise avec ⌘R.";
        let unit = self.session.units.iter().position(|u| u.id == *id).ok_or(unavailable)?;
        let u = &self.session.units[unit];
        let read = u.reading.as_ref().filter(|r| r.status == live::State::Ready).ok_or(unavailable)?;
        if read.keymaps.as_ref().map(|m| m.active) != *map
            || (u.kind == Device::TartarusV2 && (map.is_none() || read.active != Some(*slot)))
        {
            return Err(
                "Ferme les brouillons avec Échap deux fois. Reviens à ce profil et à cette disposition sur le pavé, puis actualise avec ⌘R.",
            );
        }
        let preview = if u.kind == Device::Keyboard && *slot == 0 && map.is_none() {
            None
        } else {
            let index = read.razer.as_ref().and_then(|p| p.slots.iter().position(|s| s.number == *slot));
            Some(
                index
                    .ok_or("Profil introuvable. Ferme les brouillons avec Échap deux fois, puis actualise avec ⌘R.")?,
            )
        };
        Ok(Destination { unit, preview, read })
    }
}

impl Session {
    fn draft_title(&self, (id, slot, map): &Target) -> (String, String) {
        let unit = self.units.iter().find(|u| u.id == *id);
        let name = unit.map_or_else(|| "Appareil absent".to_owned(), |u| u.name.clone());
        let mut detail = match (slot, map) {
            (0, _) => "Toutes les couches".to_owned(),
            (_, Some(n)) => format!("Profil {slot} · Disposition {n}"),
            _ => format!("Profil {slot}"),
        };
        if let Some(reading) = unit.and_then(|u| u.reading.as_ref())
            && reading.status != live::State::Ready
        {
            detail.push_str(" · ");
            detail.push_str(reading.status.label());
        }
        (name, detail)
    }
}

impl Studio {
    pub(super) fn native_drafts_panel(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = self.theme;
        let mut list = col().id("native-draft-list").overflow_y_scroll().max_h(px(384.)).gap(px(4.));
        for (i, (target, draft)) in self.session.native_drafts().enumerate() {
            let (name, detail) = self.session.draft_title(target);
            let count = match draft.count() {
                1 => "1 modification".to_owned(),
                n => format!("{n} modifications"),
            };
            let hint = format!("{name} · {detail} · {count}");
            let target = target.clone();
            list = list.child(
                button(("native-draft", i), hint.clone(), cx, move |studio, w, cx| {
                    studio.open_op(editor::Op::DiscardNative { target: target.clone(), from_list: true }, w, cx)
                })
                .h(px(60.))
                .px(px(12.))
                .bg(rgb(t.raised))
                .hover(move |d| d.bg(rgb(t.hover)))
                .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(3.))
                        .child(bold(name, 13., t.text).truncate())
                        .child(text(detail, 12., t.sub).truncate()),
                )
                .child(text(count, 12., t.sub))
                .child(icon("chevron-right", 14., t.dim)),
            );
        }
        list
    }

    pub(super) fn review_native(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.is_saving()
            && let Some(review) = self.session.native_review()
        {
            self.open_op(editor::Op::SaveNative(review), w, cx);
        }
    }

    fn remove_edit(&mut self, at: native::Location, w: &mut Window, cx: &mut Context<Self>) {
        let Some(editor::Op::SaveNative(review)) = &self.modal else { return };
        if self.is_saving() || !self.session.remove_native_change(review, at) {
            return;
        }
        self.reconcile_list_focus();
        if let Some(next) = self.session.native_review() {
            self.modal = Some(editor::Op::SaveNative(next));
            cx.notify();
        } else {
            self.close_op(w, cx);
        }
    }

    fn show_edit(&mut self, target: &Target, at: native::Location, w: &mut Window, cx: &mut Context<Self>) {
        let Some(editor::Op::DiscardNative { target: current, from_list: true }) = &self.modal else { return };
        let s = &self.session;
        if current != target
            || self.is_saving()
            || !s.drafts.get(target).is_some_and(|d| d.changes().any(|(loc, ..)| loc == at))
        {
            return;
        }
        let Ok(dest) = self.draft_destination(target) else { return };
        let Some(control) = dest.control(at) else { return };
        let (unit, preview) = (dest.unit, dest.preview);

        self.modal = None;
        w.focus(&self.focus, cx);
        self.reset_device_view();
        self.session.select_slot(unit);
        self.device_scroll.scroll_to_item(unit);
        if let Some(index) = preview {
            self.select_native_profile(index, cx);
        }
        self.session.native = true;
        self.session.preview_layer(at.0);
        self.focus_native_control(control);
        cx.notify();
    }

    pub(super) fn native_draft_details(&self, target: &Target, cx: &Context<Self>) -> Div {
        let review = matches!(self.modal, Some(editor::Op::SaveNative(_)));
        let from_list = matches!(self.modal, Some(editor::Op::DiscardNative { from_list: true, .. }));
        let t = self.theme;
        let s = &self.session;
        let (name, mut detail) = s.draft_title(target);
        if review && target.1 != 0 && s.native_name() != format!("Profil {}", target.1) {
            detail.push_str(&format!(" · {}", s.native_name()));
        }
        let panel = col()
            .gap(px(6.))
            .child(
                bold(name.clone(), 14., t.text)
                    .truncate()
                    .id("draft-device")
                    .tooltip(move |w, cx| Tooltip::new(name.clone()).build(w, cx)),
            )
            .child(text(detail, 13., t.sub).truncate());
        let Some(draft) = s.drafts.get(target) else { return panel };
        let reading = s.units.iter().find(|u| u.id == target.0).and_then(|u| u.reading.as_ref());
        let destination = from_list.then(|| self.draft_destination(target));
        let panel = match &destination {
            Some(Err(message)) => panel.child(text(*message, 12., t.sub)),
            _ => panel,
        };
        let mut changes =
            col().id("native-changes").overflow_y_scroll().max_h(px(if review { 220. } else { 308. })).gap(px(2.));
        for (i, ((layer, pos), was, now)) in draft.changes().enumerate() {
            let control = if target.1 == 0 {
                format!("Couche {} · Touche {}", layer + 1, pos + 1)
            } else {
                let mode = if layer == 0 { "Standard" } else { "Hypershift" };
                let button = reading.and_then(|r| r.base.get(r.button_index(pos)?));
                let name = button.map_or_else(|| format!("Bouton {pos}"), |c| c.name.clone());
                format!("{mode} · {name}")
            };
            let (before, after) = (was.detail(), now.detail());
            let hint = format!("{control} · {before} → {after}");
            let at = (layer, pos);
            let conflict = if review { s.native_conflict(at, was, now) } else { None };
            let mut item = row()
                .id(("native-change", i))
                .test_support()
                .aria_label(hint.clone())
                .flex_shrink_0()
                .h(px(34.))
                .gap(px(8.))
                .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                .child(text(control.clone(), 12., t.sub).w(px(182.)).truncate())
                .child(text(before, 13., t.sub).flex_1().min_w_0().truncate())
                .child(icon("arrow-right", 14., t.dim))
                .child(bold(after, 13., t.text).flex_1().min_w_0().truncate());
            if review {
                item = item.child(
                    button(
                        ("remove-native-change", i),
                        format!("Retirer la modification · {control}"),
                        cx,
                        move |s, w, cx| s.remove_edit(at, w, cx),
                    )
                    .size(px(28.))
                    .justify_center()
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .tooltip(|w, cx| Tooltip::new("Retirer du brouillon · ⌘Z pour annuler dans l’éditeur").build(w, cx))
                    .child(icon("x", 14., t.sub)),
                );
            } else if let Some(Ok(dest)) = &destination
                && dest.control(at).is_some()
                && !self.is_saving()
            {
                let target = target.clone();
                item = item.child(
                    button(
                        ("show-native-change", i),
                        format!("Afficher dans l’éditeur · {control}"),
                        cx,
                        move |studio, w, cx| studio.show_edit(&target, at, w, cx),
                    )
                    .h(px(28.))
                    .px(px(8.))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .child(bold("Afficher", 12., t.accent)),
                );
            }
            changes = changes.child(item);
            if let Some(value) = conflict {
                let latest = format!("Dernière lecture · {value}");
                changes = changes.child(
                    text(latest.clone(), 12., t.accent)
                        .truncate()
                        .flex_shrink_0()
                        .id(("native-conflict", i))
                        .test_support()
                        .aria_label(latest.clone())
                        .tooltip(move |w, cx| Tooltip::new(latest.clone()).build(w, cx)),
                );
            }
        }
        panel.child(line(t)).child(changes)
    }
}
