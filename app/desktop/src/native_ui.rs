//! Native firmware actions have different semantics and encodings from Neuron bindings.
use super::*;
use editor::Op;
use gpui_kit::component::input::Input;
use inspector::{Kind, Picker};
use native::Value;
use neuron_core::{LayerMode, MediaKey};
use neuron_devices::{defy::KeymapKey as K, razer::mapping::Action as R};

impl Studio {
    pub fn native_bar(&self, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let s = &self.session;
        if !s.has_native() {
            return row().gap(px(7.)).child(icon("cpu", 16., t.dim)).child(text("Appareils", 13., t.sub));
        }
        let count = s.native_count();
        let enabled = s.can_save_native();
        let mut bar = row().gap(px(5.));
        for (id, name, redo) in [("undo-2", "Annuler   ⌘Z", false), ("redo-2", "Rétablir   ⇧⌘Z", true)] {
            bar = bar.child(if s.draft().is_some_and(|d| d.can_undo(redo)) {
                tool(id, name, t, cx, move |s, _, cx| s.undo(redo, cx)).into_any_element()
            } else {
                row().justify_center().size(px(32.)).opacity(0.38).child(icon(id, 16., t.dim)).into_any_element()
            });
        }
        let label = match count {
            0 => "Mémoire native".into(),
            1 => "1 modification".into(),
            n => format!("{n} modifications"),
        };
        bar.when(count > 0, |d| d.child(text(label, 12., t.sub).mr(px(6.)))).child(
            button("save-native", "Écrire sur l’appareil", cx, move |s, w, cx| {
                if enabled {
                    s.open_op(Op::SaveNative, w, cx)
                }
            })
            .h(px(33.))
            .px(px(14.))
            .bg(rgb(if enabled { t.text } else { t.raised }))
            .when(!enabled, |d| d.cursor_default())
            .when(enabled, |d| d.hover(|h| h.opacity(0.88)))
            .tooltip(|w, cx| Tooltip::new("Vérifier et écrire les modifications   ⌘S").build(w, cx))
            .child(bold("Écrire sur l’appareil", 13., if enabled { t.bg } else { t.dim })),
        )
    }
    pub fn native_value(&self, p: &Picker, cx: &App) -> Result<Option<Value>, String> {
        let defy = self.session.unit().kind == Device::Keyboard;
        Ok(match p.kind {
            Kind::Keys => match p.binding() {
                Some(Binding::Keys { keys }) => Some(Value::combo(keys, defy)?),
                _ => None,
            },
            Kind::Off => Some(if defy { Value::Key(K::Disabled) } else { Value::Button(R::Disabled) }),
            Kind::Inherit => Some(Value::Key(K::Transparent)),
            Kind::Other if matches!(p.native, Some(Value::Button(R::DpiClutch { .. }))) => {
                let error = "DPI de 100 à 30 000";
                let x = p.dpi.as_ref().and_then(|f| Self::read_dpi(f, cx)).ok_or(error)?;
                let y = p.dpi_y.as_ref().map_or(Some(x), |f| Self::read_dpi(f, cx)).ok_or(error)?;
                let action = R::DpiClutch { x, y };
                action.check().map_err(|_| error)?;
                Some(Value::Button(action))
            }
            _ => p.native.clone(),
        })
    }

    fn native_options(&self, p: &Picker) -> Vec<Value> {
        match p.kind {
            Kind::Mouse => [1, 2, 3, 4, 5, 9, 10, 0x68, 0x69]
                .into_iter()
                .map(|button| Value::Button(R::MouseButton { button }))
                .collect(),
            Kind::Media => [
                MediaKey::PlayPause,
                MediaKey::NextTrack,
                MediaKey::PreviousTrack,
                MediaKey::Mute,
                MediaKey::VolumeUp,
                MediaKey::VolumeDown,
                MediaKey::BrightnessUp,
                MediaKey::BrightnessDown,
            ]
            .into_iter()
            .filter_map(|media| {
                if self.session.unit().kind == Device::Keyboard {
                    let key = K::Media { media };
                    key.code().ok().map(|_| Value::Key(key))
                } else {
                    let action = R::Media { media };
                    action.check().ok().map(|_| Value::Button(action))
                }
            })
            .collect(),
            Kind::Layer => (1..=self.session.layer_count() as u8)
                .map(|layer| Value::Key(K::Layer { layer, mode: p.layer_mode }))
                .collect(),
            Kind::Other if self.session.unit().kind == Device::Keyboard => {
                let Some(Ok(stored)) = &p.stored else { return vec![] };
                (1..=stored.superkeys.len().min(128) as u8)
                    .map(|number| K::Superkey { number })
                    .chain((1..=stored.macros.len().min(128) as u8).map(|number| K::Macro { number }))
                    .map(Value::Key)
                    .collect()
            }
            Kind::Other => {
                let mut actions = vec![R::Profile { step: 4 }, R::Profile { step: 3 }];
                if self.session.active_layer() == 0 {
                    actions.insert(0, R::Hypershift);
                }
                if self.session.unit().reading.as_ref().unwrap().mouse {
                    let s = &self.session;
                    let current = s.native_change(s.selected).cloned().or_else(|| s.original(s.selected));
                    let (x, y) = match current {
                        Some(Value::Button(R::DpiClutch { x, y })) => (x, y),
                        _ => (400, 400),
                    };
                    let interval = match current {
                        Some(Value::Button(R::SideScroll { interval, .. })) => interval,
                        _ => 0x14,
                    };
                    actions.extend([
                        R::Dpi { step: 1 },
                        R::Dpi { step: 2 },
                        R::Dpi { step: 6 },
                        R::DpiClutch { x, y },
                        R::ScrollMode,
                        R::SideScroll { direction: 0x68, interval },
                        R::SideScroll { direction: 0x69, interval },
                    ]);
                }
                actions.into_iter().map(Value::Button).collect()
            }
            _ => vec![],
        }
    }

    pub fn device_dialog(&self, p: &Picker, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let s = &self.session;
        let title = match p.kind {
            Kind::Text | Kind::Profile | Kind::Device | Kind::Script => unreachable!("Neuron-only actions"),
            Kind::Keys => "Raccourci clavier",
            Kind::Layer => "Changer de couche",
            Kind::Other if s.unit().kind == Device::Keyboard => "Superkeys et macros du Defy",
            Kind::Other => "Fonctions de l’appareil",
            Kind::Off => "Désactiver cette entrée ?",
            Kind::Mouse => "Boutons et défilement",
            Kind::Media => "Commandes multimédias",
            Kind::Inherit => "Hériter des couches inférieures ?",
        };
        let mut panel = col()
            .occlude()
            .w(px(500.))
            .rounded(px(16.))
            .bg(rgb(t.panel))
            .border_1()
            .border_color(rgb(t.stroke))
            .p(px(24.))
            .gap(px(15.))
            .child(row().child(bold(title, 18., t.text)).child(gap()).child(tool(
                "x",
                "Fermer",
                t,
                cx,
                Self::close_picker,
            )))
            .child(
                text(format!("{}   /   {}   /   {}", s.unit().name, s.native_name(), s.control().name), 13., t.sub)
                    .truncate(),
            );
        if p.kind == Kind::Keys {
            panel = panel.child(self.keys_panel(p, cx));
        } else {
            if p.kind == Kind::Layer {
                let mut modes = row().gap(px(6.));
                for (i, (mode, name)) in
                    [(LayerMode::MoveTo, "Aller à"), (LayerMode::Hold, "Maintenir"), (LayerMode::Toggle, "Basculer")]
                        .into_iter()
                        .enumerate()
                {
                    let on = mode == p.layer_mode;
                    modes = modes.child(
                        button(("native-mode", i), name, cx, move |studio, _, _| {
                            let picker = studio.picker.as_mut().unwrap();
                            picker.layer_mode = mode;
                            if let Some(Value::Key(K::Layer { mode: m, .. })) = &mut picker.native {
                                *m = mode;
                            }
                        })
                        .flex_1()
                        .h(px(34.))
                        .bg(rgb(if on { t.tint } else { t.raised }))
                        .child(bold(name, 13., if on { t.accent } else { t.sub })),
                    );
                }
                panel = panel.child(modes);
            }
            let options = self.native_options(p);
            if options.is_empty() && p.kind == Kind::Other && s.unit().kind == Device::Keyboard {
                let message = match &p.stored {
                    None => "Lecture de la mémoire du clavier…",
                    Some(Err(e)) => e.as_str(),
                    Some(Ok(_)) => "Aucune superkey ni macro enregistrée dans ce clavier.",
                };
                panel = panel.child(text(message.to_owned(), 13., t.sub));
            }
            if !options.is_empty() {
                // Leave room for all five gestures at the minimum window height.
                let height = if p.stored.is_some() {
                    236.
                } else if p.kind == Kind::Other {
                    396.
                } else {
                    260.
                };
                let mut list = col().id("native-options").max_h(px(height)).overflow_y_scroll().gap(px(4.));
                for (i, v) in options.into_iter().enumerate() {
                    let label = if let Value::Key(K::Layer { layer, .. }) = &v {
                        s.layer_name((*layer - 1) as usize).to_string()
                    } else if matches!(v, Value::Button(R::DpiClutch { .. })) {
                        "Maintenir les DPI".into()
                    } else if matches!(v, Value::Button(R::ScrollMode)) {
                        "Changer le mode de la molette".into()
                    } else {
                        v.label()
                    };
                    let on = p.native.as_ref() == Some(&v);
                    list = list.child(
                        button(("native-choice", i), label.clone(), cx, move |studio, w, cx| {
                            let p = studio.picker.as_mut().unwrap();
                            p.native = Some(v.clone());
                            if let Value::Button(R::DpiClutch { x, y }) = v {
                                let field = p.dpi.get_or_insert_with(|| Self::dpi_field(x, w, cx));
                                if x != y {
                                    p.dpi_y.get_or_insert_with(|| Self::dpi_field(y, w, cx));
                                }
                                field.update(cx, |f, cx| {
                                    f.focus(w, cx);
                                    f.select_all(w, cx);
                                });
                            } else {
                                w.focus(&studio.focus, cx);
                            }
                        })
                        .aria_selected(on)
                        .h(px(36.))
                        .px(px(12.))
                        .bg(rgb(if on { t.tint } else { t.raised }))
                        .hover(move |h| h.bg(rgb(t.hover)))
                        .child(bold(label, 13., if on { t.accent } else { t.text }).truncate())
                        .child(gap())
                        .when(on, |d| d.child(icon("check", 15., t.accent))),
                    );
                }
                panel = panel.child(list);
            }
        }
        if matches!(p.native, Some(Value::Button(R::DpiClutch { .. })))
            && let Some(x) = &p.dpi
        {
            let field = |f, label| div().w(px(96.)).child(Input::new(f).aria_label(label));
            let mut fields = row().gap(px(8.));
            if let Some(y) = &p.dpi_y {
                fields = fields
                    .child(bold("X", 13., t.sub))
                    .child(field(x, "DPI X"))
                    .child(bold("Y", 13., t.sub))
                    .child(field(y, "DPI Y"));
            } else {
                fields = fields.child(field(x, "DPI maintenus"));
            }
            panel = panel.child(fields.child(text("DPI jusqu’au relâchement", 13., t.sub)));
        }
        let value = self.native_value(p, cx);
        panel = panel.children(match &value {
            Ok(Some(Value::Key(K::Superkey { number }))) => p.superkey_preview(*number, s, t),
            Ok(Some(Value::Key(K::Macro { number }))) => p.macro_preview(*number, t),
            _ => None,
        });
        let enabled = matches!(value, Ok(Some(_))) && !p.recording;
        let label = match value {
            Ok(Some(v)) => v.label(),
            Ok(None) => "Aucune sélection".into(),
            Err(e) => e,
        };
        panel = panel.child(line(t)).child(
            row()
                .gap(px(8.))
                .child(text(label, 13., t.accent))
                .child(gap())
                .child(
                    button("cancel", "Annuler", cx, Self::close_picker)
                        .h(px(35.))
                        .px(px(9.))
                        .child(bold("Annuler", 13., t.sub)),
                )
                .child(
                    button("apply", "Modifier le brouillon", cx, Self::apply)
                        .h(px(35.))
                        .px(px(13.))
                        .bg(rgb(t.text))
                        .when(!enabled, |d| d.cursor_default().opacity(0.35))
                        .child(bold("Modifier le brouillon", 13., t.bg)),
                ),
        );
        row()
            .absolute()
            .size_full()
            .justify_center()
            .child(
                div()
                    .id("shade")
                    .absolute()
                    .size_full()
                    .occlude()
                    .bg(rgba(0x040608a8))
                    .on_click(cx.listener(|s, _, w, cx| s.close_picker(w, cx))),
            )
            .child(panel)
    }
}
