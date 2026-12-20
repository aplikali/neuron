//! Built-ins live outside the user's model store. They only seed a local draft.
use super::*;

struct Preset {
    name: &'static str,
    colors: [u32; 3],
    motion: Motion,
    level: u8,
}

const PRESETS: [Preset; 6] = [
    Preset { name: "Glacier", colors: [0x93f6ff, 0x548bff, 0xb9acff], motion: Motion::Fixed, level: 75 },
    Preset { name: "Braise", colors: [0xffc460, 0xff6542, 0xe43450], motion: Motion::Breathing, level: 90 },
    Preset { name: "Lagon", colors: [0x9affcc, 0x1ad9bf, 0x168ac7], motion: Motion::Breathing, level: 65 },
    Preset { name: "Néon", colors: [0xff52bb, 0xb274ff, 0x3ce2ff], motion: Motion::Fixed, level: 100 },
    Preset { name: "Sous-bois", colors: [0xe3ed8b, 0x88cc65, 0x32aa85], motion: Motion::Fixed, level: 45 },
    Preset { name: "Veilleuse", colors: [0xffdeab, 0xffa475, 0xf48396], motion: Motion::Fixed, level: 20 },
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Colors,
    Full,
}

impl Preset {
    fn lights(&self, mode: Mode, fields: &[Field], cx: &App) -> Vec<Light> {
        fields
            .iter()
            .zip(self.colors)
            .map(|(field, color)| match mode {
                Mode::Colors => Light { color, motion: field.motion, level: field.percent(cx), enabled: field.enabled },
                Mode::Full => Light { color, motion: self.motion, level: self.level, enabled: true },
            })
            .collect()
    }
}

pub(super) fn apply(index: usize, mode: Mode, fields: &mut [Field], w: &mut Window, cx: &mut Context<Studio>) {
    let Some(preset) = PRESETS.get(index) else { return };
    let lights = preset.lights(mode, fields, cx);
    for (field, light) in fields.iter_mut().zip(lights) {
        field.set(light, w, cx);
    }
}

fn effect(motion: Motion) -> &'static str {
    match motion {
        Motion::Fixed => "Fixe",
        Motion::Breathing => "Respiration",
        Motion::Spectrum => "Spectre",
    }
}

pub(super) fn details(mut content: Div, lights: &[Light], naga: bool, t: Palette) -> Div {
    for (i, &light) in lights.iter().enumerate() {
        let zone = ["Molette", "Logo", if naga { "Plaque 12" } else { "Contour du socle" }][i];
        let status = if light.enabled { "" } else { " · Éteint" };
        let info = format!("{} · #{:06X} · {} %{status}", effect(light.motion), light.color, light.level);
        content = content.child(
            row()
                .gap(px(10.))
                .h(px(34.))
                .child(zone_dot(Some(light), 15., t))
                .child(bold(zone, 13., t.text))
                .child(gap())
                .child(text(info, 13., t.sub)),
        );
    }
    content
}

impl Studio {
    pub(super) fn lighting_presets<F>(
        &self,
        mut page: Div,
        target: &LightingTarget,
        cx: &Context<Self>,
        act: impl Fn(Action) -> F,
    ) -> Div
    where
        F: Fn(&mut Studio, &ClickEvent, &mut Window, &mut Context<Studio>) + 'static,
    {
        let t = self.theme;
        let count = self.zone_count();
        let naga = target.active.is_none();
        let Some(design) = self.lighting.0.get(&key(target)) else { return page };
        let fields = &design.fields[..count];
        if let Some((Action::Preset(i, mode), visible)) = self.lighting.1.panel.as_ref().and_then(|p| p.confirm)
            && visible == count
            && let Some(preset) = PRESETS.get(i)
        {
            let mut modes = segments(t);
            for (choice, label, id) in
                [(Mode::Colors, "Palette", "preset-colors"), (Mode::Full, "Modèle complet", "preset-full")]
            {
                let selected = choice == mode;
                modes = modes.child(
                    segment_with_click(t, selected, true, id, label, cx, act(Action::Preset(i, choice)))
                        .px(px(12.))
                        .child(bold(label, 13., t.segment_ink(selected))),
                );
            }
            let lights = preset.lights(mode, fields, cx);
            let note = match mode {
                Mode::Colors if lights.iter().any(|l| l.motion == Motion::Spectrum) => {
                    "Seules les couleurs changent. En mode Spectre, la couleur reste masquée."
                }
                Mode::Colors => {
                    "Seules les couleurs changent. Les effets, la luminosité et les zones éteintes sont conservés."
                }
                Mode::Full => "Le modèle allume les zones indiquées et remplace leurs couleurs, effets et luminosité.",
            };
            page = page
                .child(row().child(bold(preset.name, 16., t.text)).child(gap()).child(modes))
                .child(text(note, 13., t.sub));
            return details(page, &lights, naga, t).child(line(t)).child(
                row()
                    .gap(px(10.))
                    .child(text("Seul le brouillon de l’aperçu sera modifié.", 13., t.sub))
                    .child(gap())
                    .child(
                        button_with_click("preset-cancel", "Annuler", cx, act(Action::Cancel))
                            .h(px(34.))
                            .px(px(10.))
                            .child(bold("Annuler", 13., t.sub)),
                    )
                    .child(
                        button_with_click("preset-use", "Utiliser dans l’aperçu", cx, act(Action::UsePreset(i, mode)))
                            .h(px(34.))
                            .px(px(12.))
                            .bg(rgb(t.text))
                            .child(bold("Utiliser dans l’aperçu", 13., t.bg)),
                    ),
            );
        }
        let zones = if !naga {
            "Molette, logo et contour du socle"
        } else if count == 3 {
            "Molette, logo et plaque 12"
        } else {
            "Molette et logo"
        };
        page = page
            .child(row().child(bold("Choisis une ambiance", 14., t.text)).child(gap()).child(text(zones, 13., t.sub)));
        for (r, pair) in PRESETS.chunks(2).enumerate() {
            let mut cards = row().gap(px(12.));
            for (j, preset) in pair.iter().enumerate() {
                let i = r * 2 + j;
                let desc = format!("{} · {} %", effect(preset.motion), preset.level);
                let mut strip = row().w_full().h(px(24.)).rounded(px(5.)).overflow_hidden();
                for &color in &preset.colors[..count] {
                    strip = strip.child(div().flex_1().h_full().bg(rgb(color)));
                }
                cards = cards.child(
                    button_with_click(
                        ("light-preset", i),
                        format!("{} · {desc}", preset.name),
                        cx,
                        act(Action::Preset(i, Mode::Colors)),
                    )
                    .flex_1()
                    .flex_col()
                    .p(px(12.))
                    .bg(rgb(t.raised))
                    .hover(move |d| d.bg(rgb(t.hover)))
                    .child(strip)
                    .child(
                        row()
                            .w_full()
                            .child(bold(preset.name, 14., t.text))
                            .child(gap())
                            .child(text(desc, 12., t.sub))
                            .child(icon("chevron-right", 14., t.dim)),
                    ),
                );
            }
            page = page.child(cards);
        }
        page.child(text("Choisis ensuite la palette seule ou le modèle complet dans l’aperçu local.", 13., t.sub))
    }
}
