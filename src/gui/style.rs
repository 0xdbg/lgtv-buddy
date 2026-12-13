use super::Desktop;
use gpui::{
    App, Context, Div, ElementId, FontWeight, ParentElement, SharedString, Styled, Window, div, px,
    rgb,
};
use gpui_component::{
    Icon,
    button::Button,
    theme::{Theme, ThemeMode},
};

pub const CANVAS: u32 = 0x141519;
pub const RAIL: u32 = 0x191a20;
pub const PANEL: u32 = 0x1e1f26;
pub const BORDER: u32 = 0x30313b;
pub const BUTTON: u32 = 0x30313c;
pub const TINT: u32 = 0x343047;
pub const INK: u32 = 0xf6f5fb;
pub const MUTED: u32 = 0xa6a7b6;
pub const ACCENT: u32 = 0xb9a6ff;
pub const GREEN: u32 = 0x79dcb0;
pub const RED: u32 = 0xff9898;

pub fn init(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    let theme = Theme::global_mut(cx);
    theme.radius = px(8.);
    theme.font_size = px(14.);
    theme.font_family = "Noto Sans".into();
    theme.shadow = false;
    let colors = &mut theme.colors;
    colors.primary = rgb(ACCENT).into();
    colors.primary_hover = rgb(0xcbbcff).into();
    colors.primary_active = rgb(0xa58cf5).into();
    colors.primary_foreground = rgb(0x1b1530).into();
    colors.secondary = rgb(BUTTON).into();
    colors.secondary_hover = rgb(0x40414f).into();
    colors.secondary_active = rgb(0x383949).into();
    colors.secondary_foreground = rgb(INK).into();
    colors.border = rgb(BORDER).into();
    colors.background = rgb(CANVAS).into();
    colors.foreground = rgb(INK).into();
    colors.muted_foreground = rgb(MUTED).into();
    colors.switch = rgb(0x505261).into();
    colors.switch_thumb = rgb(INK).into();
    colors.ring = rgb(ACCENT).into();
    colors.input = rgb(0x41414e).into();
}

pub fn icon(path: &'static str) -> Icon {
    Icon::default().path(path)
}

pub fn action(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    cx: &mut Context<Desktop>,
    f: impl Fn(&mut Desktop, &mut Window, &mut Context<Desktop>) + 'static,
) -> Button {
    Button::new(id)
        .label(text)
        .h(px(36.))
        .cursor_pointer()
        .on_click(cx.listener(move |desktop, _, window, cx| f(desktop, window, cx)))
}

pub fn column() -> Div {
    div().flex().flex_col()
}

pub fn row() -> Div {
    div().flex().flex_row().items_center()
}

pub fn caption(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(13.))
        .text_color(rgb(MUTED))
        .child(text.into())
}

pub fn label(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(14.))
        .font_weight(FontWeight::MEDIUM)
        .child(text.into())
}

pub fn panel() -> Div {
    column()
        .min_w_0()
        .bg(rgb(PANEL))
        .border_1()
        .border_color(rgb(BORDER))
        .rounded(px(16.))
        .p(px(22.))
        .gap(px(18.))
}

pub fn heading(text: impl Into<SharedString>, size: f32) -> Div {
    div()
        .text_size(px(size))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}

pub fn rule() -> Div {
    div().flex_shrink_0().h(px(1.)).bg(rgb(BORDER)).w_full()
}

pub fn dot(color: u32) -> Div {
    div()
        .flex_shrink_0()
        .size(px(7.))
        .rounded_full()
        .bg(rgb(color))
}

pub fn display_name(name: &str) -> String {
    name.replace(['-', '_'], " ")
}
