//! Local designs only. The profile preview, device readings and hardware command
//! queue are deliberately separate from this editor.
mod apply;
mod pad;
pub(crate) use pad::PadReview;
mod picker;
pub(crate) use apply::LightReview;
mod comparison;
mod library;
use super::*;
use gpui_kit::component::{
    input::Input,
    slider::{Slider, SliderEvent, SliderState},
};
use std::collections::BTreeMap;

#[derive(Default)]
pub(crate) struct Designs(
    BTreeMap<String, Design>,
    library::Library,
    BTreeMap<String, neuron_io::LightingFrame>,
    BTreeMap<String, pad::Pad>,
);

impl Designs {
    pub(crate) fn escape_library(&mut self) -> bool {
        self.1.cancel_edit() || self.close_library()
    }

    pub(crate) fn close_library(&mut self) -> bool {
        let open = self.1.is_open();
        if open {
            self.1.close();
        }
        open
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Motion {
    Fixed,
    Breathing,
    Spectrum,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Light {
    motion: Motion,
    color: u32,
    level: u8,
    enabled: bool,
}

impl Light {
    // One preference per zone. The marker distinguishes black at 0% from
    // an absent preference. Preserve the original fixed-color encoding.
    fn encode(self) -> isize {
        let marker = match self.motion {
            Motion::Fixed => 1,
            Motion::Breathing => 3,
            Motion::Spectrum => 5,
        };
        (marker << 32) | (isize::from(self.enabled) << 31) | ((self.level as isize) << 24) | self.color as isize
    }

    fn decode(value: isize) -> Option<Self> {
        let level = ((value >> 24) & 127) as u8;
        let motion = match value >> 32 {
            1 => Motion::Fixed,
            3 => Motion::Breathing,
            5 => Motion::Spectrum,
            _ => return None,
        };
        (level <= 100).then_some(Self {
            motion,
            color: (value & 0xffffff) as u32,
            level,
            enabled: value & (1 << 31) != 0,
        })
    }

    fn ink(self, phase: f32) -> u32 {
        if !self.enabled {
            return 0;
        }
        // One spectrum cycle or two smooth breaths per loop. Phase zero
        // also provides a steady preview when macOS reduces motion.
        let (rgb, intensity) = match self.motion {
            Motion::Fixed => (self.color, 1.),
            Motion::Breathing => (self.color, 0.55 + 0.45 * (phase * 2. * std::f32::consts::TAU).cos()),
            Motion::Spectrum => (u32::from(hsla(phase.fract(), 1., 0.5, 1.).to_rgb()) >> 8, 1.),
        };
        let level = intensity * self.level as f32 / 100.;
        u32::from_be_bytes(rgb.to_be_bytes().map(|c| (c as f32 * level).round() as u8))
    }
}

fn zone_dot(light: Option<Light>, size: f32, t: Palette) -> Div {
    let dot = div().size(px(size)).rounded_full().border_1().border_color(rgb(t.dim));
    match light {
        Some(l) if l.enabled && l.motion != Motion::Fixed => {
            let end = if l.motion == Motion::Spectrum { 0.56 } else { 0.25 };
            dot.bg(linear_gradient(135., linear_color_stop(rgb(l.ink(0.)), 0.), linear_color_stop(rgb(l.ink(end)), 1.)))
        }
        _ => dot.bg(rgb(light.map_or(0, |l| l.ink(0.)))),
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
    motion: Motion,
    hex: Entity<InputState>,
    level: Entity<SliderState>,
    enabled: bool,
    saved: Option<Light>,
    initial: Light,
    picker: picker::Color,
    drag: Rc<Cell<Option<bool>>>,
}

impl Field {
    fn new(saved: Option<Light>, w: &mut Window, cx: &mut Context<Studio>) -> Self {
        let light = saved.unwrap_or(Self::sample());
        let hex = Studio::editor_field(format!("#{:06X}", light.color), w, cx);
        let level = cx.new(|_| SliderState::new().min(0.).max(100.).step(1.).default_value(light.level as f32));
        cx.subscribe(&level, |_, _, _: &SliderEvent, cx| cx.notify()).detach();
        Self {
            hex,
            level,
            motion: light.motion,
            enabled: light.enabled,
            saved,
            initial: light,
            picker: picker::Color::from_rgb(light.color, Default::default()),
            drag: Default::default(),
        }
    }

    fn sample() -> Light {
        Light { motion: Motion::Fixed, color: SWATCHES[4], level: 80, enabled: true }
    }

    fn percent(&self, cx: &App) -> u8 {
        self.level.read(cx).value().start().round() as u8
    }

    fn value(&self, cx: &App) -> Option<Light> {
        let color = parse_hex(&self.hex.read(cx).value())?;
        Some(Light { motion: self.motion, color, level: self.percent(cx), enabled: self.enabled })
    }

    fn paint(&mut self, color: u32, w: &mut Window, cx: &mut Context<Studio>) {
        self.picker = picker::Color::from_rgb(color, self.picker);
        self.hex.update(cx, |f, cx| f.set_value(format!("#{color:06X}"), w, cx));
    }

    fn set(&mut self, light: Light, w: &mut Window, cx: &mut Context<Studio>) {
        self.paint(light.color, w, cx);
        self.motion = light.motion;
        self.enabled = light.enabled;
        self.level.update(cx, |s, cx| s.set_value(light.level as f32, w, cx));
    }
}

struct Design {
    fields: [Field; 3],
    selected: usize,
    // Copy prepares a single review of the visible zones. Never carry this
    // scope across a plate change or a new dialog.
    copied: Option<(usize, Light)>,
}

impl Design {
    fn copied_to_all(&self, count: usize, cx: &App) -> bool {
        self.copied.is_some_and(|(zones, light)| {
            zones == count && self.fields[..count].iter().all(|f| f.value(cx) == Some(light))
        })
    }
}

#[derive(Clone, Copy)]
enum Change {
    Select(usize),
    Toggle,
    Paint(u32),
    Pick(picker::Color),
    Animate(Motion),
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
                Op::Brightness(_, State::Ready(data) | State::Import(data))
                | Op::LightingPreview(_, State::Ready(data))
                | Op::LightingComparison(_, data),
            ) => match data {
                MouseLighting::Naga { plate12, .. } => plate12.is_some(),
                MouseLighting::NagaColors { plate12, .. } => plate12.is_some(),
                _ => false,
            },
            _ => unit.reading.as_ref().and_then(|r| r.naga_plate_buttons) == Some(12),
        };
        if plate { 3 } else { 2 }
    }

    pub(crate) fn lighting_tabs(&self, target: &LightingTarget, state: &State, cx: &Context<Self>) -> Div {
        #[derive(Clone, Copy, PartialEq)]
        enum Tab {
            Read,
            Preview,
            Compare,
        }
        if self.lighting.1.is_open() {
            return div();
        }
        let current = match self.modal {
            Some(Op::LightingPreview(..)) => Tab::Preview,
            Some(Op::LightingComparison(..)) => Tab::Compare,
            _ => Tab::Read,
        };
        let t = self.theme;
        let mut tabs = segments(t);
        for (id, label, tab) in [
            ("lighting-preview", "Personnaliser", Tab::Preview),
            ("lighting-read", "Sur la souris", Tab::Read),
            ("lighting-compare", "Comparer", Tab::Compare),
        ] {
            if tab == Tab::Compare && !matches!(state, State::Ready(_)) {
                continue;
            }
            let selected = current == tab;
            let target = target.clone();
            let original = self.modal.clone();
            let state = state.clone();
            let enabled = !matches!(state, State::Loading(_) | State::Import(_))
                && self.brightness_target().as_ref() == Some(&target)
                && (tab != Tab::Compare || self.can_read_brightness(&target));
            tabs = tabs.child(
                segment_with_click(t, selected, enabled, id, label, cx, move |s, event, w, cx| {
                    if selected
                        || !enabled
                        || event.click_count() != 1
                        || s.modal != original
                        || s.brightness_target().as_ref() != Some(&target)
                    {
                        return;
                    }
                    let op = match tab {
                        Tab::Read => {
                            s.lighting.close_library();
                            Op::Brightness(target.clone(), state.clone())
                        }
                        Tab::Preview => {
                            s.prepare_design(&target, w, cx);
                            Op::LightingPreview(target.clone(), state.clone())
                        }
                        Tab::Compare => {
                            let State::Ready(data) = state else { return };
                            if s.lighting.1.is_open() || !s.can_read_brightness(&target) {
                                return;
                            }
                            if current == Tab::Read {
                                s.prepare_design(&target, w, cx);
                            }
                            Op::LightingComparison(target.clone(), data)
                        }
                    };
                    s.open_op(op, w, cx);
                })
                .px(px(11.))
                .child(bold(label, 13., t.segment_ink(selected))),
            );
        }
        tabs
    }

    pub(super) fn prepare_design(&mut self, target: &LightingTarget, w: &mut Window, cx: &mut Context<Self>) {
        self.lighting.close_library();
        let k = key(target);
        let n = self.zone_count();
        let design = self.lighting.0.entry(k.clone()).or_insert_with(|| Design {
            fields: std::array::from_fn(|i| {
                let saved = self.preferences.light_zone(&format!("{k}.{i}")).and_then(Light::decode);
                Field::new(saved, w, cx)
            }),
            selected: 0,
            copied: None,
        });
        design.copied = None;
        for field in &design.fields {
            field.drag.set(None);
        }
        if design.selected >= n {
            design.selected = 0;
        }
    }

    pub(super) fn import_fixed(
        &mut self,
        target: &LightingTarget,
        data: MouseLighting,
        fixed: [Option<u32>; 3],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prepare_design(target, w, cx);
        let count = self.zone_count();
        let Some(design) = self.lighting.0.get_mut(&key(target)) else { return };
        let Some(first) = fixed[..count].iter().position(Option::is_some) else { return };
        design.selected = first;
        for (f, color) in design.fields[..count].iter_mut().zip(fixed) {
            if let Some(color) = color {
                f.motion = Motion::Fixed;
                f.paint(color, w, cx);
                // The imported color is already on this zone of the mouse.
                f.initial.color = color;
                f.initial.motion = Motion::Fixed;
            }
        }
        self.open_op(Op::LightingPreview(target.clone(), State::Ready(data)), w, cx);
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
            || self.lighting.1.is_open()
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
            Change::Select(i) if i < count => {
                design.selected = i;
                design.copied = None;
            }
            Change::Select(_) => return,
            Change::Toggle => fields[index].enabled = !fields[index].enabled,
            Change::Animate(motion) => fields[index].motion = motion,
            Change::Pick(color) => {
                fields[index].picker = color;
                fields[index].paint(color.rgb(), w, cx);
            }
            Change::Paint(color) => fields[index].paint(color, w, cx),
            Change::Copy => {
                let Some(light) = fields[index].value(cx) else { return };
                design.copied = Some((count, light));
                for f in fields {
                    f.set(light, w, cx);
                }
            }
            Change::Restore => {
                design.copied = None;
                for f in fields {
                    f.initial = f.saved.unwrap_or(Field::sample());
                    f.set(f.initial, w, cx);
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
    fn light_controls(
        &self,
        field: &Field,
        heading: Div,
        caption: &'static str,
        cx: &Context<Self>,
        apply: impl Fn(&mut Studio, Change, &mut Window, &mut Context<Studio>) + Clone + 'static,
    ) -> Div {
        let t = self.theme;
        let value = field.value(cx);
        let edit = |change| {
            let apply = apply.clone();
            move |s: &mut Studio, w: &mut Window, cx: &mut Context<Studio>| apply(s, change, w, cx)
        };
        let mut motions = segments(t);
        for (i, (label, motion)) in
            [("Fixe", Motion::Fixed), ("Respiration", Motion::Breathing), ("Spectre", Motion::Spectrum)]
                .into_iter()
                .enumerate()
        {
            let selected = field.motion == motion;
            motions = motions.child(
                segment_with_enabled(
                    t,
                    selected,
                    value.is_some() || motion != Motion::Spectrum,
                    ("light-motion", i),
                    label,
                    cx,
                    edit(Change::Animate(motion)),
                )
                .flex_1()
                .child(bold(label, 13., t.segment_ink(selected))),
            );
        }
        let mut palette = row().justify_between();
        for (j, color) in SWATCHES.into_iter().enumerate() {
            let selected = value.is_some_and(|v| v.color == color);
            palette = palette.child(
                button(("light-swatch", j), format!("#{color:06X}"), cx, edit(Change::Paint(color)))
                    .aria_selected(selected)
                    .size(px(22.))
                    .rounded_full()
                    .border_1()
                    .border_color(rgb(if selected { t.text } else { t.panel }))
                    .hover(move |d| d.border_color(rgb(t.sub)))
                    .child(div().size(px(16.)).rounded_full().bg(rgb(color))),
            );
        }
        let toggle = if field.enabled { "Éteindre" } else { "Allumer" };
        let colors = if field.motion == Motion::Spectrum {
            col()
                .h(px(208.))
                .justify_center()
                .gap(px(12.))
                .child(div().h(px(48.)).child(picker::rainbow()))
                .child(text("Le spectre fait défiler toutes les couleurs dans l’aperçu.", 13., t.sub))
        } else {
            col()
                .gap(px(10.))
                .child(
                    row()
                        .gap(px(8.))
                        .child(
                            div()
                                .size(px(22.))
                                .rounded(px(6.))
                                .border_1()
                                .border_color(rgb(t.stroke))
                                .bg(rgb(value.map_or(t.bg, |v| v.color))),
                        )
                        .child(bold("Couleur", 14., t.text))
                        .child(gap())
                        .child(
                            div()
                                .w(px(114.))
                                .id("light-hex")
                                .test_support()
                                .child(Input::new(&field.hex).aria_label("Couleur hexadécimale")),
                        ),
                )
                .child(self.light_picker(field, cx, apply.clone()))
                .child(palette)
        };
        col()
            .flex_1()
            .min_w_0()
            .gap(px(10.))
            .child(heading)
            .child(motions)
            .child(colors)
            .child(
                row()
                    .gap(px(10.))
                    .child(icon("sun", 16., t.sub))
                    .child(bold(caption, 13., t.text))
                    .child(text(format!("{} %", field.percent(cx)), 13., t.sub))
                    .child(gap())
                    .child(
                        button("light-toggle", toggle, cx, edit(Change::Toggle))
                            .h(px(26.))
                            .px(px(10.))
                            .bg(rgb(t.raised))
                            .hover(move |d| d.bg(rgb(t.hover)))
                            .child(bold(toggle, 12., t.text)),
                    ),
            )
            .child(
                div()
                    .h(px(22.))
                    .id("light-slider")
                    .test_support()
                    .child(Slider::new(&field.level).accessibility_label("Luminosité en pourcentage")),
            )
    }

    pub(crate) fn lighting_preview(&self, target: &LightingTarget, cx: &Context<Self>) -> Div {
        let t = self.theme;
        if self.brightness_target().as_ref() != Some(target) {
            return text("La souris a changé. Rouvre l’aperçu pour retrouver ton brouillon.", 13., t.sub);
        }
        if self.lighting.1.is_open() {
            return self.lighting_library(target, cx);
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
        let lights = design.fields.each_ref().map(|field| field.value(cx));
        let ink = move |i: usize, phase: f32| lights[i].map_or(0, |light| light.ink(phase));
        if let Some(art) = &self.art {
            let plate = naga && count == 3;
            let scale = if plate { 0.6 } else { 0.69 };
            let x = if plate { 103. } else { (272. - 270. * scale) / 2. };
            let y = (322. - 440. * scale) / 2.;
            let image = if naga { &art.naga } else { &art.mouse };
            let top = div()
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
            scene = scene.child(top);
            if plate {
                scene = scene.child(
                    img(art.sides[2].image.clone()).absolute().left(px(5.)).top(px(23.)).w(px(108.)).h(px(276.)),
                );
            }
            let render = move |overlay: Div, phase| {
                let mut top = div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(270. * scale))
                    .h(px(440. * scale))
                    .child(mask(&wheel, ink(0, phase)))
                    .child(mask(&logo, ink(1, phase)));
                if !naga {
                    top =
                        top.child(mask("M12 302Q16 317 55 371C96 430 177 462 229 383Q246 354 248 312", ink(2, phase)));
                }
                let mut overlay = overlay.child(top);
                if plate {
                    for (i, (x, y, _)) in naga::TWELVE.iter().enumerate() {
                        overlay = overlay.child(
                            bold((i + 1).to_string(), 9., ink(2, phase))
                                .absolute()
                                .left(px(5. + x * 0.6 - 8.))
                                .top(px(23. + y * 0.6 - 7.))
                                .w(px(16.))
                                .text_center(),
                        );
                    }
                }
                overlay
            };
            let overlay = div().absolute().inset_0().size_full();
            let animating =
                lights[..count].iter().flatten().any(|l| l.enabled && l.level != 0 && l.motion != Motion::Fixed);
            scene = if animating {
                let animation = Animation::new(std::time::Duration::from_secs(8)).repeat_synced().with_max_fps(24.);
                scene.child(overlay.with_animation("lighting-animation", animation, render))
            } else {
                scene.child(render(overlay, 0.))
            };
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
                    .gap(px(5.))
                    .child(zone_dot(lights[i], 10., t))
                    .child(bold(name, 13., t.segment_ink(i == index))),
            );
        }
        let invalid = fields.iter().position(|f| f.value(cx).is_none());
        let dirty = fields.iter().any(|f| f.value(cx) != Some(f.saved.unwrap_or(Field::sample())));
        let saved = fields.iter().any(|f| f.saved.is_some());
        let can_save = invalid.is_none() && fields.iter().any(|f| f.value(cx) != f.saved);
        let status = match invalid {
            Some(i) => format!("{} · Saisis une couleur au format #RRGGBB.", names[i]),
            None if dirty => "Brouillon modifié".into(),
            None if !can_save && self.live.is_none() => "Enregistré pour la session".into(),
            None if !can_save => "Enregistré sur ce Mac".into(),
            None if saved => "Brouillon local".into(),
            _ => "Exemple à personnaliser".into(),
        };
        let restore = if saved { "Restaurer" } else { "Réinitialiser" };
        let save = if self.live.is_none() { "Garder en démo" } else { "Enregistrer sur ce Mac" };
        let local = field.motion != Motion::Fixed;
        let copy =
            if design.copied_to_all(count, cx) { "Copié sur toutes les zones" } else { "Copier sur toutes les zones" };
        let heading = row().child(bold(names[index], 16., t.text)).child(gap()).child(
            button("light-copy", copy, cx, edit(Change::Copy))
                .h(px(28.))
                .px(px(8.))
                .when(value.is_none(), |d| d.opacity(0.45).cursor_default())
                .hover(move |d| d.bg(rgb(t.hover)))
                .child(icon("copy", 14., t.sub))
                .child(bold(copy, 12., t.sub)),
        );
        let caption = if naga && index == 2 { "Luminosité de l’aperçu" } else { "Luminosité" };
        let mouse = target.clone();
        let controls = self.light_controls(field, heading, caption, cx, move |s, change, w, cx| {
            s.edit_lighting(&mouse, count, index, change, w, cx)
        });
        let mode = if self.live.is_none() { "Simulation" } else { "Aperçu local" };
        let detail = if target.active.is_some() && !self.color_read_available(target) {
            "Récepteur requis pour appliquer"
        } else if naga && index == 2 && !field.enabled {
            "Allume la plaque pour lui appliquer une couleur"
        } else if naga && index == 2 && local {
            "Choisis Fixe pour appliquer à la plaque"
        } else if naga && index == 2 && design.level_only(count, cx) {
            "Luminosité de la plaque en aperçu seul"
        } else if local {
            "Animation visible uniquement ici"
        } else if naga && count == 2 {
            "Seule la plaque 12 boutons a un éclairage"
        } else if naga && index == 2 {
            "Plaque 12 · Couleur fixe uniquement"
        } else {
            "La souris reste inchangée"
        };
        let note = format!("{mode} · {detail}");
        let save_design = edit(Change::Save);
        let restore_design = edit(Change::Restore);
        let footer = row()
            .gap(px(8.))
            .child(
                text(status.clone(), 12., if invalid.is_some() { t.text } else { t.sub })
                    .min_w_0()
                    .flex_1()
                    .id("light-status")
                    .test_support()
                    .aria_label(status),
            )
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
                .bg(rgb(t.raised))
                .when(!can_save, |d| d.cursor_default().opacity(0.42))
                .when(can_save, |d| d.hover(move |d| d.bg(rgb(t.hover))))
                .child(bold(save, 13., t.text)),
            )
            .when_some(self.review_lighting_button(target, cx), |row, button| row.child(button));
        col()
            .gap(px(12.))
            .child(
                row()
                    .gap(px(12.))
                    .child(bold(self.session.unit().name.clone(), 14., t.text).truncate())
                    .child(gap())
                    .child(text(note.clone(), 13., t.sub).id("light-context").test_support().aria_label(note))
                    .children([("light-presets", "Ambiances", true), ("light-library", "Modèles", false)].map(
                        |(id, name, presets)| {
                            button_with_click(id, name, cx, move |s, e, w, cx| {
                                if e.click_count() == 1 {
                                    s.open_lighting_library(presets, w, cx);
                                }
                            })
                            .h(px(30.))
                            .px(px(10.))
                            .bg(rgb(t.raised))
                            .hover(move |d| d.bg(rgb(t.hover)))
                            .when(!presets, |d| d.child(icon("layers", 14., t.sub)))
                            .child(bold(name, 13., t.text))
                        },
                    )),
            )
            .child(
                row()
                    .gap(px(26.))
                    .child(col().w(px(272.)).flex_shrink_0().gap(px(10.)).child(scene).child(zones))
                    .child(controls),
            )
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
