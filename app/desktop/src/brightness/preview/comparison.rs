//! Compare the last reading with the proposed control values. Neither a
//! stored level nor a live setting measures the light emitted by an LED.
use super::*;

fn effect_delta(effect: Effect, desired: Light) -> &'static str {
    if effect == Effect::Other {
        return "Non comparable";
    }
    match (effect, desired.motion) {
        (Effect::Static([r, g, b]), Motion::Fixed) => {
            if u32::from_be_bytes([0, r, g, b]) == desired.color {
                "Même RVB"
            } else {
                "RVB différent"
            }
        }
        (Effect::Breathing, Motion::Breathing) | (Effect::Spectrum, Motion::Spectrum) => "Même type d’effet",
        (Effect::Off, _) => "État différent",
        _ => "Effet différent",
    }
}

fn local_label(light: Light) -> String {
    match light.motion {
        Motion::Fixed => format!("#{:06X}", light.color),
        Motion::Breathing => format!("Respiration · #{:06X}", light.color),
        Motion::Spectrum => "Spectre".into(),
    }
}

fn sample(label: String, color: Option<u32>, t: Palette) -> Div {
    row()
        .gap(px(7.))
        .w(px(177.))
        .when_some(color, |d, c| {
            d.child(div().size(px(15.)).rounded(px(4.)).border_1().border_color(rgb(t.dim)).bg(rgb(c)))
        })
        .child(bold(label, 13., t.text).truncate())
}

impl Studio {
    pub(crate) fn lighting_comparison(&self, target: &LightingTarget, data: MouseLighting, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let naga = matches!(data, MouseLighting::Naga { .. } | MouseLighting::NagaColors { .. });
        if self.is_saving() {
            return text("Enregistrement en cours…", 13., t.sub);
        }
        if self.inventory_pending() {
            return text("Actualisation en attente. Ferme cette fenêtre pour la terminer.", 13., t.sub);
        }
        let Some(design) = self
            .lighting
            .0
            .get(&key(target))
            .filter(|_| self.can_read_brightness(target) && naga == target.active.is_none())
        else {
            return text("La souris ou le profil a changé. Rouvre les réglages pour refaire la lecture.", 13., t.sub);
        };
        let effects = zone_effects(data);
        let levels = match data {
            MouseLighting::Naga { wheel, logo, plate12 } => [Some(wheel), Some(logo), plate12],
            MouseLighting::Basilisk { wheel, logo, underglow } => [Some(wheel), Some(logo), Some(underglow)],
            _ => [None; 3],
        };
        let context = match target.active {
            Some(n) => format!("Profil {n} · actif lors de la lecture"),
            None if effects.is_some() => "Naga · Lecture expérimentale à confirmer".into(),
            None => "Naga · Récepteur HyperSpeed".into(),
        };
        let kind = if effects.is_some() { "Effets" } else { "Luminosité" };
        let mode = if self.live.is_none() { "Simulation" } else { "Dernière lecture" };
        let context = format!("{mode} · {kind} · {context}");
        let mut page = col()
            .gap(px(12.))
            .child(bold(self.session.unit().name.clone(), 15., t.text).truncate())
            .child(text(context.clone(), 13., t.sub).id("comparison-light-context").test_support().aria_label(context))
            .child(line(t))
            .child(
                row()
                    .gap(px(8.))
                    .px(px(10.))
                    .child(text("Zone", 12., t.sub).w(px(126.)))
                    .child(
                        text(
                            if !naga && effects.is_none() { "Profil enregistré" } else { "Dernière lecture" },
                            12.,
                            t.sub,
                        )
                        .w(px(177.)),
                    )
                    .child(text("Dans l’éditeur", 12., t.sub).w(px(177.)))
                    .child(text("Résultat", 12., t.sub)),
            );
        for (i, zone) in
            ["Molette", "Logo", if naga { "Plaque 12" } else { "Contour du socle" }].into_iter().enumerate()
        {
            let field = &design.fields[i];
            let (read, actual, local, desired, delta) = if i >= self.zone_count() {
                ("Non lue".into(), None, "Masquée".into(), None, "Non comparable")
            } else if let Some(effects) = effects {
                let effect = effects[i];
                let color = match effect {
                    Some(Effect::Static([r, g, b])) => Some(u32::from_be_bytes([0, r, g, b])),
                    _ => None,
                };
                let (local, desired, delta) = if !field.enabled {
                    let delta = match effect {
                        None | Some(Effect::Other) => "Non comparable",
                        Some(Effect::Off) => "Éteint des deux côtés",
                        _ => "État différent",
                    };
                    ("Éteint".into(), None, delta)
                } else if let Some(light) = field.value(cx) {
                    (
                        local_label(light),
                        (light.motion != Motion::Spectrum).then_some(light.color),
                        effect.map_or("Non comparable", |e| effect_delta(e, light)),
                    )
                } else {
                    ("À corriger".into(), None, "Non comparable")
                };
                (effect_label(effect), color, local, desired, delta)
            } else {
                let read = levels[i].map_or_else(|| "Non lue".into(), |b| format!("{b} / 255"));
                let local = if field.enabled { format!("{} %", field.percent(cx)) } else { "Éteint".into() };
                if naga && i == 2 {
                    (read, None, local, None, "Aperçu seul")
                } else {
                    let level = field.requested_level(cx);
                    let delta = match levels[i] {
                        None => "Non comparable",
                        Some(b) if b == level => "Même niveau",
                        Some(b) if b < level => "Plus élevé dans l’éditeur",
                        Some(_) => "Plus faible dans l’éditeur",
                    };
                    (read, None, format!("{level} / 255 · {local}"), None, delta)
                }
            };
            let label = format!("{zone} · {read} · {local} · {delta}");
            let target = target.clone();
            let original = self.modal.clone();
            let editable = i < self.zone_count();
            page = page.child(
                row()
                    .gap(px(8.))
                    .px(px(10.))
                    .h(px(48.))
                    .rounded(px(8.))
                    .bg(rgb(t.raised))
                    .id(("comparison-light", i))
                    .test_support()
                    .aria_label(label)
                    .child(bold(zone, 13., t.text).w(px(126.)))
                    .child(sample(read, actual, t))
                    .child(sample(local, desired, t))
                    .child(text(delta, 12., t.sub))
                    .child(gap())
                    .when(editable, |row| {
                        row.child(
                            button_with_click(
                                ("edit-light-zone", i),
                                format!("Modifier · {zone}"),
                                cx,
                                move |s, e, w, cx| {
                                    if e.click_count() == 1
                                        && s.modal == original
                                        && s.can_read_brightness(&target)
                                        && i < s.zone_count()
                                    {
                                        s.prepare_design(&target, w, cx);
                                        if let Some(design) = s.lighting.0.get_mut(&key(&target)) {
                                            design.selected = i;
                                            s.open_op(Op::LightingPreview(target.clone(), State::Ready(data)), w, cx);
                                        }
                                    }
                                },
                            )
                            .size(px(30.))
                            .hover(move |d| d.bg(rgb(t.hover)))
                            .tooltip(move |w, cx| Tooltip::new(format!("Modifier · {zone}")).build(w, cx))
                            .child(icon("pen-line", 15., t.sub)),
                        )
                    }),
            );
        }
        let note = if effects.is_some() {
            "La comparaison porte sur la couleur fixe ou le type d’effet."
        } else if naga {
            "Le niveau proposé est comparé au dernier niveau lu en direct. La luminosité de la plaque reste locale."
        } else {
            "Le niveau proposé est comparé au profil enregistré. L’éclairage en direct peut être différent."
        };
        page = page.child(line(t)).child(text(note, 13., t.sub));
        if naga && effects.is_some() {
            page = page.child(text("Les valeurs lues peuvent différer de l’éclairage actuel de la Naga.", 13., t.sub));
        }
        page
    }
}
