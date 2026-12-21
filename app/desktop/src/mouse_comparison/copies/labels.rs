//! Mac-local annotations for manual copies. Never used to identify a write target.
use super::*;

#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub(super) struct Tag {
    pub(super) pinned: bool,
    name: String,
}

fn valid(name: &str) -> bool {
    name.chars().count() <= 32 && !name.chars().any(char::is_control) && name.trim() == name
}

impl Tag {
    fn decode(value: &str) -> Option<Self> {
        if value.is_empty() {
            return Some(Self::default());
        }
        let (pinned, name) = match value.as_bytes().first()? {
            b'+' => (true, &value[1..]),
            b'-' if value.len() > 1 => (false, &value[1..]),
            _ => return None,
        };
        valid(name).then(|| Self { pinned, name: name.into() })
    }

    fn encode(&self) -> String {
        if !self.pinned && self.name.is_empty() {
            return String::new();
        }
        format!("{}{}", if self.pinned { '+' } else { '-' }, self.name)
    }
}

fn id(target: &PresetTarget, copy: &MouseSnapshot) -> String {
    // The original connection and UTC stamp (including collision suffix) identify
    // a file even if the same mouse is now on a different port or transport.
    format!("{}.{}.{}.{}", target.unit, target.profile, copy.connection, copy.stamp_id)
}

fn stamp(copy: &MouseSnapshot) -> String {
    let source = match copy.connection.as_str() {
        "1532:00aa" => "Câble",
        "1532:00ab" => "Récepteur",
        _ => return copy.timestamp.clone(),
    };
    format!("{} · {source}", copy.timestamp)
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Edit {
    pub(super) history: Rc<History>,
    index: usize,
    before: Tag,
    name: Entity<InputState>,
    pinned: bool,
    stale: bool,
}

impl Edit {
    fn proposed(&self, cx: &App) -> Option<Tag> {
        let name = self.name.read(cx).value().trim().to_owned();
        (valid(&name) && !self.stale).then_some(Tag { name, pinned: self.pinned })
    }
}

impl Studio {
    pub(super) fn copy_label(&self, target: &PresetTarget, copy: &MouseSnapshot) -> Option<Tag> {
        Tag::decode(&self.preferences.copy_tag(&id(target, copy))?)
    }

    pub(super) fn copy_title(&self, target: &PresetTarget, copy: &MouseSnapshot) -> String {
        let tag = self.copy_label(target, copy).unwrap_or_default();
        if tag.name.is_empty() { stamp(copy) } else { format!("{} · {}", stamp(copy), tag.name) }
    }

    fn edit_copy(&mut self, h: &Rc<History>, index: usize, before: &Tag, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Op::MouseCopies(data)) = &self.modal else { return };
        let State::Ready(current) = &data.state else { return };
        if !Rc::ptr_eq(h, current)
            || self.copies_target().as_ref() != Some(&data.target)
            || h.copies.get(index).and_then(|c| self.copy_label(&data.target, c)).as_ref() != Some(before)
        {
            return;
        }
        let name = Self::editor_field(&before.name, w, cx);
        name.update(cx, |f, cx| {
            f.focus(w, cx);
            f.select_all(w, cx);
        });
        let Some(Op::MouseCopies(data)) = &mut self.modal else { return };
        data.state = State::Editing(Edit {
            history: h.clone(),
            index,
            before: before.clone(),
            name,
            pinned: before.pinned,
            stale: false,
        });
    }

    pub(crate) fn copy_name_field(&self) -> Option<&Entity<InputState>> {
        let Some(Op::MouseCopies(data)) = &self.modal else { return None };
        let State::Editing(edit) = &data.state else { return None };
        Some(&edit.name)
    }

    pub(crate) fn copy_editor_key(&mut self, save: bool, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(Op::MouseCopies(data)) = &self.modal else { return false };
        let State::Editing(edit) = &data.state else { return false };
        self.finish_copy_edit(&edit.clone(), save, w, cx);
        true
    }

    fn finish_copy_edit(&mut self, expected: &Edit, save: bool, w: &mut Window, cx: &mut Context<Self>) {
        let target = self.copies_target();
        let Some(Op::MouseCopies(data)) = &mut self.modal else { return };
        let State::Editing(edit) = &mut data.state else { return };
        if edit != expected {
            return;
        }
        if save {
            let Some(tag) = edit.proposed(cx) else { return };
            let Some(copy) = edit.history.copies.get(edit.index) else { return };
            if target.as_ref() != Some(&data.target) {
                return;
            }
            if !self.preferences.save_copy_tag(&id(&data.target, copy), &edit.before.encode(), tag.encode()) {
                edit.stale = true;
                cx.notify();
                return;
            }
            self.dialog_scroll.set_offset(Default::default());
        }
        data.state = State::Ready(edit.history.clone());
        w.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn copy_editor(&self, panel: Div, edit: &Edit, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let mut order = segments(t);
        for (i, label) in ["Par date", "Épinglée"].into_iter().enumerate() {
            let field = edit.name.clone();
            let selected = edit.pinned == (i == 1);
            order = order.child(
                segment(t, selected, ("copy-order", i), label, cx, move |s, _, _| {
                    if let Some(Op::MouseCopies(data)) = &mut s.modal
                        && let State::Editing(current) = &mut data.state
                        && current.name == field
                    {
                        current.pinned = i == 1;
                    }
                })
                .px(px(12.))
                .child(bold(label, 13., t.segment_ink(selected))),
            );
        }
        let enabled = edit.proposed(cx).is_some();
        let info = if edit.stale {
            "Le nom ou le classement a changé. Annule et rouvre la copie."
        } else if !enabled {
            "Choisis un nom de 32 caractères maximum, sans caractère de contrôle."
        } else {
            "Laisse le champ vide pour retrouver la date seule. Le fichier reste inchangé."
        };
        let finish = |save| {
            let expected = edit.clone();
            move |s: &mut Studio, event: &ClickEvent, w: &mut Window, cx: &mut Context<Self>| {
                if event.click_count() == 1 {
                    s.finish_copy_edit(&expected, save, w, cx);
                }
            }
        };
        panel
            .child(text(stamp(&edit.history.copies[edit.index]), 13., t.sub))
            .child(line(t))
            .child(bold("Nom de la copie", 14., t.text))
            .child(name_input("copy-name", &edit.name, "Nom de la copie"))
            .child(text(info, 13., t.sub).id("copy-note").test_support().aria_label(info))
            .child(row().child(bold("Classement", 14., t.text)).child(gap()).child(order))
            .child(text("Les copies épinglées passent en tête parmi les 32 dernières copies.", 13., t.sub))
            .child(line(t))
            .child(
                row()
                    .gap(px(8.))
                    .child(gap())
                    .child(
                        button_with_click("copy-cancel", "Annuler", cx, finish(false))
                            .h(px(34.))
                            .px(px(12.))
                            .child(bold("Annuler", 13., t.sub)),
                    )
                    .child(
                        button_with_click("copy-apply", "Valider", cx, finish(true))
                            .h(px(34.))
                            .px(px(12.))
                            .bg(rgb(t.text))
                            .when(!enabled, |d| d.opacity(0.42).cursor_default())
                            .child(bold("Valider", 13., t.bg)),
                    ),
            )
    }

    pub(super) fn copy_row(&self, h: &Rc<History>, i: usize, annotation: Option<Tag>, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let copy = &h.copies[i];
        let axes = copy.dpi.axes().map(presets::label).collect::<Vec<_>>().join(" · ");
        let tag = annotation.clone().unwrap_or_default();
        let stamp = stamp(copy);
        let title = if tag.name.is_empty() { stamp.clone() } else { tag.name };
        let subtitle = if title == stamp { format!("{axes} DPI") } else { format!("{stamp} · {axes} DPI") };
        let name = format!("Comparer avec la copie · {title} · {subtitle}");
        let expected = h.clone();
        let mut row =
            row().w_full().h(px(58.)).flex_shrink_0().gap(px(4.)).rounded(px(8.)).bg(rgb(t.raised)).pr(px(6.)).child(
                button_with_click(("compare-copy", i), name.clone(), cx, move |s, e, w, cx| {
                    if e.click_count() == 1 {
                        s.choose_copy(&expected, Some(i), w, cx);
                    }
                })
                .flex_1()
                .min_w_0()
                .h_full()
                .px(px(10.))
                .gap(px(8.))
                .hover(move |d| d.bg(rgb(t.hover)))
                .tooltip(move |w, cx| Tooltip::new(name.clone()).build(w, cx))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(bold(title, 13., t.text).truncate())
                        .child(text(subtitle, 12., t.sub).truncate()),
                )
                .when(tag.pinned, |d| d.child(text("Épinglée", 12., t.sub)))
                .child(bold("Comparer", 13., t.text))
                .child(icon("chevron-right", 14., t.dim)),
            );
        if let Some(tag) = annotation {
            let h = h.clone();
            row = row.child(
                button_with_click(("edit-copy", i), format!("Nom et classement · {stamp}"), cx, move |s, e, w, cx| {
                    if e.click_count() == 1 {
                        s.edit_copy(&h, i, &tag, w, cx);
                    }
                })
                .size(px(32.))
                .hover(move |d| d.bg(rgb(t.hover)))
                .tooltip(|w, cx| Tooltip::new("Nom et classement").build(w, cx))
                .child(icon("pen-line", 15., t.sub)),
            );
        } else {
            row = row.child(text("Nom illisible", 12., t.sub));
        }
        row
    }
}

#[cfg(all(test, feature = "snapshots"))]
mod tests {
    use super::{Tag, id, interactions};
    use gpui_kit::{AppContext, TestAppContext, test::TestWindowExt};

    #[test]
    fn mouse_copy_tags_require_valid_private_metadata() {
        for pinned in [true, false] {
            for name in ["", "Nuit", "Été + automne"] {
                let tag = Tag { pinned, name: name.to_string() };
                assert_eq!(Tag::decode(&tag.encode()), Some(tag));
            }
        }
        for bad in ["-", "?unreadable", "+x\ny", "+ invalid", "-invalid ", &"a".repeat(34)] {
            assert_eq!(Tag::decode(bad), None);
        }
    }

    #[gpui_kit::test]
    fn mouse_copy_pins_sort_without_changing_the_comparison_source(cx: &mut TestAppContext) {
        let (window, view) = interactions::mount(cx, 980., 620.);
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |studio, cx| {
                studio.session.native = true;
                studio.select_native_profile(1, cx);
                cx.notify();
            });
            w.render_frame(cx);
            for _ in 0..2 {
                w.click("native-profiles", cx);
                w.click("mouse-copies", cx);
                w.click("save-copy", cx);
                w.press("escape", cx);
            }
            let saved = view.read(cx).demo_copies.clone();
            let (target, copy) = &saved[0];
            let mut renamed = copy.clone();
            renamed.timestamp = "Different display locale".into();
            assert_eq!(id(target, copy), id(target, &renamed));
            renamed.stamp_id.push_str("-2");
            assert_ne!(id(target, copy), id(target, &renamed));
            let mut other = copy.clone();
            other.connection = "1532:00ab".into();
            let mut cable = copy.clone();
            cable.connection = "1532:00aa".into();
            assert_ne!(id(target, &other), id(target, &cable));
            let mut different = target.clone();
            different.address = "1532:00aa@0000002a".into();
            assert_eq!(id(target, copy), id(&different, copy));
            different.profile = 4;
            assert_ne!(id(target, copy), id(&different, copy));
            different.unit = "razer:other".into();
            different.profile = target.profile;
            assert_ne!(id(target, copy), id(&different, copy));
            w.click("native-profiles", cx);
            w.click("mouse-copies", cx);
            w.click(("edit-copy", 1usize), cx);
            w.input("Avant le tournoi", cx);
            w.click(("copy-order", 1usize), cx);
            assert!(w.find("copy-apply").bounds().bottom() <= w.viewport_size().height);
            w.press("enter", cx);
            assert!(w.find(("compare-copy", 1usize)).bounds().top() < w.find(("compare-copy", 0usize)).bounds().top());
            w.click(("compare-copy", 1usize), cx);
            assert_eq!(w.find("copy-title").label(), Some("Démo · Copie 1 · Récepteur · Avant le tournoi"));
            w.press("escape", cx);
            w.click("native-profiles", cx);
            w.click("mouse-copies", cx);
            w.click(("edit-copy", 1usize), cx);
            w.input("Changement", cx);
            w.press("escape", cx);
            assert!(w.find(("compare-copy", 1usize)).label().unwrap().contains("Avant le tournoi"));
            w.click(("edit-copy", 1usize), cx);
            w.press("cmd-a", cx);
            w.press("backspace", cx);
            w.click(("copy-order", 0usize), cx);
            w.click("copy-apply", cx);
            assert!(w.find(("compare-copy", 1usize)).bounds().top() > w.find(("compare-copy", 0usize)).bounds().top());
            assert_eq!(view.read(cx).demo_copies, saved);
            assert_eq!(view.read(cx).preferences.copy_tag(&id(target, copy)).as_deref(), Some(""));
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn mouse_copy_tags_refuse_invalid_names_stale_edits_and_replaced_targets(cx: &mut TestAppContext) {
        let (window, view) = interactions::mount(cx, 980., 620.);
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |studio, cx| {
                studio.session.native = true;
                cx.notify();
            });
            w.render_frame(cx);
            w.click("native-profiles", cx);
            w.click("mouse-copies", cx);
            w.click("save-copy", cx);
            w.click(("edit-copy", 0usize), cx);
            w.input(&"a".repeat(33), cx);
            w.click("copy-apply", cx);
            assert!(w.find("copy-note").label().unwrap().contains("32"));
            w.press("escape", cx);
            w.click(("edit-copy", 0usize), cx);
            use gpui_kit::EntityInputHandler;
            let name = view.read(cx).copy_name_field().unwrap().clone();
            name.update(cx, |f, cx| f.replace_and_mark_text_in_range(None, "é", None, w, cx));
            assert!(name.read(cx).is_composing());
            w.press("enter", cx);
            assert!(w.find("copy-name").visible());
            name.update(cx, |f, cx| f.replace_and_mark_text_in_range(None, "é", None, w, cx));
            w.press("escape", cx);
            assert!(w.find("copy-name").visible());
            assert!(!name.read(cx).is_composing());
            w.input("Test", cx);
            view.update(cx, |s, _| {
                let (t, copy) = &s.demo_copies[0];
                assert!(s.preferences.save_copy_tag(&id(t, copy), "", "-Autre".to_owned()));
            });
            w.press("enter", cx);
            assert!(w.find("copy-note").label().unwrap().contains("changé"));
            w.click("copy-cancel", cx);
            w.click(("edit-copy", 0usize), cx);
            w.input("Autre nom", cx);
            view.update(cx, |s, cx| {
                s.select_native_profile(1, cx);
                s.copy_editor_key(true, w, cx);
                let (t, copy) = &s.demo_copies[0];
                assert_eq!(s.preferences.copy_tag(&id(t, copy)).as_deref(), Some("-Autre"));
            });
        })
        .unwrap();
    }
}
