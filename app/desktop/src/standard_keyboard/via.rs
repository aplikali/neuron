//! Native VIA actions use the physical ANSI matrix, independently of local labels and bindings.
use super::*;
use editor::Op;
use neuron_devices::via::{self, Change};
use neuron_io::ViaSnapshot;

#[derive(Clone, PartialEq, Eq)]
pub enum Panel {
    Loading(u64),
    Message(String),
    View(View),
}

#[derive(Clone, PartialEq, Eq)]
pub struct View {
    snapshot: ViaSnapshot,
    layer: usize,
    selected: Option<usize>,
    picking: bool,
    choice: Option<u16>,
    saved: bool,
}

impl View {
    fn edit(&self, to: u16) -> Option<Change> {
        let edit = Change { layer: self.layer, position: self.selected?, to };
        self.snapshot.map.accepts(edit).then_some(edit)
    }
}

// Stable physical positions in VIA order. Never derive a write address from screen coordinates.
const ROWS: [&str; 6] = [
    "escape f1 f2 f3 f4 f5 f6 f7 f8 f9 f10 f11 f12 print_screen insert delete",
    "grave 1 2 3 4 5 6 7 8 9 0 minus equal backspace page_up",
    "tab q w e r t y u i o p left_bracket right_bracket backslash page_down",
    "caps_lock a s d f g h j k l semicolon quote enter home",
    "left_shift z x c v b n m comma period slash right_shift up end",
    "left_control left_alt left_gui space right_gui fn right_control left down right",
];

const EXTRA: [&[u16]; 2] = [
    &[0x68, 0x69, 0x6a, 0x6b, 0x6c, 0x6d, 0x6e, 0x6f, 0x70, 0x71, 0x72, 0x73, 0xe6],
    &[0xa8, 0xaa, 0xa9, 0xac, 0xae, 0xab, 0xad, 0xbe, 0xbd, 0, 1],
];

fn caps() -> impl Iterator<Item = (&'static str, Cap)> {
    ROWS.iter().flat_map(|row| row.split_whitespace()).map(|name| {
        let cap = match name {
            "fn" => Cap { x: 11., y: 5., width: 1., height: 1. },
            "print_screen" => Cap { x: 13., y: 0., width: 1., height: 1. },
            "caps_lock" => Cap { x: 0., y: 3., width: 1.75, height: 1. },
            _ => Board::Air75.layout(false)[&Key::from_name(name).unwrap()],
        };
        (name, cap)
    })
}

fn physical(name: &str) -> String {
    match name {
        "fn" => "Fn".into(),
        "print_screen" => "Capture".into(),
        _ => model::key_label(Key::from_name(name).unwrap()),
    }
}

fn label(code: u16) -> String {
    match code {
        0x46 => return "Impr.".into(),
        0x47 => return "Défil.".into(),
        0x64 => return "ISO".into(),
        0xe4..=0xe7 => return model::key_label(Key(code)),
        _ => {}
    }
    if let Some(name) = Key(code).name() {
        let key = model::key_label(Key(code));
        return air75_legend(name).unwrap_or_else(|| legend(name, &key)).into();
    }
    match code {
        0 => "Off",
        1 => "▽",
        0xa8 => "Muet",
        0xa9 => "Vol +",
        0xaa => "Vol −",
        0xab => "Suiv.",
        0xac => "Préc.",
        0xad => "Stop",
        0xae => "▶ / Ⅱ",
        0xbd => "☀ +",
        0xbe => "☀ −",
        0x5220..=0x523f => return format!("Fn {}", code - 0x5220),
        0x7821 => "RGB",
        0x7823 => "Teinte",
        0x7827 => "LED +",
        0x7828 => "LED −",
        0x7829 => "Vit. +",
        0x782a => "Vit. −",
        0x7e02 => "2,4 G",
        0x7e03 => "BT 1",
        0x7e04 => "BT 2",
        0x7e05 => "BT 3",
        0x7e06 => "Mission",
        0x7e07 => "Rech.",
        0x7e08 => "Siri",
        0x7e0a => "Écran",
        0x7e0b => "Zone",
        0x7e0c => "Côté +",
        0x7e0d => "Côté −",
        0x7e0e => "Mode",
        0x7e0f => "Coul.",
        0x7e10 => "Vit. +",
        0x7e11 => "Vit. −",
        0x7e12 => "Reset",
        0x7e13 => "Veille",
        0x7e14 => "Batt.",
        0x7e15 => "NPD",
        _ => return format!("{code:04X}"),
    }
    .into()
}

impl Studio {
    pub(crate) fn via_available(&self) -> bool {
        let u = self.session.unit();
        u.id.0 == via::AIR75 && Board::for_unit(u) == Board::Air75
    }

    pub(crate) fn via_button(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = self.theme;
        button("via", "Mémoire du clavier · VIA", cx, Self::open_via)
            .h(px(32.))
            .px(px(10.))
            .bg(rgb(t.panel))
            .hover(move |d| d.bg(rgb(t.hover)))
            .child(icon("keyboard", 15., t.sub))
            .child(bold("Clavier · VIA", 12., t.text))
    }

    fn via_wired(&self) -> bool {
        self.page == Page::Configure
            && self.via_available()
            && self.session.device_ready()
            && self.session.unit().reading.as_ref().is_some_and(|r| r.via_usb)
    }

    pub(crate) fn open_via(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.is_saving() {
            return;
        }
        if !self.via_wired() {
            let message = "Branche le clavier en USB et passe en mode filaire. Ferme ce panneau puis utilise ⌘R. \
                En Bluetooth, les affectations Neuron restent disponibles.";
            self.open_op(Op::Via(Panel::Message(message.into())), w, cx);
            return;
        }
        let Some(live) = &mut self.live else { return };
        live.preview_token += 1;
        let token = live.preview_token;
        let reader = live.reader.clone();
        self.open_op(Op::Via(Panel::Loading(token)), w, cx);
        let Some(reader) = reader else { return };
        let task = cx.background_spawn(async move { reader.via_keymap() });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |studio, cx| studio.finish_via(token, result, cx));
        })
        .detach();
    }

    pub(crate) fn finish_via(&mut self, token: u64, result: Result<ViaSnapshot, String>, cx: &mut Context<Self>) {
        if self.modal != Some(Op::Via(Panel::Loading(token))) {
            return;
        }
        self.modal = Some(Op::Via(match result {
            Err(e) => Panel::Message(e),
            Ok(snapshot) => {
                Panel::View(View { snapshot, layer: 0, selected: None, picking: false, choice: None, saved: false })
            }
        }));
        cx.notify();
    }

    fn save_via(&mut self, cx: &mut Context<Self>) {
        if self.is_saving() || !self.via_wired() {
            return;
        }
        let Some(Op::Via(Panel::View(v))) = &self.modal else { return };
        let Some(edit) = v.choice.and_then(|to| v.edit(to)) else { return };
        if !v.picking {
            return;
        }
        let Some(live) = &mut self.live else { return };
        let Some(reader) = live.reader.clone() else { return };
        let snapshot = v.snapshot.clone();
        self.modal = None;
        live.pending = Some("Sauvegarde et écriture sur le NuPhy… Ne débranche pas le clavier.");
        let task = cx.background_spawn(async move { reader.save_via(snapshot, edit) });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |studio, cx| {
                if let Some(live) = &mut studio.live {
                    live.pending = None;
                }
                studio.modal = Some(Op::Via(match result {
                    Err(e) => Panel::Message(e),
                    Ok(snapshot) => Panel::View(View {
                        snapshot,
                        layer: edit.layer,
                        selected: Some(edit.position),
                        picking: false,
                        choice: None,
                        saved: true,
                    }),
                }));
                cx.notify();
            });
        })
        .detach();
    }

    fn via_view(&mut self) -> Option<&mut View> {
        if let Some(Op::Via(Panel::View(v))) = &mut self.modal { Some(v) } else { None }
    }

    fn via_grid(&self, v: &View, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let mut grid = div().relative().w_full().h(px(294.));
        for (i, (name, cap)) in caps().enumerate() {
            let code = if v.picking { Key::from_name(name).map(Key::usage) } else { v.snapshot.map.code(v.layer, i) };
            let Some(code) = code else { continue };
            let caption = label(code);
            let font = if caption.chars().count() > 4 && cap.width == 1. {
                10.
            } else if caption.len() > 2 {
                12.
            } else {
                14.
            };
            let title = if v.picking {
                model::key_label(Key(code))
            } else {
                format!("{} · {} · 0x{code:04X}", physical(name), caption)
            };
            let selected = if v.picking { v.choice == Some(code) } else { v.selected == Some(i) };
            let ink = if selected {
                t.bg
            } else if code <= 1 {
                t.dim
            } else {
                t.text
            };
            grid = grid.child(
                button(("via-key", i), title.clone(), cx, move |s, _, _| {
                    if let Some(v) = s.via_view() {
                        if v.picking {
                            v.choice = Some(code);
                        } else {
                            v.selected = Some(i);
                            v.saved = false;
                        }
                    }
                })
                .absolute()
                .left(px(1. + cap.x * 49.))
                .top(px(cap.y * 49.))
                .w(px(cap.width * 49. - 4.))
                .h(px(45.))
                .aria_selected(selected)
                .bg(rgb(if selected { t.green } else { t.raised }))
                .when(!selected, |b| b.hover(move |d| d.bg(rgb(t.hover))))
                .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
                .child(bold(caption, font, ink).whitespace_nowrap()),
            );
        }
        grid
    }

    pub(crate) fn via_panel(&self, panel: &Panel, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let v = match panel {
            Panel::Loading(_) => return col().child(text("Lecture des couches VIA…", 14., t.sub)),
            Panel::Message(e) => return col().child(text(e.clone(), 14., t.sub)),
            Panel::View(v) => v,
        };
        let map = &v.snapshot.map;
        let mut body = col().gap(px(12.));
        let mut bar = row().gap(px(5.));
        if v.picking {
            bar = bar.child(bold("Nouvelle affectation", 14., t.text)).child(gap()).child(text(
                "Positions US · Couche ".to_owned() + &v.layer.to_string(),
                13.,
                t.sub,
            ));
        } else {
            bar = bar.child(bold("Couche", 13., t.sub)).child(gap());
            for layer in 0..map.layers.len() {
                let on = layer == v.layer;
                bar = bar.child(
                    button(("via-layer", layer), format!("Couche {layer}"), cx, move |s, _, _| {
                        if let Some(v) = s.via_view() {
                            v.layer = layer;
                            v.saved = false;
                        }
                    })
                    .aria_selected(on)
                    .w(px(32.))
                    .h(px(30.))
                    .bg(rgb(if on { t.green } else { t.raised }))
                    .child(bold(layer.to_string(), 13., if on { t.bg } else { t.text })),
                );
            }
            bar = bar.child(gap()).child(text(format!("USB · VIA {}", map.version), 12., t.sub));
        }
        body = body.child(bar).child(self.via_grid(v, cx));
        if v.picking {
            for codes in EXTRA {
                let mut strip = row().gap(px(4.));
                for &code in codes {
                    if code == 1 && v.layer == 0 {
                        continue;
                    }
                    let title = match code {
                        0 => "Aucune".into(),
                        1 => "Hériter".into(),
                        0xe6 => "⌥ D".into(),
                        _ => label(code),
                    };
                    let on = v.choice == Some(code);
                    strip = strip.child(
                        button(("via-extra", usize::from(code)), title.clone(), cx, move |s, _, _| {
                            if let Some(v) = s.via_view() {
                                v.choice = Some(code);
                            }
                        })
                        .flex_1()
                        .h(px(28.))
                        .bg(rgb(if on { t.green } else { t.raised }))
                        .aria_selected(on)
                        .child(bold(title, 12., if on { t.bg } else { t.text })),
                    );
                }
                body = body.child(strip);
            }
        }
        let mut footer = row().gap(px(10.));
        if let Some(i) = v.selected {
            let code = map.code(v.layer, i).unwrap();
            let source = physical(caps().nth(i).unwrap().0);
            let detail = format!("{} · {} (0x{code:04X})", source, label(code));
            footer = footer.child(bold(detail, 13., t.text));
            if v.picking {
                let enabled = v.choice.is_some_and(|to| v.edit(to).is_some()) && self.via_wired();
                if let Some(to) = v.choice {
                    footer = footer.child(bold(format!("→ {} (0x{to:04X})", label(to)), 13., t.green));
                }
                footer = footer
                    .child(gap())
                    .child(
                        button("via-cancel", "Annuler", cx, |s, _, _| {
                            if let Some(v) = s.via_view() {
                                v.picking = false;
                                v.choice = None;
                            }
                        })
                        .h(px(34.))
                        .px(px(12.))
                        .child(bold("Annuler", 13., t.sub)),
                    )
                    .child(
                        button("via-save", "Écrire sur le clavier", cx, move |s, _, cx| {
                            if enabled {
                                s.save_via(cx)
                            }
                        })
                        .h(px(34.))
                        .px(px(14.))
                        .bg(rgb(if enabled { t.green } else { t.raised }))
                        .child(bold(
                            "Écrire sur le clavier",
                            13.,
                            if enabled { t.bg } else { t.dim },
                        )),
                    );
            } else {
                if v.saved {
                    footer = footer.child(bold("Enregistré et vérifié", 13., t.green));
                }
                footer = footer.child(gap());
                if map.editable(v.layer, i) {
                    footer = footer.child(
                        button("via-edit", "Modifier", cx, |s, _, _| {
                            if let Some(v) = s.via_view() {
                                v.picking = true;
                                v.saved = false;
                            }
                        })
                        .h(px(34.))
                        .px(px(14.))
                        .bg(rgb(t.raised))
                        .child(bold("Modifier", 13., t.text)),
                    );
                } else {
                    footer = footer.child(text("Lecture seule", 13., t.sub));
                }
            }
        } else {
            footer = footer.child(text("Choisis une touche pour voir son affectation.", 13., t.sub));
        }
        let note = if v.picking {
            "Une seule touche sera modifiée. Neuron sauvegarde toutes les couches avant l’écriture."
        } else {
            "▽ Hérite des couches actives inférieures. Changer de couche ici ne l’active pas sur le clavier."
        };
        body.child(line(t)).child(footer.h(px(34.))).child(text(note, 12., t.sub))
    }
}

#[cfg(feature = "snapshots")]
pub(crate) fn sample() -> ViaSnapshot {
    let mut layers = vec![[1; via::CELLS]; 8];
    for (i, (name, _)) in caps().enumerate() {
        let (r, c) = via::POSITIONS[i];
        layers[0][usize::from(r) * via::COLS + usize::from(c)] = match name {
            "fn" => 0x5221,
            "print_screen" => 0x7e0b,
            "f1" => 0xbe,
            "f2" => 0xbd,
            "f3" => 0x7e06,
            "f4" => 0x7e07,
            "f5" => 0x7e08,
            "f6" => 0x7e15,
            "f7" => 0xac,
            "f8" => 0xae,
            "f9" => 0xab,
            "f10" => 0xa8,
            "f11" => 0xaa,
            "f12" => 0xa9,
            _ => Key::from_name(name).unwrap().usage(),
        };
    }
    ViaSnapshot::preview(via::Keymap { version: 12, layers })
}

#[cfg(test)]
mod tests {
    use super::{EXTRA, Key, caps, via};

    #[test]
    fn via_edge_positions_match_the_air75_definition() {
        let names: Vec<_> = caps().map(|(name, _)| name).collect();
        assert_eq!(names.len(), via::POSITIONS.len());
        assert_eq!(names[via::FN], "fn");
        for (name, expected) in [
            ("print_screen", (2, 14)),
            ("insert", (0, 15)),
            ("delete", (0, 14)),
            ("page_up", (1, 16)),
            ("page_down", (2, 16)),
            ("home", (1, 15)),
            ("end", (2, 15)),
            ("a", (3, 1)),
            ("enter", (3, 13)),
            ("fn", (5, 10)),
            ("right_control", (3, 14)),
            ("up", (4, 14)),
            ("left", (5, 13)),
            ("down", (5, 14)),
            ("right", (5, 15)),
        ] {
            let position = names.iter().position(|&s| s == name).unwrap();
            assert_eq!(via::POSITIONS[position], expected, "{name}");
        }
    }

    #[test]
    fn via_picker_can_restore_every_editable_keycode() {
        let mut choices: std::collections::BTreeSet<u16> =
            caps().filter_map(|(name, _)| Key::from_name(name).map(Key::usage)).collect();
        choices.extend(EXTRA.into_iter().flatten().copied());
        for layer in [7, 0] {
            if layer == 0 {
                choices.remove(&1);
            }
            let editable = (0..=u16::MAX).filter(|&code| via::assignable(layer, code));
            assert_eq!(choices, editable.collect());
        }
    }
}
