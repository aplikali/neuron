use super::Studio;
use gpui_kit::base::{ObservedElement, TestSupportExt};
pub use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::{prelude::*, *};

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: u32,
    pub panel: u32,
    pub raised: u32,
    pub hover: u32,
    pub stroke: u32,
    pub text: u32,
    pub sub: u32,
    pub dim: u32,
    pub accent: u32,
    pub tint: u32,
    pub green: u32,
}
pub const DARK: Palette = Palette {
    bg: 0x101114,
    panel: 0x18191d,
    raised: 0x222429,
    hover: 0x2d3037,
    stroke: 0x303238,
    text: 0xf3f4f6,
    sub: 0xb6bac3,
    dim: 0x90959f,
    accent: 0xf3f4f6,
    tint: 0x2a2c32,
    green: 0x6fd6aa,
};
pub const LIGHT: Palette = Palette {
    bg: 0xf2f3f5,
    panel: 0xffffff,
    raised: 0xf2f3f6,
    hover: 0xe6e8ed,
    stroke: 0xd9dce2,
    text: 0x1b1d21,
    sub: 0x494e58,
    dim: 0x656b76,
    accent: 0x191b21,
    tint: 0xe6e8ed,
    green: 0x107448,
};

pub fn row() -> Div {
    div().flex().flex_row().items_center()
}
pub fn col() -> Div {
    div().flex().flex_col()
}
pub fn gap() -> Div {
    div().flex_1()
}
pub fn text(s: impl Into<SharedString>, size: f32, color: u32) -> Div {
    div().text_size(px(size)).line_height(px(size + 5.)).text_color(rgb(color)).child(s.into())
}
pub fn bold(s: impl Into<SharedString>, size: f32, color: u32) -> Div {
    text(s, size, color).font_weight(FontWeight::SEMIBOLD)
}
pub fn icon(name: &str, size: f32, color: u32) -> Svg {
    let path = format!("icons/{name}.svg");
    #[cfg(test)]
    {
        use std::{collections::HashSet, sync::LazyLock};
        static ICONS: LazyLock<HashSet<SharedString>> =
            LazyLock::new(|| assets::AllAssets.list("icons/").unwrap().into_iter().collect());
        assert!(ICONS.contains(path.as_str()), "Missing icon: {path}");
    }
    svg().path(path).size(px(size)).flex_shrink_0().text_color(rgb(color))
}
pub fn line(t: Palette) -> Div {
    div().w_full().h(px(1.)).bg(rgb(t.stroke)).flex_shrink_0()
}
pub fn dot(color: u32) -> Div {
    div().size(px(6.)).rounded_full().bg(rgb(color))
}
pub fn section(title: &str, t: Palette) -> Div {
    bold(title.to_uppercase(), 11., t.dim)
}

pub fn name_input(
    id: &'static str,
    field: &Entity<super::InputState>,
    label: &'static str,
) -> ObservedElement<Stateful<Div>> {
    use gpui_kit::component::input::{Escape, Input};
    let name = field.clone();
    div()
        // The default input action unmarks text and then propagates Escape to
        // the dialog. Check the current composition before that action runs.
        .capture_action(move |_: &Escape, w, cx| {
            if name.read(cx).is_composing() {
                name.update(cx, |f, cx| f.unmark_text(w, cx));
                cx.stop_propagation();
            }
        })
        .id(id)
        .test_support()
        .child(Input::new(field).aria_label(label))
}

pub fn button(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    cx: &Context<Studio>,
    callback: impl Fn(&mut Studio, &mut Window, &mut Context<Studio>) + 'static,
) -> ObservedElement<Stateful<Div>> {
    button_with_click(id, name, cx, move |studio, _, w, cx| callback(studio, w, cx))
}
pub fn button_with_click(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    cx: &Context<Studio>,
    callback: impl Fn(&mut Studio, &ClickEvent, &mut Window, &mut Context<Studio>) + 'static,
) -> ObservedElement<Stateful<Div>> {
    row()
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(name)
        .cursor_pointer()
        .flex_shrink_0()
        .rounded(px(8.))
        .gap(px(8.))
        .justify_center()
        .on_click(cx.listener(move |studio, event, w, cx| {
            callback(studio, event, w, cx);
            cx.notify();
        }))
}

/// Exclusive choices use the same contrast as the Neuron/device switch.
/// Keep live status colors independent of the selected value.
pub fn segments(t: Palette) -> Div {
    row().flex_shrink_0().gap(px(3.)).rounded(px(10.)).p(px(3.)).bg(rgb(t.panel)).border_1().border_color(rgb(t.stroke))
}

impl Palette {
    pub fn segment_ink(self, selected: bool) -> u32 {
        if selected { self.bg } else { self.sub }
    }
}

pub fn segment(
    t: Palette,
    selected: bool,
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    cx: &Context<Studio>,
    callback: impl Fn(&mut Studio, &mut Window, &mut Context<Studio>) + 'static,
) -> ObservedElement<Stateful<Div>> {
    segment_with_enabled(t, selected, true, id, name, cx, callback)
}

pub fn segment_with_enabled(
    t: Palette,
    selected: bool,
    enabled: bool,
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    cx: &Context<Studio>,
    callback: impl Fn(&mut Studio, &mut Window, &mut Context<Studio>) + 'static,
) -> ObservedElement<Stateful<Div>> {
    segment_with_click(t, selected, enabled, id, name, cx, move |s, _, w, cx| callback(s, w, cx))
}

pub fn segment_with_click(
    t: Palette,
    selected: bool,
    enabled: bool,
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    cx: &Context<Studio>,
    callback: impl Fn(&mut Studio, &ClickEvent, &mut Window, &mut Context<Studio>) + 'static,
) -> ObservedElement<Stateful<Div>> {
    button_with_click(id, name, cx, move |s, event, w, cx| {
        if enabled {
            callback(s, event, w, cx);
        }
    })
    .aria_selected(selected)
    .h(px(32.))
    .when(selected, |d| d.bg(rgb(t.text)))
    .when(!enabled, |d| d.cursor_default())
    .when(enabled && !selected, |d| d.hover(move |d| d.bg(rgb(t.hover))))
}

pub fn tool(
    id: &'static str,
    desc: &'static str,
    t: Palette,
    cx: &Context<Studio>,
    callback: impl Fn(&mut Studio, &mut Window, &mut Context<Studio>) + 'static,
) -> ObservedElement<Stateful<Div>> {
    button(id, desc, cx, callback)
        .size(px(32.))
        .hover(move |s| s.bg(rgb(t.hover)))
        .child(icon(id, 16., t.sub))
        .tooltip(move |w, cx| Tooltip::new(desc).build(w, cx))
}
