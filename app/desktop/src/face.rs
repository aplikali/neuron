//! Small, pre-rendered overlays use the same SVG contours as the hardware illustration.
//! Alpha testing keeps adjacent angled keys independent even where their layout boxes overlap.
use super::*;
use gpui_kit::base::TestSupportExt;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

#[derive(Clone)]
pub(super) struct Face {
    pub center: (f32, f32),
    size: (f32, f32),
    lit: Arc<RenderImage>,
    bound: Arc<RenderImage>,
}

impl Face {
    // Identical faces in a row or column share both textures. Discard the SVG strings
    // and the lookup table once the device has been built.
    pub fn builder(renderer: &SvgRenderer) -> impl FnMut((f32, f32), (u16, u16), String) -> Self + '_ {
        let mut cache = HashMap::new();
        move |center, (w, h), outline| {
            let face = cache
                .entry((w, h, outline))
                .or_insert_with_key(|(_, _, svg)| Self::render(renderer, (w as f32, h as f32), svg));
            Self { center, ..face.clone() }
        }
    }

    fn render(renderer: &SvgRenderer, size: (f32, f32), shape: &str) -> Self {
        let (w, h) = size;
        let render = |paint: &str| {
            let svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="{} {} {w} {h}">
                <linearGradient id="lit" x1="0" y1="0" x2=".35" y2="1">
                    <stop stop-color="#ffffff"/><stop offset="1" stop-color="#d6dae4"/>
                </linearGradient>
                <g {paint} stroke-linejoin="round" stroke-width="1.5">{shape}</g>
            </svg>"##,
                -w / 2.,
                -h / 2.
            );
            renderer.render_single_frame(svg.as_bytes(), 1.5).unwrap()
        };
        Self {
            center: (0., 0.),
            size,
            lit: render(r##"fill="url(#lit)" stroke="#ffffff""##),
            bound: render(r##"fill="#bbcae5" fill-opacity=".21" stroke="#bcc3d2""##),
        }
    }
}

fn inside(mask: &RenderImage, bounds: Bounds<Pixels>, pos: Point<Pixels>) -> bool {
    if !bounds.contains(&pos) {
        return false;
    }
    let p = pos - bounds.origin;
    let size = mask.size(0);
    let (w, h) = (usize::from(size.width), usize::from(size.height));
    let x = ((p.x / bounds.size.width) * w as f32) as usize;
    let y = ((p.y / bounds.size.height) * h as f32) as usize;
    x < w && y < h && mask.as_bytes(0).unwrap()[4 * (y * w + x) + 3] >= 128
}

impl Studio {
    pub(super) fn face_layer(&self, tiles: Vec<(usize, &Face, Div)>, scale: f32, cx: &Context<Self>) -> Stateful<Div> {
        let boxes = Rc::new(RefCell::new(Vec::new()));
        let masks = Rc::new(tiles.iter().map(|(i, f, _)| (*i, f.lit.clone())).collect::<Vec<_>>());
        let hit = {
            let boxes = boxes.clone();
            let masks = masks.clone();
            move |pos: Point<Pixels>| {
                masks.iter().zip(boxes.borrow().iter()).find_map(|((i, mask), b)| inside(mask, *b, pos).then_some(*i))
            }
        };
        let mut layer = div()
            .absolute()
            .size_full()
            .on_children_prepainted(move |children, _, _| *boxes.borrow_mut() = children)
            .id("faces")
            .on_mouse_move(cx.listener({
                let hit = hit.clone();
                let masks = masks.clone();
                move |s, ev: &MouseMoveEvent, _, cx| {
                    let next = hit(ev.position);
                    if next != s.hovered && (next.is_some() || masks.iter().any(|(i, _)| s.hovered == Some(*i))) {
                        s.hovered = next;
                        cx.notify();
                    }
                }
            }))
            .on_hover(cx.listener(move |s, inside: &bool, _, cx| {
                if !inside && masks.iter().any(|(i, _)| s.hovered == Some(*i)) {
                    s.hovered = None;
                    cx.notify();
                }
            }));
        for (i, face, legend) in tiles {
            let (w, h) = face.size;
            let (x, y) = face.center;
            let active = self.control_lit(i);
            let assigned = self.session.visible_binding(i).is_some() || self.session.native_change(i).is_some();
            let image = if active {
                Some(&face.lit)
            } else if assigned {
                Some(&face.bound)
            } else {
                None
            };
            let name = self.session.controls()[i].name.clone();
            let value = self.session.visible_label(i);
            let tip = if name == value { name.clone() } else { format!("{name} · {value}") };
            let hit = hit.clone();
            layer = layer.child(
                row()
                    .id(("tile", i))
                    .test_support()
                    .role(Role::Button)
                    .aria_label(name)
                    .aria_selected(self.control_selected(i))
                    .when(!self.session.unit().kind.is_mouse(), |d| d.children(self.control_anchor(i)))
                    .absolute()
                    .left(px((x - w / 2.) * scale))
                    .top(px((y - h / 2.) * scale))
                    .w(px(w * scale))
                    .h(px(h * scale))
                    .justify_center()
                    .when(self.hovered == Some(i), |d| {
                        d.cursor_pointer().tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                    })
                    .on_click(cx.listener(move |s, event: &ClickEvent, w, cx| {
                        // Adjacent boxes overlap. Only the owner of the opaque shape handles the press.
                        if matches!(event, ClickEvent::Keyboard(_)) || hit(event.position()) == Some(i) {
                            s.pick_control(i, w, cx);
                            cx.notify();
                        }
                    }))
                    .when_some(image, |d, image| d.child(img(image.clone()).absolute().size_full()))
                    .child(legend),
            );
        }
        layer
    }
}
