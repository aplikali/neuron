//! The numbered keys are a drawing surface, not a map of hardware LED addresses.
//! Keep this local even when a live keypad is selected.
use super::*;
mod backlight;
pub(crate) use backlight::PadReview;

const KEYS: usize = 27;
type Pattern = [Light; KEYS];

fn key(id: &str) -> String {
    format!("TartarusLighting.v1.{id}")
}

fn encode(pattern: &Pattern) -> String {
    pattern.iter().map(|l| l.encode().to_string()).collect::<Vec<_>>().join(",")
}

fn decode(raw: &str) -> Option<Pattern> {
    let mut parts = raw.split(',');
    let mut lights = [Field::sample(); KEYS];
    for light in &mut lights {
        *light = Light::decode(parts.next()?.parse().ok()?)?;
    }
    (parts.next().is_none() && encode(&lights) == raw).then_some(lights)
}

#[derive(Clone, Copy)]
enum Group {
    Row,
    Movement,
    All,
}

impl Group {
    fn contains(self, selected: usize, i: usize) -> bool {
        // Zero-based indices. The last two rows hold five and four keys.
        let row = |index| [6, 12, 18, 23].partition_point(|&end| end <= index);
        match self {
            Self::Row => row(selected) == row(i),
            Self::Movement => matches!(i + 1, 9 | 14..=16),
            Self::All => true,
        }
    }
}

fn example(i: usize) -> Light {
    let color = if Group::Movement.contains(0, i) {
        0xffb84a
    } else {
        match i {
            0..6 => 0x31e2cb,
            6..12 => 0x37c8ff,
            12..18 => 0x548bff,
            18..23 => 0x9575ff,
            _ => 0xcd7aff,
        }
    };
    Light { color, level: 95, ..Field::sample() }
}

pub(super) struct Pad {
    fields: [Field; KEYS],
    simulated: Option<neuron_io::PadLight>,
    selected: usize,
    saved: Option<Pattern>,
    conflict: bool,
    copy: Option<(Pattern, Pattern)>,
}

impl Pad {
    fn new(raw: Option<String>, w: &mut Window, cx: &mut Context<Studio>) -> Self {
        let saved = raw.as_deref().and_then(decode);
        let conflict = saved.is_none() && raw.as_deref() != Some("");
        let fields =
            std::array::from_fn(|i| Field::new(Some(saved.as_ref().map_or_else(|| example(i), |p| p[i])), w, cx));
        Self { fields, simulated: None, selected: 8, saved, conflict, copy: None }
    }

    fn pattern(&self, cx: &App) -> Result<Pattern, usize> {
        let mut lights = [Field::sample(); KEYS];
        for (i, field) in self.fields.iter().enumerate() {
            lights[i] = field.value(cx).ok_or(i)?;
        }
        Ok(lights)
    }

    fn replace(&mut self, pattern: Pattern, w: &mut Window, cx: &mut Context<Studio>) {
        for (f, l) in self.fields.iter_mut().zip(pattern) {
            if f.value(cx) != Some(l) {
                f.set(l, w, cx);
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Edit {
    Control(Change),
    Copy(Group),
    Undo,
}

impl Studio {
    pub(crate) fn pad_light_id(&self) -> Option<&str> {
        let u = self.session.units.get(self.session.slot)?;
        (self.page == Page::Configure
            && u.kind == Device::TartarusV2
            && u.identified
            && self.session.device_ready()
            && u.reading.as_ref()?.serial_confirmed)
            .then_some(u.id.0.as_str())
    }

    pub(crate) fn open_pad_lighting(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.modal.is_some() || self.is_saving() || self.pad_light_id() != Some(id) {
            return;
        }
        let pad = self
            .lighting
            .3
            .entry(id.to_owned())
            .or_insert_with(|| Pad::new(self.preferences.lighting_value(&key(id)), w, cx));
        // A stale saved value can be reloaded after the user restores the
        // original pattern. Reopening must never replace unsaved work.
        if pad.conflict && pad.pattern(cx) == Ok(pad.saved.unwrap_or_else(|| std::array::from_fn(example))) {
            let raw = self.preferences.lighting_value(&key(id));
            if let Some(latest) = raw.as_deref().and_then(decode) {
                pad.saved = Some(latest);
                pad.replace(latest, w, cx);
                pad.conflict = false;
                pad.copy = None;
            } else if raw.as_deref() == Some("") {
                pad.saved = None;
                pad.replace(std::array::from_fn(example), w, cx);
                pad.conflict = false;
                pad.copy = None;
            }
        }
        pad.fields[pad.selected].drag.set(None);
        self.open_op(Op::PadLighting(id.to_owned()), w, cx);
    }

    fn edit_pad(&mut self, id: &str, index: usize, action: Edit, w: &mut Window, cx: &mut Context<Self>) {
        if !matches!(&self.modal, Some(Op::PadLighting(current)) if current == id) || self.pad_light_id() != Some(id) {
            return;
        }
        let Some(pad) = self.lighting.3.get_mut(id) else { return };
        if pad.selected != index {
            return;
        }
        let f = &mut pad.fields[index];
        match action {
            Edit::Control(Change::Select(i)) if i < KEYS => {
                f.drag.set(None);
                pad.selected = i;
            }
            Edit::Control(Change::Toggle) => f.enabled = !f.enabled,
            Edit::Control(Change::Paint(color)) => f.paint(color, w, cx),
            Edit::Control(Change::Animate(motion)) => f.motion = motion,
            Edit::Control(Change::Pick(color)) => {
                f.picker = color;
                f.paint(color.rgb(), w, cx);
            }
            Edit::Control(Change::Restore) => {
                let original = pad.saved.unwrap_or_else(|| std::array::from_fn(example));
                if pad.pattern(cx) == Ok(original) {
                    return;
                }
                pad.replace(original, w, cx);
                pad.copy = None;
            }
            Edit::Control(Change::Save) if !pad.conflict => {
                let Ok(next) = pad.pattern(cx) else { return };
                if pad.saved == Some(next) {
                    return;
                }
                let before = pad.saved.as_ref().map(encode).unwrap_or_default();
                if self.preferences.save_lighting_value(&key(id), &before, encode(&next)) {
                    pad.saved = Some(next);
                    pad.copy = None;
                } else {
                    pad.conflict = true;
                }
            }
            Edit::Copy(group) => {
                let Ok(before) = pad.pattern(cx) else { return };
                let after = std::array::from_fn(|i| if group.contains(index, i) { before[index] } else { before[i] });
                if before != after {
                    pad.replace(after, w, cx);
                    pad.copy = Some((before, after));
                }
            }
            Edit::Undo => {
                if let Some((before, after)) = &pad.copy
                    && pad.pattern(cx).as_ref() == Ok(after)
                {
                    pad.replace(*before, w, cx);
                    pad.copy = None;
                }
            }
            _ => return,
        }
        w.focus(&self.focus, cx);
        cx.notify();
    }

    pub(crate) fn pad_lighting(&self, id: &str, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let Some(pad) = self.lighting.3.get(id).filter(|_| self.pad_light_id() == Some(id)) else {
            return text("Pavé indisponible. Le brouillon est conservé.", 13., t.sub);
        };
        let index = pad.selected;
        let id = id.to_owned();
        let edit = |action| {
            let id = id.clone();
            move |s: &mut Studio, w: &mut Window, cx: &mut Context<Studio>| s.edit_pad(&id, index, action, w, cx)
        };
        let current = pad.pattern(cx);
        let dirty = current != Ok(pad.saved.unwrap_or_else(|| std::array::from_fn(example)));
        let can_save = !pad.conflict && current.is_ok() && current.ok() != pad.saved;
        let status = match current {
            Err(i) => format!("Touche {} · Couleur attendue au format #RRGGBB", i + 1),
            _ if pad.conflict => "Modèle modifié ou illisible · Enregistrement bloqué".into(),
            _ if dirty => "Brouillon modifié".into(),
            _ if pad.saved.is_none() => "Exemple à personnaliser".into(),
            _ if self.live.is_none() => "Enregistré pour la session".into(),
            _ => "Enregistré sur ce Mac".into(),
        };
        let mut scene =
            div().relative().flex_shrink_0().overflow_hidden().w(px(332.)).h(px(296.)).rounded(px(12.)).bg(rgb(t.bg));
        if let Some(art) = &self.art {
            let (body, caps) = art.tartarus_v2.lighting_layout();
            let scale = 332. / 530.;
            scene = scene.child(img(body).absolute().top(px(-24.)).w(px(332.)).h(px(746. * scale)));
            for (i, ((x, y, width), field)) in caps.zip(&pad.fields).enumerate() {
                let light = field.value(cx);
                let label = (i + 1).to_string();
                let tile =
                    button(("pad-key", i), format!("Touche {label}"), cx, edit(Edit::Control(Change::Select(i))))
                        .aria_selected(i == index)
                        .absolute()
                        .left(px((x - width / 2.) * scale))
                        .top(px((y - 28.) * scale - 24.))
                        .w(px(width * scale))
                        .h(px(54. * scale))
                        .rounded(px(5.))
                        .border_2()
                        .border_color(if i == index { rgb(0xffffff) } else { rgba(0) })
                        .hover(|d| d.border_color(rgb(0xbabccc)));
                let draw = move |base: Div, phase: f32| {
                    let color = light.map_or(0, |l| l.ink(phase));
                    let [_, r, g, b] = color.to_be_bytes();
                    let ink =
                        if 299 * r as u32 + 587 * g as u32 + 114 * b as u32 > 145000 { 0x101216 } else { 0xffffff };
                    base.bg(rgb(color)).child(bold(label.clone(), 13., ink))
                };
                let base = row().size_full().justify_center().rounded(px(4.));
                scene = scene.child(if light.is_some_and(|l| l.enabled && l.level > 0 && l.motion != Motion::Fixed) {
                    tile.child(base.with_animation(
                        ("pad-effect", i),
                        Animation::new(std::time::Duration::from_secs(8)).repeat_synced().with_max_fps(24.),
                        draw,
                    ))
                } else {
                    tile.child(draw(base, 0.))
                });
            }
        }
        let mut groups = row().gap(px(6.));
        for (i, (name, group)) in
            [("Rangée", Group::Row), ("9 · 14 · 15 · 16", Group::Movement), ("Tout le pavé", Group::All)]
                .into_iter()
                .enumerate()
        {
            groups = groups.child(
                button(("pad-copy", i), format!("Copier sur · {name}"), cx, edit(Edit::Copy(group)))
                    .flex_1()
                    .h(px(30.))
                    .bg(rgb(t.raised))
                    .when(current.is_err(), |d| d.cursor_default().opacity(0.45))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .child(bold(name, 12., t.text)),
            );
        }
        let can_undo = pad.copy.as_ref().is_some_and(|(_, after)| current.as_ref() == Ok(after));
        let diagram = col()
            .gap(px(8.))
            .child(scene)
            .child(row().h(px(22.)).child(bold("Copier le réglage sur", 13., t.text)).child(gap()).when(
                can_undo,
                |d| {
                    d.child(button("pad-undo", "Annuler la copie", cx, edit(Edit::Undo)).child(bold(
                        "Annuler la copie",
                        12.,
                        t.sub,
                    )))
                },
            ))
            .child(groups);
        let field = &pad.fields[index];
        let heading = row().h(px(28.)).gap(px(9.)).child(zone_dot(field.value(cx), 14., t)).child(bold(
            format!("Touche {}", index + 1),
            16.,
            t.text,
        ));
        let target = id.clone();
        let controls =
            self.light_controls(field, heading, "Luminosité de l’aperçu", cx, move |s, change, w, cx| {
                s.edit_pad(&target, index, Edit::Control(change), w, cx)
            });
        let save = if self.live.is_none() { "Garder en démo" } else { "Enregistrer sur ce Mac" };
        let restore = if pad.saved.is_some() { "Restaurer" } else { "Réinitialiser" };
        let footer = row()
            .gap(px(8.))
            .child(text(status.clone(), 12., t.sub).flex_1().id("pad-status").test_support().aria_label(status))
            .child(
                button("pad-restore", restore, cx, edit(Edit::Control(Change::Restore)))
                    .px(px(10.))
                    .h(px(34.))
                    .when(!dirty, |d| d.opacity(0.45).cursor_default())
                    .child(bold(restore, 13., t.sub)),
            )
            .child(
                button("pad-save", save, cx, edit(Edit::Control(Change::Save)))
                    .px(px(14.))
                    .h(px(34.))
                    .bg(rgb(t.text))
                    .when(!can_save, |d| d.opacity(0.4).cursor_default())
                    .child(bold(save, 13., t.bg)),
            );
        col()
            .gap(px(14.))
            .child(
                row()
                    .gap(px(12.))
                    .child(bold(self.session.unit().name.clone(), 14., t.text).min_w_0().truncate())
                    .child(gap())
                    .child(text("Aperçu local par touche", 13., t.sub).flex_shrink_0())
                    .child(self.pad_backlight_entry(cx)),
            )
            .child(row().gap(px(24.)).child(diagram).child(controls))
            .child(line(t))
            .child(footer)
    }
}

#[cfg(all(test, feature = "snapshots"))]
mod tests {
    use super::{
        App, Change, Edit, Entity, Group, KEYS, Motion, Pad, SWATCHES, Studio, decode, demo, encode, example,
        interactions, key, snapshots,
    };
    use gpui_kit::{AppContext, TestAppContext, test::TestWindowExt};

    #[test]
    fn pad_lighting_validates_the_entire_pattern_and_row_boundaries() {
        let pattern = std::array::from_fn(example);
        let raw = encode(&pattern);
        assert_eq!(decode(&raw), Some(pattern));
        for invalid in [
            raw.split_once(',').unwrap().1.to_owned(),
            format!("{raw},1"),
            format!("0{raw}"),
            raw.replacen(&pattern[0].encode().to_string(), "0", 1),
        ] {
            assert_eq!(decode(&invalid), None);
        }
        for r in [0..6, 6..12, 12..18, 18..23, 23..27] {
            for i in r.clone() {
                for j in 0..KEYS {
                    assert_eq!(Group::Row.contains(i, j), r.contains(&j));
                }
            }
        }
    }

    fn design<'a>(view: &'a Entity<Studio>, cx: &'a App) -> &'a Pad {
        &view.read(cx).lighting.3["razer:DEMOPAD"]
    }

    #[gpui_kit::test]
    fn pad_lighting_demo_selects_every_key_and_undoes_group_copies(cx: &mut TestAppContext) {
        let (window, view) = interactions::mount(cx, 980., 620.);
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |studio, cx| {
                studio.session.units.push(demo::tartarus());
                studio.session.select_slot(2);
                cx.notify();
            });
            w.render_frame(cx);
            w.click("device-settings", cx);
            w.click("pad-lighting", cx);
            assert!(w.find("pad-save").bounds().bottom() <= w.viewport_size().height);
            assert!(w.try_find("light-review").is_none());
            assert!(w.try_find("read-brightness").is_none());
            for i in 0..KEYS {
                w.click(("pad-key", i), cx);
                assert_eq!(design(&view, cx).selected, i);
            }
            let initial = design(&view, cx).fields[26].value(cx);
            w.click("light-hue", cx);
            w.click("light-shade", cx);
            assert_ne!(design(&view, cx).fields[26].value(cx), initial);
            w.click(("light-swatch", 0usize), cx);
            w.click(("light-motion", 1usize), cx);
            let before = design(&view, cx).pattern(cx).unwrap();
            assert_eq!(before[26].motion, Motion::Breathing);
            assert_eq!(before[26].color, SWATCHES[0]);
            for (group, changed) in [(0usize, vec![24, 25, 26, 27]), (1, vec![9, 14, 15, 16]), (2, (1..=27).collect())]
            {
                w.click(("pad-copy", group), cx);
                let current = design(&view, cx).pattern(cx).unwrap();
                for i in 0..KEYS {
                    assert_eq!(current[i], if changed.contains(&(i + 1)) { before[26] } else { before[i] });
                }
                w.click("pad-undo", cx);
                assert_eq!(design(&view, cx).pattern(cx), Ok(before));
            }
            w.press("enter", cx);
            assert!(design(&view, cx).saved.is_none());
            w.click("pad-save", cx);
            assert_eq!(design(&view, cx).saved, Some(before));
            w.click(("light-motion", 2usize), cx);
            w.click("light-toggle", cx);
            w.click(("pad-copy", 2usize), cx);
            assert!(design(&view, cx).pattern(cx).unwrap().iter().all(|l| !l.enabled && l.motion == Motion::Spectrum));
            w.click("pad-restore", cx);
            assert_eq!(design(&view, cx).pattern(cx), Ok(before));
            w.click("light-hex", cx);
            w.press("cmd-a", cx);
            w.input("#AB", cx);
            w.click(("pad-key", 1usize), cx);
            w.click(("pad-copy", 2usize), cx);
            w.click("pad-save", cx);
            w.press("escape", cx);
            w.click("device-lighting", cx);
            assert_eq!(design(&view, cx).pattern(cx), Err(26));
            assert_eq!(design(&view, cx).saved, Some(before));
            assert!(view.read(cx).lighting.0.is_empty());
            assert!(view.read(cx).lighting.2.is_empty());
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn pad_lighting_rejects_stale_clicks_and_concurrent_changes_without_io(cx: &mut TestAppContext) {
        let (window, view) = interactions::mount(cx, 1060., 680.);
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |s, cx| {
                let mut inv = snapshots::reading(&["1532:02eb"]);
                inv.devices[0].id = "razer:DEMOPAD".into();
                inv.devices[0].serial = Some("DEMOPAD".into());
                s.prepare_live();
                s.live.as_mut().unwrap().update(&mut s.session, inv);
                cx.notify();
            });
            w.render_frame(cx);
            w.click("device-lighting", cx);
            w.click(("light-swatch", 5usize), cx);
            let id = "razer:DEMOPAD";
            let raw = encode(&std::array::from_fn(example));
            view.update(cx, |s, cx| {
                assert!(s.preferences.save_lighting_value(&key(id), "", raw.clone()));
                s.edit_pad(id, 0, Edit::Control(Change::Toggle), w, cx);
                assert!(s.lighting.3[id].fields[8].enabled);
            });
            w.click("pad-save", cx);
            assert!(design(&view, cx).conflict);
            w.press("escape", cx);
            w.click("device-lighting", cx);
            assert!(design(&view, cx).conflict);
            assert_eq!(design(&view, cx).fields[8].value(cx).unwrap().color, SWATCHES[5]);
            w.click("pad-restore", cx);
            w.press("escape", cx);
            w.click("device-lighting", cx);
            assert!(!design(&view, cx).conflict);
            assert_eq!(design(&view, cx).saved, Some(std::array::from_fn(example)));
            view.update(cx, |s, cx| {
                assert_eq!(s.preferences.lighting_value(&key(id)), Some(raw));
                s.session.units[0].reading.as_mut().unwrap().serial_confirmed = false;
                assert!(s.lighting_entry().is_none());
                s.edit_pad(id, 8, Edit::Control(Change::Toggle), w, cx);
                assert!(s.lighting.3[id].fields[8].enabled);
                let live = s.live.as_ref().unwrap();
                assert!(live.test_command.is_none());
                assert_eq!(live.test_scans, 0);
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find("pad-save").is_none());
        })
        .unwrap();
    }
}
