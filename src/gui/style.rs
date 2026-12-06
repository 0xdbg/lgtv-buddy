use gpui::{Div, FontWeight, ParentElement, Styled, div, px, rgb};

pub const CANVAS: u32 = 0xf2f3ef;
pub const PAPER: u32 = 0xfdfdfb;
pub const INK: u32 = 0x18251e;
pub const MUTED: u32 = 0x536459;
pub const BORDER: u32 = 0xdce3da;
pub const GREEN: u32 = 0x21533c;
pub const TINT: u32 = 0xe4eee4;
pub const RAIL: u32 = 0xe8ebe5;
pub const DARK: u32 = 0x1b2b23;
pub const MINT: u32 = 0xb5e1b5;
pub const RED: u32 = 0x943d32;

pub fn column() -> Div {
    div().flex().flex_col()
}

pub fn row() -> Div {
    div().flex().flex_row().items_center()
}

pub fn caption(text: impl Into<gpui::SharedString>) -> Div {
    div()
        .text_size(px(13.))
        .text_color(rgb(MUTED))
        .child(text.into())
}

pub fn label(text: impl Into<gpui::SharedString>) -> Div {
    div()
        .text_size(px(14.))
        .font_weight(FontWeight::MEDIUM)
        .child(text.into())
}

pub fn card() -> Div {
    column()
        .min_w_0()
        .bg(rgb(PAPER))
        .border_1()
        .border_color(rgb(BORDER))
        .rounded(px(18.))
        .p(px(20.))
        .gap(px(14.))
}

pub fn section_title(text: &'static str) -> Div {
    div()
        .text_size(px(19.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}

pub fn horizontal_rule() -> Div {
    div().h(px(1.)).bg(rgb(BORDER)).w_full()
}
