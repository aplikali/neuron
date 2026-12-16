//! Replay pointer movement through a private mapper. No device subscription or router.
use super::*;
use gpui_kit::base::TestSupportExt;
use neuron_core::{Direction, StickMapper};

const R: f32 = 104.;
const EDGE: f32 = 2. * R;

pub(super) struct Preview {
    theme: Palette,
    mapper: StickMapper,
    orientation: Option<Orientation>,
    pointer: Option<(f32, f32)>,
}

impl Preview {
    pub(super) fn new(theme: Palette, tuning: StickTuning, orientation: Option<Orientation>) -> Self {
        Self { theme, orientation, mapper: StickMapper::new(tuning.mapper()), pointer: None }
    }

    pub(super) fn configure(&mut self, tuning: StickTuning, cx: &mut Context<Self>) {
        if self.mapper.config != tuning.mapper() {
            self.mapper = StickMapper::new(tuning.mapper());
            if let Some((x, y)) = self.pointer {
                self.sample(x, y);
            }
            cx.notify();
        }
    }

    // The pointer is a physical push. Simulate the firmware's orientation here
    // because this preview receives no hardware reports.
    fn axes(&self, x: f32, y: f32) -> (f64, f64) {
        let (x, y) = if self.orientation == Some(Orientation::Rotated) { (-y, x) } else { (x, y) };
        (f64::from(x), f64::from(y))
    }

    fn direction(&self, x: f32, y: f32) -> Direction {
        let (x, y) = self.axes(x, y);
        StickMapper::new(self.mapper.config).update(x, y)
    }

    pub(super) fn top(&self) -> &'static str {
        name(self.direction(0., 1.))
    }

    fn sample(&mut self, x: f32, y: f32) {
        self.pointer = Some((x, y));
        let (x, y) = self.axes(x, y);
        self.mapper.update(x, y);
    }

    fn move_to(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        if x.hypot(y) > R {
            self.leave(cx);
        } else {
            self.sample(x / R, y / R);
            cx.notify();
        }
    }

    fn leave(&mut self, cx: &mut Context<Self>) {
        if self.pointer.take().is_some() {
            self.mapper.reset();
            cx.notify();
        }
    }
}

fn name(d: Direction) -> &'static str {
    match d {
        Direction::UP => "Haut",
        Direction::RIGHT => "Droite",
        Direction::DOWN => "Bas",
        Direction::LEFT => "Gauche",
        Direction::NONE => "Zone morte",
        _ if d.contains(Direction::UP) && d.contains(Direction::RIGHT) => "Haut droite",
        _ if d.contains(Direction::UP) => "Haut gauche",
        _ if d.contains(Direction::RIGHT) => "Bas droite",
        _ => "Bas gauche",
    }
}

// One reusable mask per sector, with a small gap between neighbours.
fn wedge(angle: f32, width: f32, ink: u32) -> Svg {
    let edge = |angle: f32| (R + R * angle.cos(), R - R * angle.sin());
    let (a, b) = edge(angle - width / 2.);
    let (c, d) = edge(angle + width / 2.);
    let data = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{EDGE}" height="{EDGE}" viewBox="0 0 {EDGE} {EDGE}">
        <path d="M{R} {R}L{a} {b}A{R} {R} 0 0 0 {c} {d}Z"/></svg>"#
    );
    svg().data(data.as_bytes()).absolute().inset_0().size_full().text_color(rgb(ink))
}

impl Render for Preview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let result = self.mapper.direction();
        let center = Rc::new(Cell::new(Point::default()));
        let mut dial = div()
            .id("stick-dial")
            .test_support()
            .aria_label("Simulation du stick à la souris")
            .relative()
            .size(px(EDGE))
            .flex_shrink_0()
            .child(
                canvas(
                    {
                        let center = center.clone();
                        move |bounds, _, _| center.set(bounds.center())
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                let p = e.position - center.get();
                s.move_to(f32::from(p.x), -f32::from(p.y), cx);
            }))
            .on_hover(cx.listener(|s, inside: &bool, _, cx| {
                if !inside {
                    s.leave(cx);
                }
            }));
        let count = if self.mapper.config.diagonal_width == 0. { 4 } else { 8 };
        let width = std::f32::consts::TAU / count as f32;
        for i in 0..count {
            let angle = i as f32 * width;
            let (y, x) = angle.sin_cos();
            let direction = self.direction(x, y);
            let active = result == direction;
            dial = dial.child(wedge(angle, width - 0.023, if active { t.green } else { t.tint })).child(
                row()
                    .id(("stick-sector-preview", i as usize))
                    .test_support()
                    .aria_label(name(direction))
                    .aria_selected(active)
                    .absolute()
                    .left(px(R + x * 81. - 14.))
                    .top(px(R - y * 81. - 14.))
                    .size(px(28.))
                    .justify_center()
                    .child(bold(direction.to_string(), 21., if active { t.bg } else { t.text })),
            );
        }
        let zone = self.mapper.config.deadzone as f32 * R;
        let circle = |x: f32, y: f32, r: f32| {
            div().absolute().left(px(R + x - r)).top(px(R - y - r)).size(px(2. * r)).rounded_full()
        };
        dial = dial
            .child(circle(0., 0., zone).bg(rgb(t.bg)).border_1().border_color(rgb(t.dim)))
            .child(circle(0., 0., 2.5).bg(rgb(t.dim)));
        let mut title = row().w_full().child(bold("Essai à la souris", 13., t.text)).child(gap());
        let caption = if let Some((x, y)) = self.pointer {
            // Avoid rounding a point just inside the dead zone up to the activation threshold.
            let tenths = (f64::from(x).hypot(f64::from(y)) * 1000.) as u16;
            title = title.child(bold(format!("{},{} %", tenths / 10, tenths % 10), 13., t.sub));
            dial = dial.child(circle(x * R, y * R, 6.).bg(rgb(t.text)).border_2().border_color(rgb(t.bg)));
            row()
                .id("stick-result")
                .test_support()
                .aria_label(name(result))
                .h(px(20.))
                .gap(px(7.))
                .child(bold(result.to_string(), 18., t.green))
                .child(bold(name(result), 13., t.green))
                .into_any_element()
        } else {
            text("Survole le cercle pour essayer.", 12., t.sub).h(px(20.)).into_any_element()
        };
        col()
            .items_center()
            .justify_between()
            .w(px(252.))
            .h(px(302.))
            .p(px(15.))
            .rounded(px(12.))
            .bg(rgb(t.bg))
            .child(title)
            .child(dial)
            .child(caption)
    }
}
