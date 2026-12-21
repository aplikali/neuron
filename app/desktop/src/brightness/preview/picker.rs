//! The picker and hex input edit the same draft. Keep hue when RGB loses
//! chroma so a trip through black or white does not reset the hue handle.
use super::*;

#[derive(Clone, Copy, Default)]
pub(super) struct Color {
    hue: f32,
    saturation: f32,
    value: f32,
}

impl Color {
    pub(super) fn from_rgb(color: u32, previous: Self) -> Self {
        let c = rgb(color);
        let value = c.r.max(c.g).max(c.b);
        let chroma = value - c.r.min(c.g).min(c.b);
        let h = Hsla::from(c).h;
        Self {
            hue: if chroma == 0. || (h == 0. && previous.hue == 1.) { previous.hue } else { h },
            saturation: if value == 0. { previous.saturation } else { chroma / value },
            value,
        }
    }

    pub(super) fn rgb(self) -> u32 {
        let pure = hsla(self.hue.fract(), 1., 0.5, 1.).to_rgb();
        let byte = |v: f32| ((1. - (1. - v) * self.saturation) * self.value * 255.).round() as u8;
        u32::from_be_bytes([0, byte(pure.r), byte(pure.g), byte(pure.b)])
    }

    fn pick(mut self, hue: bool, x: f32, y: f32) -> Self {
        if hue {
            self.hue = x.clamp(0., 1.);
        } else {
            self.saturation = x.clamp(0., 1.);
            self.value = 1. - y.clamp(0., 1.);
        }
        self
    }
}

pub(super) fn rainbow() -> Div {
    let mut strip = row().size_full().overflow_hidden().rounded(px(7.));
    for step in 0..6 {
        let stop = |offset: f32| linear_color_stop(hsla(((step as f32 + offset) / 6.).fract(), 1., 0.5, 1.), offset);
        strip = strip.child(div().flex_1().h_full().bg(linear_gradient(90., stop(0.), stop(1.))));
    }
    strip
}

impl Studio {
    pub(super) fn light_picker(&self, target: &LightingTarget, design: &Design, cx: &Context<Self>) -> Div {
        let count = self.zone_count();
        let index = design.selected.min(count - 1);
        let field = &design.fields[index];
        let color = field.value(cx).map_or(field.picker, |c| Color::from_rgb(c.color, field.picker));
        let control = |hue: bool| {
            let (id, name, height, x, y) = if hue {
                ("light-hue", "Teinte", 14., color.hue, 0.5)
            } else {
                ("light-shade", "Saturation et valeur", 108., color.saturation, 1. - color.value)
            };
            let surface = if hue {
                rainbow()
            } else {
                div()
                    .size_full()
                    .rounded(px(8.))
                    .bg(linear_gradient(
                        90.,
                        linear_color_stop(rgb(0xffffff), 0.),
                        linear_color_stop(hsla(color.hue.fract(), 1., 0.5, 1.), 1.),
                    ))
                    .child(div().size_full().rounded(px(8.)).bg(linear_gradient(
                        180.,
                        linear_color_stop(rgba(0), 0.),
                        linear_color_stop(rgb(0), 1.),
                    )))
            };
            let origin = Rc::new(Cell::new(Bounds::<Pixels>::default()));
            let bounds = origin.clone();
            let target = target.clone();
            let select = move |s: &mut Studio, pos: Point<Pixels>, w: &mut Window, cx: &mut Context<Studio>| {
                let b = bounds.get();
                if b.size.width <= px(0.) || b.size.height <= px(0.) {
                    return;
                }
                let p = pos - b.origin;
                let next = color.pick(hue, p.x / b.size.width, p.y / b.size.height);
                s.edit_lighting(&target, count, index, Change::Pick(next), w, cx);
            };
            let drag = field.drag.clone();
            let start = drag.clone();
            let stop = drag.clone();
            let outside = drag.clone();
            let down = select.clone();
            let view = cx.weak_entity();
            // The pointer can overshoot the edges while dragging to black,
            // white or full saturation. Only follow a drag begun on this pad.
            let track = canvas(
                move |b, _, _| origin.set(b),
                move |_, _, w, _| {
                    w.on_mouse_event(move |e: &MouseMoveEvent, phase, w, cx| {
                        if !phase.capture() || drag.get() != Some(hue) {
                            return;
                        }
                        if e.pressed_button == Some(MouseButton::Left) {
                            let _ = view.update(cx, |s, cx| select(s, e.position, w, cx));
                        } else {
                            drag.set(None);
                        }
                    });
                },
            );
            div()
                .relative()
                .w_full()
                .h(px(height))
                .flex_shrink_0()
                .id(id)
                .test_support()
                .aria_label(name)
                .cursor_pointer()
                .child(surface)
                .child(track.absolute().inset_0())
                .child(
                    div()
                        .absolute()
                        .left(relative(x))
                        .top(relative(y))
                        .ml(px(-7.))
                        .mt(px(-7.))
                        .size(px(14.))
                        .rounded_full()
                        .border_2()
                        .border_color(rgb(0xffffff))
                        .shadow_md()
                        .bg(if hue { hsla(color.hue.fract(), 1., 0.5, 1.) } else { Hsla::from(rgb(color.rgb())) }),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                        start.set(Some(hue));
                        down(s, e.position, w, cx);
                    }),
                )
                .on_mouse_up(MouseButton::Left, move |_, _, _| stop.set(None))
                .on_mouse_up_out(MouseButton::Left, move |_, _, _| outside.set(None))
        };
        col().gap(px(12.)).child(control(false)).child(control(true))
    }
}

#[cfg(test)]
mod tests {
    use super::{Color, SWATCHES};
    #[test]
    fn lighting_picker_round_trips_colors_and_keeps_hue_on_gray() {
        for c in SWATCHES.into_iter().chain([0, 0x010101, 0xff0080, 0x123456, 0x778899]) {
            assert_eq!(Color::from_rgb(c, Color::default()).rgb(), c);
        }
        let blue = Color::from_rgb(0x0000ff, Color::default());
        let gray = Color::from_rgb(0x808080, blue);
        assert_eq!(gray.pick(false, 1., 0.).rgb(), 0x0000ff);
        assert_eq!(blue.pick(true, 0., 0.).rgb(), 0xff0000);
    }
}
