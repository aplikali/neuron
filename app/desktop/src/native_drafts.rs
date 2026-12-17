//! Inspect pending edits by their original target, even when it is no longer active.
use super::*;
use gpui_kit::base::TestSupportExt;
use native::Target;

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

    pub(super) fn native_draft_details(&self, target: &Target, review: Option<&Context<Self>>) -> Div {
        let t = self.theme;
        let s = &self.session;
        let (name, mut detail) = s.draft_title(target);
        if review.is_some() && target.1 != 0 && s.native_name() != format!("Profil {}", target.1) {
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
        let mut changes = col()
            .id("native-changes")
            .overflow_y_scroll()
            .max_h(px(if review.is_some() { 220. } else { 308. }))
            .gap(px(2.));
        for (i, ((layer, pos), was, now)) in draft.changes().enumerate() {
            let control = if target.1 == 0 {
                format!("Couche {} · Touche {}", layer + 1, pos + 1)
            } else {
                let mode = if layer == 0 { "Standard" } else { "Hypershift" };
                let button = reading.and_then(|r| {
                    let profiles = r.razer.as_ref()?;
                    r.base.iter().find(|c| profiles.buttons.get(&c.id).copied().map(usize::from) == Some(pos))
                });
                let name = button.map_or_else(|| format!("Bouton {pos}"), |c| c.name.clone());
                format!("{mode} · {name}")
            };
            let (before, after) = (was.label(), now.label());
            let hint = format!("{control} · {before} → {after}");
            let at = (layer, pos);
            let conflict = review.and_then(|_| s.native_conflict(at, was, now));
            let mut item = row()
                .id(("native-change", i))
                .test_support()
                .flex_shrink_0()
                .h(px(34.))
                .gap(px(8.))
                .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                .child(text(control.clone(), 12., t.sub).w(px(182.)).truncate())
                .child(text(before, 13., t.sub).flex_1().min_w_0().truncate())
                .child(icon("arrow-right", 14., t.dim))
                .child(bold(after, 13., t.text).flex_1().min_w_0().truncate());
            if let Some(cx) = review {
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
            }
            changes = changes.child(item);
            if let Some(value) = conflict {
                changes = changes.child(
                    text(format!("Dernière lecture · {value}"), 12., t.accent)
                        .truncate()
                        .flex_shrink_0()
                        .id(("native-conflict", i))
                        .test_support(),
                );
            }
        }
        panel.child(line(t)).child(changes)
    }
}
