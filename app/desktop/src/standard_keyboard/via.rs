//! Native VIA actions use the physical ANSI matrix, independently of local labels and bindings.
use super::*;
use editor::Op;
use neuron_devices::via::{self, Change};
use neuron_io::ViaSnapshot;

/// The physical preview is tied to one Raw HID registry entry. Never persist it in a profile.
#[derive(Clone, Default)]
pub(crate) struct Preview {
    pub(crate) connection: Option<u64>,
    request: Option<u64>,
    snapshot: Option<std::sync::Arc<ViaSnapshot>>,
    error: Option<String>,
    workspace: bool,
    pub(super) layer: usize,
    pub(super) reference: bool,
    pub(super) focus: Option<usize>,
    pub(crate) selected: Option<usize>,
    saved: bool,
}

impl Preview {
    pub(crate) fn new(connection: Option<u64>) -> Self {
        Self { connection, ..Default::default() }
    }

    pub(crate) fn select(&mut self, i: usize) {
        self.selected = Some(i);
        self.saved = false;
    }

    pub(crate) fn invalidate(&mut self) {
        self.request = None;
        self.snapshot = None;
        self.error = None;
        self.saved = false;
        self.focus = None;
        self.selected = None;
    }

    pub(crate) fn set(&mut self, result: Result<ViaSnapshot, String>) {
        self.invalidate();
        match result {
            Ok(s) if self.connection == s.connection() && !s.map.layers.is_empty() => {
                self.layer = self.layer.min(s.map.layers.len() - 1);
                self.snapshot = Some(std::sync::Arc::new(s));
            }
            Ok(_) => self.error = Some("Connexion USB modifiée. Actualise avec ⌘R.".into()),
            Err(e) => self.error = Some(e),
        }
    }

    pub(super) fn keys(&self, layer: usize) -> Option<[u16; 84]> {
        let map = &self.snapshot.as_ref()?.map;
        let cells = map.layers.get(layer)?;
        Some(via::POSITIONS.map(|(r, c)| cells[usize::from(r) * via::COLS + usize::from(c)]))
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Panel {
    snapshot: std::sync::Arc<ViaSnapshot>,
    layer: usize,
    selected: usize,
    choice: Option<u16>,
}

impl Panel {
    fn edit(&self, to: u16) -> Option<Change> {
        let edit = Change { layer: self.layer, position: self.selected, to };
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

pub(super) fn caps() -> impl Iterator<Item = (&'static str, Cap)> {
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

pub(super) fn physical(name: &str) -> String {
    match name {
        "fn" => "Fn".into(),
        "print_screen" => "Capture".into(),
        _ => model::key_label(Key::from_name(name).unwrap()),
    }
}

pub(super) fn label(code: u16) -> String {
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

    pub(crate) fn via_preview(&self) -> Option<&Preview> {
        let reading = self.session.units.get(self.session.slot)?.reading.as_ref()?;
        (reading.via_usb && self.session.device_ready()).then_some(&reading.via)
    }

    pub(crate) fn via_preview_mut(&mut self) -> Option<&mut Preview> {
        let reading = self.session.units.get_mut(self.session.slot)?.reading.as_mut()?;
        reading.via_usb.then_some(&mut reading.via)
    }

    pub(crate) fn load_via_preview(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.via_preview() else { return };
        if p.connection.is_none() || p.request.is_some() || p.snapshot.is_some() || p.error.is_some() {
            return;
        }
        let Some(live) = &mut self.live else { return };
        let Some(reader) = live.reader.clone() else { return };
        live.preview_token += 1;
        let token = live.preview_token;
        self.via_preview_mut().unwrap().request = Some(token);
        let task = cx.background_spawn(async move { reader.via_keymap() });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |studio, cx| {
                // A refresh or reconnect invalidates outstanding requests.
                if let Some(read) = studio
                    .session
                    .units
                    .iter_mut()
                    .filter_map(|u| u.reading.as_mut())
                    .find(|r| r.via.request == Some(token))
                {
                    read.via.set(result);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn via_mode(&self) -> bool {
        self.page == Page::Configure && self.via_preview().is_some_and(|p| p.workspace)
    }

    pub(crate) fn set_via_mode(&mut self, on: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.is_saving() {
            return;
        }
        if self.via_preview().is_none() {
            if on {
                self.open_op(Op::Error("Branche le NuPhy en USB, passe en mode filaire et actualise avec ⌘R. En Bluetooth, les affectations Neuron restent disponibles.".into()),w,cx);
            }
            return;
        }
        let p = self.via_preview_mut().unwrap();
        p.workspace = on;
        p.reference = false;
        p.saved = false;
        self.list = false;
        self.key_focus = ControlFocus::None;
        self.hovered = None;
        self.popup = None;
        self.load_via_preview(cx);
        cx.notify();
    }

    pub(crate) fn via_layers(&self, width: f32, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let mut group = row().gap(px(2.)).p(px(3.)).rounded(px(9.)).bg(rgb(t.panel));
        let Some(p) = self.via_preview() else { return group };
        let Some(snapshot) = &p.snapshot else { return row() };
        let count = snapshot.map.layers.len();
        let size = if width < 880. { 26. } else { 32. };
        if width >= 920. {
            group = group.child(text("Couche", 12., t.sub).mx(px(8.)));
        }
        for layer in 0..count {
            let on = p.layer == layer;
            group = group.child(
                button(("via-layer", layer), format!("Couche VIA {layer}"), cx, move |s, _, _| {
                    if let Some(p) = s.via_preview_mut() {
                        p.layer = layer;
                        p.selected = None;
                        p.saved = false;
                    }
                })
                .aria_selected(on)
                .w(px(size))
                .h(px(30.))
                .when(on, |d| d.bg(rgb(t.green)))
                .when(!on, |d| d.hover(move |d| d.bg(rgb(t.hover))))
                .child(bold(layer.to_string(), 13., if on { t.bg } else { t.text })),
            );
        }
        group
    }

    pub(crate) fn via_board(&self, width: f32, height: f32, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let p = self.via_preview().unwrap();
        let mut body = col().flex_1().min_w_0().h_full().child(self.context_bar(width, cx));
        let Some(snapshot) = &p.snapshot else {
            let message = p.error.as_deref().unwrap_or(if p.request.is_some() {
                "Lecture des couches VIA…"
            } else {
                "Branche un seul Air75 V2 en mode filaire, puis actualise avec ⌘R."
            });
            return body.child(row().flex_1().justify_center().child(text(message.to_owned(), 14., t.sub)));
        };
        let map = &snapshot.map;
        let detail = if let Some(i) = p.selected {
            let source = physical(caps().nth(i).unwrap().0);
            let code = map.code(p.layer, i).unwrap();
            let state = if p.saved {
                "Enregistré et vérifié"
            } else if map.editable(p.layer, i) {
                "Modifier"
            } else {
                "Lecture seule"
            };
            format!("{source} → {} · {state}", label(code))
        } else {
            "Sélectionne une touche pour modifier son affectation.".into()
        };
        body = body.child(
            row()
                .flex_1()
                .min_h_0()
                .relative()
                .justify_center()
                .overflow_hidden()
                .child(img(self.grid.clone()).object_fit(ObjectFit::Cover).absolute().size_full())
                .child(self.standard_keyboard(width, height, cx)),
        );
        body.child(
            row()
                .h(px(64.))
                .px(px(INSET))
                .gap(px(12.))
                .child(bold(format!("Couche {}", p.layer), 13., t.text))
                .child(text(detail, 12., if p.saved { t.green } else { t.sub }).truncate())
                .child(gap())
                .child(text("▽ Hériter", 12., t.dim))
                .child(tool("refresh-cw", "Relire le clavier   ⌘R", t, cx, |s, _, cx| s.refresh(cx))),
        )
    }

    pub(crate) fn open_via_at(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.is_saving() || !self.via_mode() {
            return;
        }
        let Some(p) = self.via_preview_mut() else { return };
        let Some(snapshot) = p.snapshot.clone() else { return };
        p.select(i);
        if snapshot.map.editable(p.layer, i) {
            let panel = Panel { snapshot, layer: p.layer, selected: i, choice: None };
            self.open_op(Op::Via(panel), w, cx);
        }
        cx.notify();
    }

    fn save_via(&mut self, cx: &mut Context<Self>) {
        if self.is_saving() || !self.via_mode() {
            return;
        }
        let Some(Op::Via(v)) = &self.modal else { return };
        let Some(edit) = v.choice.and_then(|to| v.edit(to)) else { return };
        let Some(live) = &mut self.live else { return };
        let Some(reader) = live.reader.clone() else { return };
        let snapshot = (*v.snapshot).clone();
        self.modal = None;
        live.pending = Some("Sauvegarde et écriture sur le NuPhy… Ne débranche pas le clavier.");
        let task = cx.background_spawn(async move { reader.save_via(snapshot, edit) });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |studio, cx| {
                if let Some(live) = &mut studio.live {
                    live.pending = None;
                }
                if let Some(p) = studio.via_preview_mut() {
                    p.set(result);
                    if p.snapshot.is_some() {
                        p.saved = true;
                        p.selected = Some(edit.position);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn via_view(&mut self) -> Option<&mut Panel> {
        if let Some(Op::Via(v)) = &mut self.modal { Some(v) } else { None }
    }

    fn via_grid(&self, v: &Panel, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let mut grid = div().relative().w_full().h(px(294.));
        for (i, (name, cap)) in caps().enumerate() {
            let code = if i == via::FN && v.layer == 0 { Some(via::FN1) } else { Key::from_name(name).map(Key::usage) };
            let Some(code) = code else { continue };
            let caption = label(code);
            let font = if caption.chars().count() > 4 && cap.width == 1. {
                10.
            } else if caption.len() > 2 {
                12.
            } else {
                14.
            };
            let title = if code == via::FN1 {
                "Fn 1 · Maintenir pour activer la couche 1".into()
            } else {
                model::key_label(Key(code))
            };
            let selected = v.choice == Some(code);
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
                        v.choice = Some(code);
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
        let v = panel;
        let map = &v.snapshot.map;
        let mut body = col().gap(px(12.));
        let bar = row().child(bold("Nouvelle affectation", 14., t.text)).child(gap()).child(text(
            format!("Positions US · Couche {}", v.layer),
            13.,
            t.sub,
        ));
        body = body.child(bar).child(self.via_grid(v, cx));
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
        let i = v.selected;
        let last_fn = v.layer == 0 && map.last_fn(i);
        let mut footer = row().gap(px(10.));
        let code = map.code(v.layer, i).unwrap();
        let source = physical(caps().nth(i).unwrap().0);
        let detail = format!("{} · {} (0x{code:04X})", source, label(code));
        footer = footer.child(bold(detail, 13., t.text));
        let action = if last_fn && v.choice.is_some_and(|c| c != via::FN1) {
            "Écrire sans Fn 1"
        } else {
            "Écrire sur le clavier"
        };
        let enabled = v.choice.is_some_and(|to| v.edit(to).is_some()) && self.via_mode();
        if let Some(to) = v.choice {
            footer = footer.child(bold(format!("→ {} (0x{to:04X})", label(to)), 13., t.green));
        }
        footer = footer
            .child(gap())
            .child(
                button("via-cancel", "Annuler", cx, |s, w, cx| s.close_op(w, cx))
                    .h(px(34.))
                    .px(px(12.))
                    .child(bold("Annuler", 13., t.sub)),
            )
            .child(
                button("via-save", action, cx, move |s, _, cx| {
                    if enabled {
                        s.save_via(cx)
                    }
                })
                .h(px(34.))
                .px(px(14.))
                .bg(rgb(if enabled { t.green } else { t.raised }))
                .child(bold(action, 13., if enabled { t.bg } else { t.dim })),
            );
        let note = if v.choice == Some(via::FN1) && !map.fn_target(i) {
            if map.editable(1, i) {
                "Pour y placer Fn 1, choisis d’abord Hériter sur la couche 1 de cette touche."
            } else {
                "La couche 1 de cette touche est protégée. Choisis une autre touche qui hérite sur la couche 1."
            }
        } else if last_fn && v.choice.is_some_and(|c| c != via::FN1) {
            "Tu perdras le dernier accès Fn 1 de la couche 0. Pour le déplacer, affecte d’abord Fn 1 à une autre touche."
        } else if last_fn {
            "Maintenir Fn 1 active la couche 1. Pour déplacer Fn 1, affecte-la d’abord à une autre touche de la couche 0."
        } else if v.choice == Some(via::FN1) {
            "Maintenir cette touche activera la couche 1. Tu pourras ensuite réaffecter la touche Fn d’origine."
        } else {
            "Une seule touche sera modifiée. Neuron sauvegarde toutes les couches avant l’écriture."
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
                choices.insert(via::FN1);
            }
            let editable = (0..=u16::MAX).filter(|&code| via::assignable(layer, code));
            assert_eq!(choices, editable.collect());
        }
    }
}
