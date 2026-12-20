//! Local designs only. The profile preview, device readings and hardware command
//! queue are deliberately separate from this editor.
use super::*;
use gpui_kit::component::{
    input::Input,
    slider::{Slider, SliderEvent, SliderState},
};
use std::collections::BTreeMap;

#[derive(Default)]
pub(crate) struct Designs(BTreeMap<String, Design>);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Light {
    color: u32,
    level: u8,
    enabled: bool,
}

impl Light {
    // One preference per zone. The marker distinguishes black at 0% from
    // an absent preference. Unknown versions and invalid levels are ignored.
    fn encode(self) -> isize {
        (1 << 32) | (isize::from(self.enabled) << 31) | ((self.level as isize) << 24) | self.color as isize
    }

    fn decode(value: isize) -> Option<Self> {
        let level = ((value >> 24) & 127) as u8;
        (value >> 32 == 1 && level <= 100).then_some(Self {
            color: (value & 0xffffff) as u32,
            level,
            enabled: value & (1 << 31) != 0,
        })
    }

    fn ink(self) -> u32 {
        if !self.enabled {
            return 0;
        }
        let scaled = self.color.to_be_bytes().map(|c| ((c as u16 * self.level as u16 + 50) / 100) as u8);
        u32::from_be_bytes(scaled)
    }
}

fn parse_hex(value: &str) -> Option<u32> {
    let v = value.trim();
    let v = v.strip_prefix('#').unwrap_or(v);
    if v.len() != 6 || !v.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(v, 16).ok()
}

const SWATCHES: [u32; 18] = [
    0xff475e, 0xff863b, 0xffcf40, 0x97e74b, 0x28d891, 0x32d4f4, 0x548bff, 0xa579ff, 0xfa68c4, 0xff9d9d, 0xffc393,
    0xffeda2, 0xcdf9a1, 0x95f6da, 0xa3e9ff, 0xabc4ff, 0xe6b8ff, 0xffffff,
];

struct Field {
    hex: Entity<InputState>,
    level: Entity<SliderState>,
    enabled: bool,
    saved: Option<Light>,
}

impl Field {
    fn new(saved: Option<Light>, w: &mut Window, cx: &mut Context<Studio>) -> Self {
        let light = saved.unwrap_or(Self::sample());
        let hex = Studio::editor_field(format!("#{:06X}", light.color), w, cx);
        let level = cx.new(|_| SliderState::new().min(0.).max(100.).step(1.).default_value(light.level as f32));
        cx.subscribe(&level, |_, _, _: &SliderEvent, cx| cx.notify()).detach();
        Self { hex, level, enabled: light.enabled, saved }
    }

    fn sample() -> Light {
        Light { color: SWATCHES[4], level: 80, enabled: true }
    }

    fn percent(&self, cx: &App) -> u8 {
        self.level.read(cx).value().start().round() as u8
    }

    fn value(&self, cx: &App) -> Option<Light> {
        let color = parse_hex(&self.hex.read(cx).value())?;
        Some(Light { color, level: self.percent(cx), enabled: self.enabled })
    }

    fn paint(&self, color: u32, w: &mut Window, cx: &mut Context<Studio>) {
        self.hex.update(cx, |f, cx| f.set_value(format!("#{color:06X}"), w, cx));
    }

    fn set(&mut self, light: Light, w: &mut Window, cx: &mut Context<Studio>) {
        self.paint(light.color, w, cx);
        self.enabled = light.enabled;
        self.level.update(cx, |s, cx| s.set_value(light.level as f32, w, cx));
    }
}

struct Design {
    fields: [Field; 3],
    selected: usize,
}

#[derive(Clone, Copy)]
enum Change {
    Select(usize),
    Toggle,
    Paint(u32),
    Copy,
    Restore,
    Save,
}

fn key(t: &LightingTarget) -> String {
    let model = if t.active.is_some() { "Basilisk" } else { "Naga" };
    format!("LightingPreview.{model}.{}", t.unit)
}

impl Studio {
    fn zone_count(&self) -> usize {
        let unit = self.session.unit();
        if unit.kind != Device::Naga {
            return 3;
        }
        // An explicit successful reading in this dialog also checked the plate.
        // Inventory refreshes are deferred until the dialog closes.
        let plate = match &self.modal {
            Some(
                Op::Brightness(_, State::Ready(MouseLighting::Naga { plate12, .. }))
                | Op::LightingPreview(_, State::Ready(MouseLighting::Naga { plate12, .. })),
            ) => plate12.is_some(),
            _ => unit.reading.as_ref().and_then(|r| r.naga_plate_buttons) == Some(12),
        };
        if plate { 3 } else { 2 }
    }

    pub(crate) fn lighting_tabs(&self, target: &LightingTarget, state: &State, cx: &Context<Self>) -> Div {
        let preview = matches!(self.modal, Some(Op::LightingPreview(..)));
        let t = self.theme;
        let mut tabs = segments(t);
        for (id, label, local) in [("lighting-read", "Lecture", false), ("lighting-preview", "Aperçu local", true)] {
            let selected = preview == local;
            let target = target.clone();
            let enabled = !matches!(state, State::Loading(_)) && self.brightness_target().as_ref() == Some(&target);
            tabs = tabs.child(
                segment_with_enabled(t, selected, enabled, id, label, cx, move |s, w, cx| {
                    if selected || s.brightness_target().as_ref() != Some(&target) {
                        return;
                    }
                    match &s.modal {
                        Some(Op::Brightness(shown, state))
                            if local && shown == &target && !matches!(state, State::Loading(_)) =>
                        {
                            let k = key(shown);
                            let n = s.zone_count();
                            let design = s.lighting.0.entry(k.clone()).or_insert_with(|| Design {
                                fields: std::array::from_fn(|i| {
                                    let saved = s.preferences.light_zone(&format!("{k}.{i}")).and_then(Light::decode);
                                    Field::new(saved, w, cx)
                                }),
                                selected: 0,
                            });
                            if design.selected >= n {
                                design.selected = 0;
                            }
                            s.open_op(Op::LightingPreview(target.clone(), state.clone()), w, cx);
                        }
                        Some(Op::LightingPreview(shown, state)) if !local && shown == &target => {
                            s.open_op(Op::Brightness(target.clone(), state.clone()), w, cx);
                        }
                        _ => {}
                    }
                })
                .px(px(11.))
                .child(bold(label, 13., t.segment_ink(selected))),
            );
        }
        tabs
    }

    fn edit_lighting(
        &mut self,
        expected: &LightingTarget,
        count: usize,
        index: usize,
        change: Change,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(&self.modal, Some(Op::LightingPreview(t, _)) if t == expected)
            || self.brightness_target().as_ref() != Some(expected)
            || self.zone_count() != count
        {
            return;
        }
        let k = key(expected);
        let Some(design) = self.lighting.0.get_mut(&k) else { return };
        if design.selected.min(count - 1) != index {
            return;
        }
        let fields = &mut design.fields[..count];
        match change {
            Change::Select(i) if i < count => design.selected = i,
            Change::Select(_) => return,
            Change::Toggle => fields[index].enabled = !fields[index].enabled,
            Change::Paint(color) => fields[index].paint(color, w, cx),
            Change::Copy => {
                let Some(light) = fields[index].value(cx) else { return };
                for f in fields {
                    f.set(light, w, cx);
                }
            }
            Change::Restore => {
                for f in fields {
                    f.set(f.saved.unwrap_or(Field::sample()), w, cx);
                }
            }
            Change::Save => {
                if fields.iter().any(|f| f.value(cx).is_none()) {
                    return;
                }
                for (i, f) in fields.iter_mut().enumerate() {
                    let light = f.value(cx).unwrap();
                    self.preferences.save_light_zone(&format!("{k}.{i}"), light.encode());
                    f.saved = Some(light);
                }
            }
        }
        w.focus(&self.focus, cx);
        cx.notify();
    }
}

impl Studio {
    pub(crate) fn lighting_preview(&self, target: &LightingTarget, cx: &Context<Self>) -> Div {
        let t = self.theme;
        if self.brightness_target().as_ref() != Some(target) {
            return text("La souris a changé. Rouvre l’aperçu pour retrouver ton brouillon.", 13., t.sub);
        }
        let Some(design) = self.lighting.0.get(&key(target)) else {
            return text("Aperçu indisponible. Rouvre les réglages de la souris.", 13., t.sub);
        };
        let naga = target.active.is_none();
        let count = self.zone_count();
        let fields = &design.fields[..count];
        let index = design.selected.min(count - 1);
        let field = &fields[index];
        let value = field.value(cx);
        let names = ["Molette", "Logo", if naga { "Plaque 12" } else { "Socle" }];
        let edit = |change| {
            let target = target.clone();
            move |s: &mut Studio, w: &mut Window, cx: &mut Context<Studio>| {
                s.edit_lighting(&target, count, index, change, w, cx);
            }
        };
        let mut zones = segments(t);
        let mut scene = div().relative().flex_shrink_0().w(px(272.)).h(px(322.)).rounded(px(12.)).bg(rgb(t.bg));
        let ink = |i: usize| fields[i].value(cx).map_or(0, Light::ink);
        if let Some(art) = &self.art {
            let plate = naga && count == 3;
            let scale = if plate { 0.6 } else { 0.69 };
            let x = if plate { 103. } else { (272. - 270. * scale) / 2. };
            let y = (322. - 440. * scale) / 2.;
            let image = if naga { &art.naga } else { &art.mouse };
            let mut top = div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(270. * scale))
                .h(px(440. * scale))
                .child(img(image.clone()).absolute().inset_0().size_full());
            let (wheel_x, wheel_y, logo_x) = if naga { (120., 101., 114.) } else { (145., 121., 144.) };
            let wheel = format!("M{} {}v76 M{} {}v76", wheel_x - 13., wheel_y - 38., wheel_x + 13., wheel_y - 38.);
            let logo =
                format!("M{logo_x} 298l19 11v22l-19 11 -19 -11v-22Z M{logo_x} 320v22m0 -22l-19 -11m19 11l19 -11");
            top = top.child(mask(&wheel, ink(0))).child(mask(&logo, ink(1)));
            if !naga {
                top = top.child(mask("M12 302Q16 317 55 371C96 430 177 462 229 383Q246 354 248 312", ink(2)));
            }
            scene = scene.child(top);
            if plate {
                let mut side = div()
                    .absolute()
                    .left(px(5.))
                    .top(px(23.))
                    .w(px(108.))
                    .h(px(276.))
                    .child(img(art.sides[2].image.clone()).absolute().inset_0().size_full());
                for (i, (x, y, _)) in naga::TWELVE.iter().enumerate() {
                    side = side.child(
                        bold((i + 1).to_string(), 9., ink(2))
                            .absolute()
                            .left(px(x * 0.6 - 8.))
                            .top(px(y * 0.6 - 7.))
                            .w(px(16.))
                            .text_center(),
                    );
                }
                scene = scene.child(side);
            }
            let bottom = if plate { (56., 163., 84., 111.) } else { (x + 143. * scale, y + 402. * scale, 123., 43.) };
            for (i, (mx, my, width, height)) in [
                (x + wheel_x * scale, y + wheel_y * scale, 36., 74. * scale + 14.),
                (x + logo_x * scale, y + 320. * scale, 50., 50.),
                bottom,
            ]
            .into_iter()
            .enumerate()
            .take(count)
            {
                scene = scene.child(
                    button(("light-hit", i), format!("Sélectionner · {}", names[i]), cx, edit(Change::Select(i)))
                        .absolute()
                        .left(px(mx - width / 2.))
                        .top(px(my - height / 2.))
                        .w(px(width))
                        .h(px(height))
                        .border_1()
                        .border_color(if index == i { rgba(0xffffff99) } else { rgba(0) })
                        .hover(|d| d.bg(rgba(0xffffff18))),
                );
            }
        }
        for (i, &name) in names.iter().enumerate().take(count) {
            zones = zones.child(
                segment(t, i == index, ("light-zone", i), name, cx, edit(Change::Select(i)))
                    .flex_1()
                    .gap(px(7.))
                    .child(div().size(px(11.)).rounded_full().border_1().border_color(rgb(t.dim)).bg(rgb(ink(i))))
                    .child(bold(name, 13., t.segment_ink(i == index))),
            );
        }
        let mut palette = col().gap(px(7.));
        for (r, colors) in SWATCHES.chunks(9).enumerate() {
            let mut swatches = row().justify_between();
            for (j, &color) in colors.iter().enumerate() {
                let selected = value.is_some_and(|v| v.color == color);
                swatches = swatches.child(
                    button(("light-swatch", r * 9 + j), format!("#{color:06X}"), cx, edit(Change::Paint(color)))
                        .aria_selected(selected)
                        .size(px(34.))
                        .border_1()
                        .border_color(rgb(if selected { t.text } else { t.panel }))
                        .hover(move |d| d.border_color(rgb(t.sub)))
                        .child(div().size(px(26.)).rounded(px(5.)).bg(rgb(color))),
                );
            }
            palette = palette.child(swatches);
        }
        let invalid = fields.iter().position(|f| f.value(cx).is_none());
        let dirty = fields.iter().any(|f| f.value(cx) != Some(f.saved.unwrap_or(Field::sample())));
        let saved = fields.iter().any(|f| f.saved.is_some());
        let can_save = invalid.is_none() && fields.iter().any(|f| f.value(cx) != f.saved);
        let status = match invalid {
            Some(i) => format!("{} · Saisis une couleur au format #RRGGBB.", names[i]),
            None if dirty => "Brouillon · Conservé jusqu’à la fermeture de Neuron".into(),
            None if !can_save && self.live.is_none() => "Simulation · Modèle enregistré pour la session".into(),
            None if !can_save => "Modèle enregistré sur ce Mac".into(),
            None if saved => "Modèle partiel · Zones à personnaliser".into(),
            _ => "Exemple · Personnalise chaque zone".into(),
        };
        let toggle = if field.enabled { "Éteindre" } else { "Allumer" };
        let restore = if saved { "Restaurer" } else { "Réinitialiser" };
        let save = if self.live.is_none() { "Simuler l’enregistrement" } else { "Enregistrer sur ce Mac" };
        let controls = col()
            .flex_1()
            .gap(px(14.))
            .child(zones)
            .child(
                row().child(bold("Couleur fixe", 14., t.text)).child(gap()).child(
                    div()
                        .w(px(120.))
                        .id("light-hex")
                        .test_support()
                        .child(Input::new(&field.hex).aria_label("Couleur hexadécimale")),
                ),
            )
            .child(palette)
            .child(
                row()
                    .gap(px(10.))
                    .child(bold("Luminosité", 14., t.text))
                    .child(text(format!("{} %", field.percent(cx)), 13., t.sub))
                    .child(gap())
                    .child(
                        button("light-toggle", toggle, cx, edit(Change::Toggle))
                            .h(px(28.))
                            .px(px(10.))
                            .bg(rgb(t.raised))
                            .hover(move |d| d.bg(rgb(t.hover)))
                            .child(bold(toggle, 12., t.text)),
                    ),
            )
            .child(
                div()
                    .h(px(24.))
                    .id("light-slider")
                    .test_support()
                    .child(Slider::new(&field.level).accessibility_label("Luminosité en pourcentage")),
            )
            .child(
                button("light-copy", "Copier sur toutes les zones", cx, edit(Change::Copy))
                    .w_full()
                    .h(px(34.))
                    .bg(rgb(t.raised))
                    .when(value.is_none(), |d| d.cursor_default().opacity(0.5))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .child(icon("copy", 14., t.sub))
                    .child(bold("Copier sur toutes les zones", 13., t.text)),
            );
        let mode = if self.live.is_none() { "Simulation" } else { "Aperçu local" };
        let detail =
            if naga && count == 2 { "Plaque à 12 boutons non détectée" } else { "La souris reste inchangée" };
        let note = format!("{mode} · {detail}");
        let save_design = edit(Change::Save);
        let restore_design = edit(Change::Restore);
        let footer = row()
            .gap(px(8.))
            .child(
                text(status.clone(), 12., if invalid.is_some() { t.text } else { t.sub })
                    .id("light-status")
                    .test_support()
                    .aria_label(status),
            )
            .child(gap())
            .child(
                button("light-restore", restore, cx, move |s, w, cx| {
                    if dirty {
                        restore_design(s, w, cx);
                    }
                })
                .h(px(34.))
                .px(px(10.))
                .when(!dirty, |d| d.cursor_default().opacity(0.5))
                .child(bold(restore, 13., t.sub)),
            )
            .child(
                button("light-save", save, cx, move |s, w, cx| {
                    if can_save {
                        save_design(s, w, cx);
                    }
                })
                .h(px(34.))
                .px(px(13.))
                .bg(rgb(t.text))
                .when(!can_save, |d| d.cursor_default().opacity(0.42))
                .child(bold(save, 13., t.bg)),
            );
        col()
            .gap(px(15.))
            .child(
                row()
                    .gap(px(12.))
                    .child(bold(self.session.unit().name.clone(), 14., t.text).truncate())
                    .child(gap())
                    .child(text(note.clone(), 13., t.sub).id("light-context").test_support().aria_label(note)),
            )
            .child(row().gap(px(26.)).child(scene).child(controls))
            .child(line(t))
            .child(footer)
    }
}

fn mask(path: &str, color: u32) -> Svg {
    let svg_data = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="270" height="440" viewBox="0 0 270 440">
        <g fill="none" stroke="white" stroke-linecap="round" stroke-linejoin="round">
        <path d="{path}" stroke-width="18" opacity=".08"/><path d="{path}" stroke-width="9" opacity=".18"/>
        <path d="{path}" stroke-width="4"/></g></svg>"#
    );
    svg().data(svg_data.as_bytes()).absolute().inset_0().size_full().text_color(rgb(color))
}

#[cfg(all(test, feature = "snapshots"))]
mod tests;
