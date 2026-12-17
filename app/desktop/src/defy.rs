//! Top view of the Defy. Case, key faces and pointer coordinates share one viewBox.
use super::*;
use gpui_kit::base::TestSupportExt;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

const WIDTH: f32 = 1684.;
const HEIGHT: f32 = 1064.;
type XY = (f32, f32);

// Left half, in matrix order. The upper arc runs towards the split, the lower one away from it.
// The large inner paddle reaches below the other keys. Mirror the vertices, never the legends.
const THUMBS: [&[XY]; 8] = [
    &[(367., 440.), (497., 440.), (493., 525.), (356., 525.)],
    &[(508., 440.), (593., 440.), (579., 532.), (501., 525.)],
    &[(602., 441.), (636., 445.), (669., 452.), (701., 464.), (656., 553.), (623., 540.), (586., 533.)],
    &[(708., 469.), (736., 488.), (760., 514.), (781., 544.), (710., 599.), (690., 578.), (662., 557.)],
    &[(624., 661.), (785., 552.), (792., 586.), (792., 614.), (784., 639.), (766., 658.), (664., 720.)],
    &[(586., 541.), (624., 553.), (663., 576.), (699., 608.), (619., 654.), (597., 629.), (562., 612.)],
    &[(499., 532.), (538., 534.), (578., 541.), (555., 610.), (523., 605.), (491., 605.)],
    &[(357., 532.), (492., 532.), (484., 605.), (395., 605.)],
];
const SQUARE: &[XY] = &[(0., 0.), (94., 0.), (94., 94.), (0., 94.)];

// Optical centre, baseline angle and usable width of each sculpted thumb face.
const THUMB_LEGENDS: [(XY, f32, f32); 8] = [
    ((427., 479.), 0., 108.),
    ((545., 481.), 3., 66.),
    ((638., 491.), 15., 69.),
    ((720., 533.), 43., 68.),
    ((715., 643.), 56., 60.),
    ((623., 593.), 31., 76.),
    ((530., 567.), 5., 58.),
    ((432., 565.), 0., 85.),
];

#[derive(Clone, Copy)]
struct Cap {
    origin: XY,
    size: XY,
    shape: &'static [XY],
    mirrored: bool,
}

impl Cap {
    fn new(position: usize) -> Self {
        let row = position / 16;
        let column = position % 16;
        let col = column.min(15 - column);
        let mirrored = column >= 8;
        if row < 4 {
            let x = 68. + 97.5 * col as f32;
            let y = [77., 77., 45., 21., 46., 46., 98.][col] + 97.5 * row as f32;
            return Self {
                origin: (if mirrored { WIDTH - x - 94. } else { x }, y),
                size: (94., 94.),
                shape: SQUARE,
                mirrored: false,
            };
        }
        let shape = THUMBS[col];
        let (mut x, mut y) = (WIDTH, HEIGHT);
        let (mut max_x, mut max_y) = (0_f32, 0_f32);
        for &(a, b) in shape {
            x = x.min(a);
            y = y.min(b);
            max_x = max_x.max(a);
            max_y = max_y.max(b);
        }
        Self { origin: (if mirrored { WIDTH - max_x } else { x }, y), size: (max_x - x, max_y - y), shape, mirrored }
    }

    fn local(&self, (x, y): XY) -> XY {
        if self.shape == SQUARE {
            return (x, y);
        }
        ((if self.mirrored { WIDTH - x } else { x }) - self.origin.0, y - self.origin.1)
    }

    // The rectangular bounds overlap in the thumb fan. Only accept points inside the actual cap.
    fn contains(&self, (x, y): XY) -> bool {
        let (x, y) = (x - self.origin.0, y - self.origin.1);
        if x < 0. || y < 0. || x > self.size.0 || y > self.size.1 {
            return false;
        }
        if self.shape == SQUARE {
            return true;
        }
        let mut inside = false;
        let mut prev = self.local(*self.shape.last().unwrap());
        for &vertex in self.shape {
            let next = self.local(vertex);
            if (prev.1 > y) != (next.1 > y) && x < (next.0 - prev.0) * (y - prev.1) / (next.1 - prev.1) + prev.0 {
                inside = !inside;
            }
            prev = next;
        }
        inside
    }

    // Rotate the two lines together. GPUI reuses the mask across hover and selection changes.
    fn thumb_legend(&self, col: usize, key: &str, input: Option<&str>, color: u32) -> Div {
        let (center, angle, width) = THUMB_LEGENDS[col];
        let (x, y) = self.local(center);
        let angle = if self.mirrored { -angle } else { angle };
        let (w, h) = self.size;
        let line = |text: &str, y: f32, size: f32| {
            let symbol = match text {
                "␣" => Some("M-.39 -.12V.12H.39V-.12"),
                "⌃" => Some("M-.29 .12L0 -.16L.29 .12"),
                _ => None,
            };
            if let Some(path) = symbol {
                return format!(
                    r#"<path transform="translate(0 {y}) scale({size})" d="{path}" fill="none" stroke="black" stroke-width=".1" stroke-linejoin="round" stroke-linecap="round"/>"#
                );
            }
            let limit = (width / 12.) as usize;
            let short = if text.chars().count() > limit {
                format!("{}…", text.chars().take(limit - 1).collect::<String>())
            } else {
                text.to_owned()
            };
            let size = size.min(width / (short.chars().count().max(1) as f32 * 0.75));
            let safe = short.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
            let baseline = y + size * 0.35;
            // Symbol fallback fonts often have no bold weight.
            let stroke = if short.contains(['⌘', '⌥', '⇧', '↩', '↑', '→', '↓', '←', '∅']) {
                size * 0.055
            } else {
                0.
            };
            format!(
                r#"<text y="{baseline}" font-size="{size}" stroke="black" stroke-width="{stroke}" stroke-linejoin="round">{safe}</text>"#
            )
        };
        let original = input.map(|name| line(name, -16., 18.)).unwrap_or_default();
        let assignment = line(key, if input.is_some() { 10. } else { 0. }, 30.);
        let data = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">
                <g transform="translate({x} {y}) rotate({angle})" font-family="Helvetica Neue, Arial, sans-serif" text-anchor="middle">
                    <g font-weight="500" opacity=".74">{original}</g>
                    <g font-weight="700">{assignment}</g>
                </g>
            </svg>"#
        );
        div().absolute().size_full().child(svg().data(data.as_bytes()).size_full().text_color(rgb(color)))
    }

    fn svg(&self, state: State) -> String {
        let (w, h) = self.size;
        let outline = if self.shape == SQUARE {
            r#"<rect id="key" x="4" y="4" width="86" height="86" rx="9"/>"#.to_string()
        } else {
            let points = self
                .shape
                .iter()
                .map(|&v| {
                    let (x, y) = self.local(v);
                    (4. + x * (w - 8.) / w, 4. + y * (h - 8.) / h)
                })
                .collect::<Vec<_>>();
            // Round each corner while following the changing slopes of the thumb fan.
            let toward = |(x, y): XY, (a, b): XY| {
                let t = (6. / (a - x).hypot(b - y)).min(0.45);
                (x + t * (a - x), y + t * (b - y))
            };
            let mut path = String::new();
            for (i, &v) in points.iter().enumerate() {
                use std::fmt::Write;
                let (x, y) = toward(v, points[(i + points.len() - 1) % points.len()]);
                let (a, b) = toward(v, points[(i + 1) % points.len()]);
                let cmd = if i == 0 { 'M' } else { 'L' };
                write!(path, "{cmd}{x} {y}Q{} {} {a} {b}", v.0, v.1).unwrap();
            }
            format!(r#"<path id="key" d="{path}Z"/>"#)
        };
        let (cx, cy) = (w / 2., h / 2.);
        let (sx, sy) = if self.shape == SQUARE { (0.84, 0.86) } else { (1. - 8. / w, 1. - 9. / h) };
        let (edge, middle, end, lip) = match state {
            State::Lit => (0xe2e5ec, 0xffffff, 0xd7dbe5, 0xffffff),
            State::Bound => (0x414653, 0x5d6371, 0x454954, 0xc3c9d6),
            State::Normal => (0x23252d, 0x40434d, 0x2c2e37, 0xa1a5b2),
        };
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">
            <defs>{outline}
              <linearGradient id="face" x1="0" x2="1" y1=".5" y2=".38">
                <stop stop-color="#{edge:06x}"/><stop offset=".7" stop-color="#{middle:06x}"/>
                <stop offset="1" stop-color="#{end:06x}"/>
              </linearGradient>
              <linearGradient id="lip" x1=".2" y1="0" x2=".6" y2="1">
                <stop stop-color="#{lip:06x}"/><stop offset=".32" stop-color="#{middle:06x}"/>
                <stop offset=".76" stop-color="#{end:06x}"/><stop offset="1" stop-color="#{lip:06x}" stop-opacity=".28"/>
              </linearGradient>
              <linearGradient id="wall">
                <stop stop-color="#121319"/><stop offset=".16" stop-color="#252731"/>
                <stop offset=".72" stop-color="#181a20"/><stop offset=".92" stop-color="#3a3d48"/><stop offset="1" stop-color="#15161c"/>
              </linearGradient>
            </defs>
            <g stroke-linejoin="round">
              <use href="#key" stroke-width="8" stroke="#08090d" fill="#08090d"/>
              <use href="#key" stroke-width="3" stroke="#16171d" fill="url(#wall)"/>
              <g transform="translate({cx} {cy}) scale({sx} {sy}) translate(-{cx} -{cy}) translate(0 -4)">
                <use href="#key" fill="url(#face)" stroke-width="2.6" stroke="url(#lip)"/>
              </g>
            </g>
        </svg>"##
        )
    }
}

#[derive(Hash, Eq, PartialEq, Clone, Copy)]
enum State {
    Normal,
    Lit,
    Bound,
}

pub struct Defy {
    case: Option<Arc<RenderImage>>,
    renderer: SvgRenderer,
    caps: Vec<Cap>,
    images: RefCell<HashMap<(usize, State), Arc<RenderImage>>>,
}

impl Defy {
    pub fn new(controls: &[model::Control], cx: &Context<Studio>) -> Self {
        // Rasterize the case away from the event loop. Key positions are usable immediately.
        // GPUI supersamples SVGs by 2, so 0.5 gives a 1684 × 1064 texture.
        let case = cx.background_spawn(async {
            SvgRenderer::new(Arc::new(())).render_single_frame(include_bytes!("../assets/defy.svg"), 0.5).unwrap()
        });
        cx.spawn(async move |view, cx| {
            let image = case.await;
            let _ = view.update(cx, |studio, cx| {
                studio.defy.case = Some(image);
                if studio.session.units.get(studio.session.slot).is_some_and(|u| u.kind == Device::Keyboard) {
                    cx.notify();
                }
            });
        })
        .detach();
        Self {
            case: None,
            renderer: SvgRenderer::new(Arc::new(())),
            caps: controls.iter().map(|c| Cap::new(c.position)).collect(),
            images: RefCell::default(),
        }
    }

    fn image(&self, index: usize, state: State) -> Arc<RenderImage> {
        let cap = self.caps[index];
        // Square caps share a single texture per state.
        let id = if cap.shape == SQUARE { 0 } else { index };
        self.images
            .borrow_mut()
            .entry((id, state))
            .or_insert_with(|| self.renderer.render_single_frame(cap.svg(state).as_bytes(), 0.8).unwrap())
            .clone()
    }

    fn hit(&self, pos: XY) -> Option<usize> {
        self.caps.iter().position(|cap| cap.contains(pos))
    }
}

// Keep compact legends on the slanted faces. The inspector and tooltip retain the full names.
fn key_legend(name: &str) -> &str {
    match name {
        "Espace" => "␣",
        "⌘ D" => "⌘",
        "⌥ D" => "⌥",
        "⌃ D" => "⌃",
        "⇧ D" => "⇧",
        _ => name,
    }
}

pub(super) fn action_legend(action: Option<&Binding>, name: &str) -> String {
    use neuron_core::MediaKey;
    match action {
        Some(Binding::Device { command, .. }) => model::command_legend(*command),
        Some(Binding::Profile { .. }) => name.strip_prefix("Profil · ").unwrap_or("?").to_owned(),
        Some(Binding::Script { code }) => model::script_title(code).unwrap_or_else(|| "JS".into()),
        Some(Binding::Text { text }) => model::text_preview(text).replace(' ', "␣"),
        Some(Binding::Button { button }) => format!("B{button}"),
        Some(Binding::Disabled) => "∅".into(),
        Some(Binding::Media { media }) => match media {
            MediaKey::PlayPause => "⏯",
            MediaKey::NextTrack => "⏭",
            MediaKey::PreviousTrack => "⏮",
            MediaKey::VolumeUp => "Vol+",
            MediaKey::VolumeDown => "Vol−",
            MediaKey::Mute => "Muet",
            MediaKey::BrightnessDown => "☀−",
            MediaKey::BrightnessUp => "☀+",
        }
        .into(),
        _ => key_legend(name).to_owned(),
    }
}

impl Studio {
    pub fn keyboard_view(&self, width: f32, height: f32, cx: &Context<Self>) -> Stateful<Div> {
        let session = &self.session;
        let art = &self.defy;
        let scale = ((width - 14.) / WIDTH).min((height - 14.) / HEIGHT).min(0.65) * self.zoom as f32 / 100.;
        let unit = |v: f32| px(v * scale);
        let origin = Rc::new(Cell::new(point(px(0.), px(0.))));
        let to_local = {
            let origin = origin.clone();
            move |pos: Point<Pixels>| {
                let p = pos - origin.get();
                (f32::from(p.x) / scale, f32::from(p.y) / scale)
            }
        };
        let mut board = div()
            .on_children_prepainted(move |children, _, _| origin.set(children[0].origin))
            .id("defy-case")
            .relative()
            .flex_shrink_0()
            .w(unit(WIDTH))
            .h(unit(HEIGHT))
            .child(div().absolute().size_full().when_some(art.case.clone(), |d, image| d.child(img(image).size_full())))
            .when(self.hovered.is_some(), |d| d.cursor_pointer())
            .on_mouse_move(cx.listener({
                let to_local = to_local.clone();
                move |s, ev: &MouseMoveEvent, _, cx| {
                    let hovered = s.defy.hit(to_local(ev.position));
                    if hovered != s.hovered {
                        s.hovered = hovered;
                        cx.notify();
                    }
                }
            }))
            .on_hover(cx.listener(|s, inside: &bool, _, cx| {
                if !inside && s.hovered.take().is_some() {
                    cx.notify();
                }
            }));
        for (i, c) in session.controls().iter().enumerate() {
            let cap = art.caps[i];
            let (x, y) = cap.origin;
            let (w, h) = cap.size;
            let on = self.control_selected(i);
            let binding = session.visible_binding(i);
            let key = session.visible_label(i);
            let lit = on || self.hovered == Some(i);
            let state = if lit {
                State::Lit
            } else if binding.is_some() || session.native_change(i).is_some() {
                State::Bound
            } else {
                State::Normal
            };
            let color = if lit { 0x141519 } else { 0xffffff };
            let show_input = binding.is_some() && scale > 0.34;
            let font = (scale * 30.).clamp(10., 17.);
            let show_native = session.native || (binding.is_none() && session.signal(i).is_none());
            let desc = if show_native {
                format!("Touche {} · {key}", c.position + 1)
            } else if binding.is_some() {
                format!("{} → {key}", c.name)
            } else {
                c.name.clone()
            };
            let key = if show_native {
                use neuron_devices::defy::{KeymapKey as K, SpecialKind};
                match session.native_change(i).cloned().or_else(|| session.original(i)) {
                    Some(native::Value::Key(k)) => match k {
                        K::Transparent => "▽".into(),
                        K::Disabled => "∅".into(),
                        K::Layer { layer, .. } => format!("L{layer}"),
                        K::Macro { number } => format!("M{number}"),
                        K::Superkey { number } => format!("S{number}"),
                        K::Media { media } => action_legend(Some(&Binding::Media { media }), &key),
                        K::Special { kind, .. } => match kind {
                            SpecialKind::DualUse => "2×",
                            SpecialKind::OneShot => "1×",
                            SpecialKind::Led => "LED",
                            SpecialKind::Other => "⋯",
                        }
                        .into(),
                        K::Keys { .. } => key_legend(&key).to_owned(),
                    },
                    _ => key_legend(&key).to_owned(),
                }
            } else {
                action_legend(binding, &key)
            };
            let legend_size = if key.chars().count() > 2 { font * 0.8 } else { font };
            let input = show_input.then(|| key_legend(&c.name));
            let legend = if cap.shape == SQUARE {
                col()
                    .items_center()
                    .justify_center()
                    .relative()
                    .top(unit(-4.))
                    .w(unit(w - 18.))
                    .when_some(input, |d, name| {
                        d.child(
                            text(name.to_owned(), 9., if lit { 0x464952 } else { 0xd3d7df })
                                .line_height(px(10.))
                                .truncate(),
                        )
                    })
                    .child(bold(key, legend_size, color).line_height(px(legend_size * 1.15)).truncate())
            } else {
                let col = c.position % 16;
                cap.thumb_legend(col.min(15 - col), &key, input, color)
            };
            let to_local = to_local.clone();
            let button = row()
                .id(("key", i))
                .test_support()
                .role(Role::Button)
                .aria_label(desc.clone())
                .aria_selected(on)
                .children(self.control_anchor(i))
                .absolute()
                .left(unit(x))
                .top(unit(y))
                .w(unit(w))
                .h(unit(h))
                .justify_center()
                .on_click(cx.listener(move |s, event: &ClickEvent, w, cx| {
                    // Adjacent boxes overlap. Only the owner of the opaque shape handles the press.
                    if matches!(event, ClickEvent::Keyboard(_)) || s.defy.hit(to_local(event.position())) == Some(i) {
                        s.pick_control(i, w, cx);
                        cx.notify();
                    }
                }))
                .when(self.hovered == Some(i), |d| d.tooltip(move |w, cx| Tooltip::new(desc.clone()).build(w, cx)))
                .child(img(art.image(i, state)).absolute().size_full())
                .child(legend);
            board = board.child(button);
        }
        row()
            .id("defy-scroll")
            .size_full()
            .overflow_scroll()
            .when(WIDTH * scale <= width, |d| d.justify_center())
            .when(HEIGHT * scale > height, |d| d.items_start())
            .child(board)
    }
}
