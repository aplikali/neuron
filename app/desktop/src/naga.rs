//! Side plates are previews, independent of the onboard profile and Hypershift.
//! Button numbering follows each physical plate, including the reversed left column on the six.
use super::*;
use std::fmt::Write;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Area {
    All,
    Top,
    Plate(u8),
}

impl Area {
    pub(super) fn label(self) -> String {
        match self {
            Self::All => "Tous".into(),
            Self::Top => "Dessus".into(),
            Self::Plate(n) => format!("Plaque {n}"),
        }
    }
}

impl model::Control {
    // Use physical ids even when the profile has duplicate or reassigned buttons.
    pub(super) fn naga_position(&self) -> (Area, Option<u8>) {
        let id = &self.id.0;
        for (prefix, n) in [("plate2_", 2), ("plate6_", 6), ("side_", 12)] {
            if let Some(number) = id.strip_prefix(prefix) {
                return (Area::Plate(n), number.parse().ok());
            }
        }
        (Area::Top, None)
    }

    fn naga_button_name(&self) -> String {
        match self.naga_position() {
            (Area::Plate(6 | 12), Some(n)) => format!("Bouton {n}"),
            _ => self.name.clone(),
        }
    }

    pub(super) fn naga_title(&self) -> String {
        format!("{} · {}", self.naga_position().0.label(), self.naga_button_name())
    }
}

impl Session {
    fn fitted_plate(&self) -> Option<u8> {
        self.unit().reading.as_ref()?.naga_plate_buttons
    }

    fn naga_position(&self, index: usize) -> (Area, Option<u8>) {
        self.controls()[index].naga_position()
    }

    pub(super) fn naga_button_name(&self, index: usize) -> String {
        self.controls()[index].naga_button_name()
    }

    pub(super) fn naga_title(&self, index: usize) -> String {
        self.controls()[index].naga_title()
    }

    pub(super) fn naga_results(&self, mut area: Area, query: &str) -> Vec<usize> {
        let mut terms = Vec::new();
        let mut number = None;
        let mut side_only = false;
        let mut words = query.split_whitespace().peekable();
        while let Some(word) = words.next() {
            let filter = match word {
                "dessus" => Area::Top,
                "apercu" => self.naga_position(self.selected).0,
                "installee" | "detectee" => match self.fitted_plate() {
                    Some(n @ (2 | 6 | 12)) => Area::Plate(n),
                    _ => return vec![],
                },
                "plaque" | "pave" if let Some(n) = words.peek().and_then(|n| n.parse().ok()) => {
                    words.next();
                    Area::Plate(n)
                }
                "plaque" | "pave" => {
                    side_only = true;
                    continue;
                }
                "bouton" if let Some(n) = words.peek().and_then(|n| n.parse::<u8>().ok()) => {
                    words.next();
                    if number.replace(n).is_some_and(|prev| prev != n) {
                        return vec![];
                    }
                    continue;
                }
                _ => {
                    terms.push(word);
                    continue;
                }
            };
            if area != Area::All && filter != area {
                return vec![];
            }
            area = filter;
        }
        // A lone digit within one plate identifies the printed button, even
        // when other buttons on that plate send the same number.
        if matches!(area, Area::Plate(_))
            && number.is_none()
            && let [word] = terms.as_slice()
            && let Ok(n) = word.parse::<u8>()
        {
            number = Some(n);
            terms.clear();
        }
        let mut results = Library::Keys.results(self, &terms.join(" "));
        results.retain(|&i| {
            let (surface, button) = self.naga_position(i);
            (!side_only || surface != Area::Top)
                && (area == Area::All || area == surface)
                && (number.is_none() || number == button)
        });
        results
    }
}

struct SideKey {
    id: String,
    number: usize,
    face: face::Face,
}

pub(super) struct Side {
    pub(super) count: usize,
    pub(super) image: Arc<RenderImage>,
    buttons: Vec<SideKey>,
}

// Contours in the side elevation. The two paddles follow the housing, and the six
// buttons share a curved centre seam. The middle row is shorter than the end rows.
const TWO: [(f32, f32, &str); 2] = [
    (
        127.,
        270.,
        "M116 245L140 245Q143 245 142 250Q141 278 132 301Q130 306 126 303L113 292Q111 290 112 285Q116 265 114 249Q113 245 116 245Z",
    ),
    (
        120.,
        215.,
        "M101 181L121 191Q126 193 129 199Q138 217 141 238Q142 242 139 242H116Q113 242 113 238Q109 210 97 185Q95 178 101 181Z",
    ),
];

const SIX: [(f32, f32, &str); 6] = [
    (121., 201., "M106 181Q124 177 130 191Q136 205 138 218L118 220Q114 200 106 181Z"),
    (130., 239., "M119 223L139 221Q142 241 140 258H121Q121 238 119 223Z"),
    (127., 278., "M121 261H140Q139 279 134 290Q128 301 113 298Q119 282 121 261Z"),
    (106., 277., "M99 261H118Q117 280 110 297Q96 293 97 280Z"),
    (109., 240., "M96 225L116 223Q119 240 118 258H99Q99 242 96 225Z"),
    (102., 204., "M93 190Q96 185 103 182Q111 200 115 220L95 222Q87 200 93 190Z"),
];

// The four strips lean across the shell, but their ends follow its curvature.
// Each entry gives the legend centre and the face used for both paint and picking.
pub(super) const TWELVE: [(f32, f32, &str); 12] = [
    (42., 197., "M28 192Q28 189 31 188L53 182L56 207L33 212Q30 213 30 210Z"),
    (74., 189., "M57 181L87 174L90 199L60 206Z"),
    (107., 181., "M91 173L113 168Q116 167 117 170L123 187Q124 190 121 191L94 198Z"),
    (46., 232., "M32 229Q32 226 35 225L57 219L60 241L37 247Q34 248 34 245Z"),
    (78., 224., "M61 218L91 211L94 233L64 240Z"),
    (112., 215., "M95 210L123 203Q126 202 127 205L131 220Q132 223 129 224L98 232Z"),
    (50., 265., "M36 263Q36 260 39 259L61 253L64 274L41 280Q38 281 38 278Z"),
    (82., 257., "M65 252L95 244L98 265L68 273Z"),
    (116., 248., "M99 243L129 235Q132 234 132 237L133 252Q133 255 130 256L102 264Z"),
    (54., 298., "M40 296Q40 293 43 292L65 286L68 307L45 313Q42 314 42 311Z"),
    (86., 290., "M69 285L99 277L102 298L72 306Z"),
    (119., 281., "M103 276L130 269Q133 268 133 271L130 286Q129 289 126 290L106 297Z"),
];

impl Side {
    pub fn new(count: usize, renderer: &SvgRenderer) -> Self {
        let mut plate = String::new();
        if count != 12 {
            write!(
                plate,
                r##"<use href="#grip{count}" fill="#15161b" stroke="#07080d" stroke-width="5"/>
                <use href="#grip{count}" fill="url(#rubber)" stroke="#555762"/>"##
            )
            .unwrap();
        }
        write!(
            plate,
            r##"<use href="#well{count}" fill="#0b0c11" stroke="#07080c" stroke-width="3"/>
            <use href="#well{count}" fill="none" stroke="url(#edge)" stroke-width="1"/>"##
        )
        .unwrap();
        let (faces, size, prefix): (&[_], _, _) = match count {
            2 => (&TWO, (56, 80), "plate2_"),
            6 => (&SIX, (36, 50), "plate6_"),
            12 => (&TWELVE, (42, 38), "side_"),
            _ => unreachable!(),
        };
        let mut make_face = face::Face::builder(renderer);
        let mut buttons = vec![];
        for (index, &(x, y, path)) in faces.iter().enumerate() {
            let n = index + 1;
            let id = format!("{prefix}{n}");
            let outline = format!(r#"<path d="{path}" transform="translate(-{x} -{y})"/>"#);
            if count == 12 {
                let bevel = ["inner", "middle", "outer"][index % 3];
                write!(
                    plate,
                    r##"<g stroke-linejoin="round">
                    <path d="{path}" transform="translate(-1 1.6)" fill="#16171c" stroke="#08090e" stroke-width="2.2"/>
                    <path d="{path}" fill="url(#{bevel})" stroke="url(#rim12)" stroke-width="1.15"/>
                    <path d="{path}" fill="url(#facet12)"/>
                </g>"##
                )
                .unwrap();
            } else {
                write!(
                    plate,
                    r##"<g transform="translate({x} {y})" stroke-linejoin="round">
                    <g transform="translate(0 1.4)" fill="#17181e" stroke="#030408" stroke-width="2">{outline}</g>
                    <g fill="url(#key)" stroke="url(#edge)" stroke-width="1.25">{outline}</g>
                </g>"##
                )
                .unwrap();
            }
            let face = make_face((x, y), size, outline);
            buttons.push(SideKey { id, number: n, face });
        }
        let svg = include_str!("../assets/naga-side.svg").replace("<!--plate-->", &plate);
        Self { count, image: renderer.render_single_frame(svg.as_bytes(), 1.6).unwrap(), buttons }
    }
}

impl Studio {
    pub(super) fn naga_filters(&self, area: Area, cx: &Context<Self>) -> Div {
        use Area::*;
        let t = self.theme;
        let s = &self.session;
        let preview = s.naga_position(s.selected).0.label();
        let fitted = s.fitted_plate();
        let status = match fitted {
            Some(0) => "Aucune plaque".into(),
            Some(n @ (2 | 6 | 12)) => format!("Installée · Plaque {n}"),
            _ => "Plaque non identifiée".into(),
        };
        let mut filters = segments(t);
        for (index, item) in [All, Top, Plate(2), Plate(6), Plate(12)].into_iter().enumerate() {
            let on = item == area;
            let installed = matches!(item, Plate(n) if Some(n) == fitted);
            let name = item.label();
            let hint = if installed { format!("{name} installée") } else { name.clone() };
            filters = filters.child(
                segment(t, on, ("naga-filter", index), hint, cx, move |studio, w, cx| studio.filter_naga(item, w, cx))
                    .flex_1()
                    .h(px(28.))
                    .child(bold(name, 12., t.segment_ink(on)))
                    .when(installed, |d| d.child(icon("check", 13., if on { t.bg } else { t.green }))),
            );
        }
        col().gap(px(5.)).child(filters).child(
            row()
                .px(px(5.))
                .child(text(format!("Aperçu · {preview}"), 12., t.sub))
                .child(gap())
                .child(text(status, 12., t.sub)),
        )
    }

    // Keep the drawing in sync with keyboard navigation and the selection in list view.
    pub(super) fn selected_side(&self) -> Option<&Side> {
        let c = self.session.controls().get(self.session.selected)?;
        self.art.as_ref()?.sides.iter().find(|p| p.buttons.iter().any(|b| b.id == c.id.0))
    }

    pub(super) fn show_plate(&mut self, n: usize) {
        let Some(art) = &self.art else { return };
        let first = art.sides.iter().find(|p| p.count == n).map_or("left_click", |p| &p.buttons[0].id);
        self.session.selected = self.session.controls().iter().position(|c| c.id.0 == first).unwrap_or(0);
    }

    pub(super) fn side_view(&self, side: &Side, width: f32, height: f32, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let s = &self.session;
        let scale = (height / 510.).min(1.38) * self.zoom as f32 / 100.;
        let (w, h) = (180. * scale, 460. * scale);
        let (left, top) = ((width - w) * 0.5, (height - h) * 0.5);
        let mut scene = div()
            .relative()
            .flex_shrink_0()
            .w(px(width))
            .h(px(height))
            .child(img(side.image.clone()).absolute().top(px(top)).left(px(left)).w(px(w)).h(px(h)));
        let mut tiles = Vec::new();
        for key in &side.buttons {
            let Some(i) = s.controls().iter().position(|c| c.id.0 == key.id) else { continue };
            let n = key.number;
            let name = if side.count == 2 { s.controls()[i].name.clone() } else { format!("Bouton {n}") };
            let active = self.control_lit(i);
            let assigned = s.visible_binding(i).is_some() || s.native_change(i).is_some();
            let (x, y) = (left + key.face.center.0 * scale, top + key.face.center.1 * scale);
            let font = if side.count == 6 { 10. } else { 12. };
            tiles.push((
                i,
                &key.face,
                bold(n.to_string(), (font * scale).clamp(9., 13.), if active { 0x15161a } else { 0xf6f7fa }),
            ));
            let (right, rank) = match side.count {
                2 => (true, 2 - n),
                6 if n <= 3 => (true, n - 1),
                6 => (false, 6 - n),
                _ => (n > 6, (n - 1) % 6),
            };
            let rows = if side.count == 2 { 2 } else { side.count / 2 };
            let pitch = (height / (rows as f32 + 0.65)).min(84.);
            let cy = height * 0.5 + (rank as f32 - (rows - 1) as f32 / 2.) * pitch;
            let card = width * 0.23;
            let edge = (width * 0.115).min(108.);
            let cx0 = if right { width - edge - card } else { edge };
            if side.count == 2 {
                let start = cx0;
                let stroke = if active { t.accent } else { t.dim };
                scene = scene.child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, _, w, _| {
                            let p = |x, y| bounds.origin + point(px(x), px(y));
                            let mut line = PathBuilder::stroke(px(1.));
                            line.move_to(p(x + 14. * scale, y));
                            line.line_to(p(x + (start - x) * 0.45, cy));
                            line.line_to(p(start, cy));
                            if let Ok(path) = line.build() {
                                w.paint_path(path, rgb(stroke));
                            }
                        },
                    )
                    .absolute()
                    .size_full(),
                );
            }
            let detail = s.visible_label(i);
            let label = if side.count == 2 && detail != name { format!("{name} · {detail}") } else { detail };
            scene = scene.child(
                button(("tag", i), name, cx, move |s, w, cx| s.pick_control(i, w, cx))
                    .children(self.control_anchor(i))
                    .aria_selected(self.control_selected(i))
                    .on_hover(Self::hover_control(i, cx))
                    .absolute()
                    .left(px(cx0))
                    .top(px(cy - 24.))
                    .w(px(card))
                    .h(px(48.))
                    .px(px(10.))
                    .gap(px(12.))
                    .justify_start()
                    .border_1()
                    .border_color(rgb(if active { t.accent } else { t.stroke }))
                    .bg(rgb(if assigned || active { t.tint } else { t.panel }))
                    .child(
                        row()
                            .size(px(27.))
                            .rounded_full()
                            .justify_center()
                            .flex_shrink_0()
                            .bg(rgb(if active { t.text } else { t.raised }))
                            .border_1()
                            .border_color(rgb(t.stroke))
                            .child(bold(n.to_string(), 12., if active { t.bg } else { t.sub })),
                    )
                    .child(bold(label, 13., t.text).truncate()),
            );
        }
        scene.child(self.face_layer(tiles, scale, cx).left(px(left)).top(px(top)).w(px(w)).h(px(h)))
    }
}
