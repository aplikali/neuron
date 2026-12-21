//! Draw the caps and position their interactive legends from the same measurements.
//! Coordinates are local to the individual device's SVG viewBox.
use super::*;
use face::Face;
use std::fmt::Write;

const PADDLE_ANGLE: f32 = -38.;
const DEFS: &str = include_str!("../assets/keycap.svg.inc");

struct Cap {
    id: String,
    mark: String,
    face: Face,
    offset: f32,
    width: f32,
}

pub(super) struct Keypad {
    body: Arc<RenderImage>,
    caps: Vec<Cap>,
    aux: Vec<(&'static str, Face)>,
    size: (f32, f32),
}

impl Keypad {
    pub(super) fn lighting_layout(&self) -> (Arc<RenderImage>, impl Iterator<Item = (f32, f32, f32)> + '_) {
        (
            self.body.clone(),
            self.caps.iter().map(|cap| {
                let (x, y) = cap.face.center;
                (x + cap.offset, y, cap.width)
            }),
        )
    }

    pub fn new(v2: bool, renderer: &SvgRenderer) -> Self {
        let (body, size) = if v2 {
            (include_str!("../assets/tartarus-v2.svg"), (530., 746.))
        } else {
            (include_str!("../assets/tartarus.svg"), (540., 710.))
        };
        let mut make_face = Face::builder(renderer);
        let mut caps = Vec::new();
        let mut keys = String::new();
        for n in 1..=if v2 { 27 } else { 20 } {
            let (x, y, angle, shape, offset, width, mark) = if v2 {
                let (row, col) = match n {
                    1..=18 => ((n - 1) / 6, (n - 1) % 6),
                    19..=23 => (3, n - 19),
                    _ => (4, n - 24),
                };
                let (x, shape, offset, width) = match n {
                    23 => (398., "corner", -10., 87.),
                    27 => (342., "chamfer", -23., 68.),
                    _ if col == 0 => (105., "wide", 0., 96.),
                    _ => ([0., 189., 251., 311., 371., 432.][col], "square", 0., 55.),
                };
                (x, 127. + 60.8 * row as f32, 0., shape, offset, width, n.to_string())
            } else if n == 20 {
                (464., 473., PADDLE_ANGLE, "space", -2., 66., "20".to_string())
            } else {
                let (x, y, dx, angle) = [
                    (75., 108., 7.5, -7.),
                    (137., 87., 7., -6.),
                    (204., 80., 5.5, -5.),
                    (271., 75., 3., -3.),
                    (342., 72., 0., 0.),
                ][(n - 1) % 5];
                let row = ((n - 1) / 5) as f32;
                (x + dx * row, y + 62. * row, angle, "square", 0., 55., format!("{n:02}"))
            };
            write!(keys, r##"<use href="#{shape}" transform="translate({x} {y}) rotate({angle})"/>"##).unwrap();
            let size = match shape {
                "space" => (126, 120),
                "square" => (64, 64),
                _ => (118, 60),
            };
            let outline = format!(r##"<defs>{DEFS}</defs><use href="#{shape}-face" transform="rotate({angle})"/>"##);
            let face = make_face((x, y), size, outline);
            caps.push(Cap { id: format!("key_{mark}"), mark, face, offset, width });
        }
        let mut aux = Vec::new();
        let mut controls = String::new();
        let (shape, angle, dx, dy) = if v2 { ("aux", -44_f32, 3., 8.) } else { ("thumb", -55., 0., 5.) };
        let (sin, cos) = angle.to_radians().sin_cos();
        let buttons: &[_] = if v2 {
            &[("hypershift", 389., 414., 1.), ("keymap_cycle", 387., 449., 0.73), ("profile_cycle", 390., 474., 0.73)]
        } else {
            &[("thumb_key", 436., 322., 1.)]
        };
        for &(id, x, y, k) in buttons {
            let transform = format!("rotate({angle}) scale({k})");
            write!(controls, r##"<use href="#aux" transform="translate({x} {y}) {transform}"/>"##).unwrap();
            let center = (x + k * (dx * cos - dy * sin), y + k * (dx * sin + dy * cos));
            let outline = format!(r##"<defs>{DEFS}</defs><use href="#{shape}-face" transform="{transform}"/>"##);
            aux.push((id, make_face(center, (44, 44), outline)));
        }
        let svg = body
            .replace("<!--key-defs-->", DEFS)
            .replace("<!--keys-->", &keys)
            .replace("<!--aux-->", &controls)
            .replace("<!--roller-->", include_str!("../assets/roller.svg"));
        Self { body: renderer.render_single_frame(svg.as_bytes(), 1.).unwrap(), caps, aux, size }
    }
}

// Rotate both lines around the centre of the paddle face. GPUI caches the SVG
// mask by its contents and applies the foreground colour separately on hover.
fn paddle_legend(mark: &str, label: &str, active: bool, scale: f32) -> Div {
    let assignment = if label == "␣" {
        r#"<path d="M-8 9v5h16V9" fill="none" stroke="black" stroke-width="1.6"/>"#.to_owned()
    } else {
        let len = label.chars().count();
        let short =
            if len > 7 { format!("{}…", label.chars().take(6).collect::<String>()) } else { label.to_owned() };
        let safe = short.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let size = if len > 5 {
            12
        } else if len > 2 {
            15
        } else {
            18
        };
        format!(r#"<text y="16" font-size="{size}" font-weight="700">{safe}</text>"#)
    };
    let data = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="116" height="116" viewBox="-58 -58 116 116">
        <g transform="rotate({PADDLE_ANGLE}) translate(0 -4)" font-family="Helvetica Neue, Arial, sans-serif" text-anchor="middle">
            <text y="-5" font-size="12" font-weight="500" opacity=".72">{mark}</text>
            {assignment}
        </g>
    </svg>"#
    );
    div()
        .size(px(116. * scale))
        .flex_shrink_0()
        .child(svg().data(data.as_bytes()).size_full().text_color(rgb(if active { 0x17181c } else { 0xf6f7fa })))
}

impl Studio {
    fn cap_legend(&self, cap: &Cap, i: usize, scale: f32) -> Div {
        let s = &self.session;
        let value = s.visible_label(i);
        let active = self.control_lit(i);
        let label =
            if value == "Désactivé" { "—".into() } else { defy::action_legend(s.visible_binding(i), &value) };
        if s.unit().kind == Device::Tartarus && cap.id == "key_20" {
            return paddle_legend(&cap.mark, &label, active, scale);
        }
        let w = cap.width * scale;
        let h = 52. * scale;

        let size = (h * 0.34).clamp(10., 16.).min(if label.chars().count() > 2 { 12. } else { 16. });
        col()
            .items_center()
            .justify_center()
            .relative()
            .left(px(cap.offset * scale))
            .top(px(-2. * scale))
            .w(px(w))
            .h(px(h))
            .overflow_hidden()
            .when(h >= 30., |el| {
                el.child(
                    text(cap.mark.clone(), (h * 0.22).clamp(8., 11.), if active { 0x565a64 } else { 0xb3b6c1 })
                        .line_height(px((h * 0.27).min(14.))),
                )
            })
            .child(bold(label, size, if active { 0x17181c } else { 0xf6f7fa }).max_w(px(w - 3.)).truncate())
    }

    fn detail_button(&self, id: &str, glyph: &str, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let s = &self.session;
        let Some(i) = s.controls().iter().position(|c| c.id.0 == id) else { return div() };
        let value = s.visible_label(i);
        let name = s.controls()[i].name.clone();
        let hint = format!("{name} · {value}");
        let active = self.control_lit(i);
        let assigned = s.visible_binding(i).is_some() || s.native_change(i).is_some();
        let label = if value == glyph { name.clone() } else { value };
        div().flex_1().min_w_0().child(
            button(("detail", i), name, cx, move |s, w, cx| s.pick_control(i, w, cx))
                .children(self.control_anchor(i))
                .aria_selected(self.control_selected(i))
                .on_hover(Self::hover_control(i, cx))
                .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                .w_full()
                .h(px(36.))
                .gap(px(7.))
                .px(px(8.))
                .border_1()
                .border_color(rgb(if active { t.accent } else { t.stroke }))
                .bg(rgb(if assigned || active { t.tint } else { t.raised }))
                .child(bold(glyph.to_owned(), 14., t.sub))
                .child(bold(label, 12., t.text).truncate()),
        )
    }

    fn thumb_panel(&self, art: &DeviceArt, v2: bool, cx: &Context<Self>) -> Div {
        let t = self.theme;
        let prefix = if v2 { "stick" } else { "dpad" };
        let direction = |axis: &str, glyph: &str| self.detail_button(&format!("{prefix}_{axis}"), glyph, cx);
        let panel = || {
            col()
                .px(px(14.))
                .py(px(12.))
                .rounded(px(14.))
                .bg(rgb(t.panel))
                .border_1()
                .border_color(rgb(t.stroke))
                .gap(px(7.))
        };
        let axis = |dir: &str, mark: &str, left: &str, right: &str| {
            if v2 && !self.session.native {
                row()
                    .w_full()
                    .gap(px(6.))
                    .child(direction(&format!("{dir}_left"), left))
                    .child(row().w(px(76.)).flex_shrink_0().child(direction(dir, mark)))
                    .child(direction(&format!("{dir}_right"), right))
            } else {
                row().w(px(111.)).child(direction(dir, mark))
            }
        };
        let mut center = div().relative().size(px(76.)).flex_shrink_0().child(img(art.stick.clone()).size_full());
        if v2 && let Some(i) = self.session.controls().iter().position(|c| c.id.0 == "stick_click") {
            center = center.child(
                button(("center", i), "Clic du stick", cx, move |s, w, cx| s.pick_control(i, w, cx))
                    .absolute()
                    .inset_0()
                    .rounded_full()
                    .aria_selected(self.control_selected(i))
                    .on_hover(Self::hover_control(i, cx))
                    .when(self.control_lit(i), |d| d.border_1().border_color(rgb(t.accent))),
            );
        }
        let mut heading = row().child(section(if v2 { "Stick" } else { "Pavé directionnel" }, t));
        if v2 && self.page == Page::Configure && self.session.stick_slot().is_some() {
            heading = heading.child(gap()).child(self.tune_stick_button("tune-stick", cx));
        }
        let mut pad = panel().child(heading).child(
            col()
                .items_center()
                .gap(px(5.))
                .child(axis("up", "↑", "↖", "↗"))
                .child(
                    row()
                        .w_full()
                        .gap(px(6.))
                        .child(direction("left", "←"))
                        .child(center)
                        .child(direction("right", "→")),
                )
                .child(axis("down", "↓", "↙", "↘")),
        );
        if v2 {
            if !self.session.native && self.session.stick_cardinal_only() {
                pad = pad.child(text("Diagonales désactivées", 12., t.sub));
            }
            pad = pad.child(row().mt(px(4.)).child(self.detail_button("stick_click", "●", cx)));
            if self.page == Page::Configure && self.session.device_ready() {
                return col().gap(px(12.)).child(self.disposition("keymaps", cx)).child(pad);
            }
            return pad;
        }
        let wheel = panel().child(section("Molette", t)).child(
            row().gap(px(13.)).child(img(art.roller.clone()).w(px(44.)).h(px(98.)).mx(px(14.))).child(
                col().flex_1().gap(px(5.)).children(
                    [("wheel_up", "↑"), ("wheel_click", "●"), ("wheel_down", "↓")]
                        .map(|(id, mark)| row().child(self.detail_button(id, mark, cx))),
                ),
            ),
        );
        col().gap(px(14.)).child(wheel).child(pad)
    }

    pub(super) fn keypad_view(&self, art: &DeviceArt, width: f32, height: f32, cx: &Context<Self>) -> Div {
        let v2 = self.session.unit().kind == Device::TartarusV2;
        let device = if v2 { &art.tartarus_v2 } else { &art.tartarus };
        let (w, h) = device.size;
        let panel = (width * 0.33).clamp(290., 338.);
        let gap = (width * 0.06).clamp(30., 74.);
        let available = width - panel - gap - 32.;
        let fit = ((height - 20.) / h).min(1.13).min(available / w);
        let scale = fit * self.zoom as f32 / 100.;
        let (sw, sh) = (w * scale, h * scale);
        let mut scene =
            div().relative().flex_shrink_0().w(px(sw)).h(px(sh)).child(img(device.body.clone()).absolute().size_full());
        let tiles = device
            .caps
            .iter()
            .filter_map(|cap| {
                let i = self.session.controls().iter().position(|c| c.id.0 == cap.id)?;
                Some((i, &cap.face, self.cap_legend(cap, i, scale)))
            })
            .chain(device.aux.iter().filter_map(|(id, face)| {
                let i = self.session.controls().iter().position(|c| c.id.0 == *id)?;
                Some((i, face, dot(if self.control_lit(i) { 0x17181c } else { 0xd0d3de })))
            }))
            .collect();
        scene = scene.child(self.face_layer(tiles, scale, cx));
        // The pad and stick are edited exclusively in the thumb panel.
        for (id, x, y) in [("wheel_up", 351., 259.), ("wheel_click", 349., 288.), ("wheel_down", 347., 317.)] {
            let (tw, th) = (36., 29.);
            let Some(i) = self.session.controls().iter().position(|c| c.id.0 == id) else { continue };
            let name = self.session.controls()[i].name.clone();
            let hint = format!("{name} · {}", self.session.visible_label(i));
            scene = scene.child(
                button(("tile", i), name, cx, move |s, w, cx| s.pick_control(i, w, cx))
                    .aria_selected(self.control_selected(i))
                    .on_hover(Self::hover_control(i, cx))
                    .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                    .absolute()
                    .left(px((x - tw / 2.) * scale))
                    .top(px((y - th / 2.) * scale))
                    .w(px(tw * scale))
                    .h(px(th * scale))
                    .rounded_full()
                    .when(self.control_lit(i), |d| d.bg(rgba(0xffffff44)).border_1().border_color(rgb(0xf3f4f6))),
            );
        }
        row()
            .gap(px(gap))
            .child(
                div()
                    .id(("keypad-scroll", self.session.slot))
                    .w(px(sw.min(available)))
                    .h(px(sh.min(height - 8.)))
                    .overflow_scroll()
                    .child(scene),
            )
            .child(div().w(px(panel)).child(self.thumb_panel(art, v2, cx)))
    }
}
