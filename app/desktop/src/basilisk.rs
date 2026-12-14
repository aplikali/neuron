//! Left side of the Basilisk. The three thumb buttons also appear on the top view.
use super::*;
use std::fmt::Write;

pub(super) struct Side {
    pub image: Arc<RenderImage>,
    buttons: [(&'static str, face::Face); 3],
}

impl Side {
    pub fn new(renderer: &SvgRenderer) -> Self {
        let mut build = face::Face::builder(renderer);
        let mut artwork = String::new();
        // One outline per button for the bevel, hover, assignment and hit mask.
        let buttons = [
            (
                "trigger",
                202.,
                201.,
                (110, 68),
                "M161 175L235 176Q251 176 251 192V218Q250 232 236 231L176 223L152 187Q149 179 161 175Z",
            ),
            ("forward", 282., 137., (162, 60), "M216 131L355 113L349 155L242 158Q228 158 211 144Q205 136 216 131Z"),
            ("back", 436., 126., (166, 70), "M368 111L484 99Q503 98 509 119L511 135Q513 151 494 152L361 155Z"),
        ]
        .map(|(id, x, y, size, path)| {
            write!(
                artwork,
                r##"<path d="{path}" transform="translate(0 2)" stroke="#06070a" stroke-width="7" fill="#13141a"/>
                <path d="{path}" fill="url(#key)" stroke="url(#rim)" stroke-width="2"/>"##
            )
            .unwrap();
            let outline = format!(r#"<path transform="translate(-{x} -{y})" d="{path}"/>"#);
            (id, build((x, y), size, outline))
        });
        let svg = include_str!("../assets/basilisk-side.svg").replace("<!--buttons-->", &artwork);
        Self { image: renderer.render_single_frame(svg.as_bytes(), 1.25).unwrap(), buttons }
    }

    fn position(&self, session: &Session) -> Option<usize> {
        let c = session.controls().get(session.selected)?;
        self.buttons.iter().position(|(id, _)| c.id.0 == *id)
    }

    pub fn contains(&self, session: &Session) -> bool {
        self.position(session).is_some()
    }

    // Follow the physical order, which differs from the device's input table.
    pub fn step(&self, session: &mut Session, reverse: bool) {
        let n = self.buttons.len();
        let next = self.position(session).map_or(0, |i| (i + if reverse { n - 1 } else { 1 }) % n);
        if let Some(i) = session.controls().iter().position(|c| c.id.0 == self.buttons[next].0) {
            session.selected = i;
        }
    }
}

impl Studio {
    pub(super) fn show_basilisk_side(&mut self, shown: bool) {
        self.show_thumb = shown;
        if shown
            && let Some(art) = &self.art
            && !art.basilisk_side.contains(&self.session)
        {
            art.basilisk_side.step(&mut self.session, false);
        }
    }

    pub(super) fn basilisk_side_view(&self, side: &Side, width: f32, height: f32, cx: &Context<Self>) -> Div {
        let scale = ((width - 72.) / 720.).min((height - 124.) / 370.) * self.zoom as f32 / 100.;
        let (w, h) = (720. * scale, 370. * scale);
        let (left, top) = ((width - w) * 0.5, (height - h + 90.) * 0.5);
        let mut scene = div()
            .relative()
            .flex_shrink_0()
            .w(px(width))
            .h(px(height))
            .child(img(side.image.clone()).absolute().top(px(top)).left(px(left)).w(px(w)).h(px(h)));
        let card = (width * 0.22).min(188.);
        let y = (top - 65.).max(29.);
        let mut tiles = Vec::new();
        for ((id, face), fraction) in side.buttons.iter().zip([0.21, 0.5, 0.79]) {
            let Some(i) = self.session.controls().iter().position(|c| c.id.0 == *id) else { continue };
            let active = self.control_lit(i);
            let x = width * fraction;
            let (dx, dy) = (left + face.center.0 * scale, top + face.center.1 * scale);
            scene = scene
                .child(self.leader([(x, y + 24.), (x, y + 42.), (dx, dy - 27. * scale), (dx, dy)], active))
                .child(self.mouse_tag(i, x - card * 0.5, y, card, cx));
            tiles.push((i, face, dot(if active { 0x15161a } else { 0xd3d6dd })));
        }
        scene.child(self.face_layer(tiles, scale, cx).left(px(left)).top(px(top)).w(px(w)).h(px(h)))
    }
}
