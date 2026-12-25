//! A theme is easier to choose by looking at it.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{App, Div, Hsla, Pixels, div, px, relative};

use super::{Look as _, Scheme, scheme};

const CORNER: Pixels = px(8.);

/// A tiny window in this theme, as large as its parent.
pub fn preview(scheme: Scheme, cx: &App) -> Div {
    match scheme {
        Scheme::System => h_flex()
            .size_full()
            .gap(px(5.))
            .children([Scheme::Day, Scheme::Glow].map(|half| window(half, false, cx))),
        scheme => window(scheme, true, cx),
    }
}

fn window(scheme: Scheme, wide: bool, cx: &App) -> Div {
    let theme = scheme::theme(scheme, cx);
    let light = scheme::light(cx);
    let accent = light.accent(scheme);
    let glass = || {
        v_flex()
            .h_full()
            .rounded(px(6.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.panel())
            .p(px(7.))
            .gap(px(7.))
    };
    let line = |part: f32, color: Hsla| div().h(px(4.)).w(relative(part)).rounded(px(2.)).bg(color);
    let (text, faint) = (theme.foreground.opacity(0.8), theme.faint().opacity(0.5));
    let message = |face: Hsla, long: f32| {
        h_flex()
            .items_start()
            .gap(px(6.))
            .child(div().size(px(13.)).flex_none().rounded_full().bg(face))
            .child(
                v_flex()
                    .flex_1()
                    .pt(px(1.))
                    .gap(px(5.))
                    .child(line(0.3, text))
                    .child(line(long, faint)),
            )
    };
    let channels = glass()
        .w(relative(0.3))
        .flex_none()
        .child(
            div()
                .w_full()
                .p(px(4.))
                .rounded(px(3.))
                .bg(theme.secondary)
                .child(line(0.7, text)),
        )
        .child(line(0.6, faint))
        .child(line(0.75, faint));
    let chat = glass()
        .flex_1()
        .child(message(accent.opacity(0.75), 0.85))
        .child(message(theme.foreground.opacity(0.35), 0.6))
        .when(wide, |chat| {
            chat.child(div().flex_1()).child(
                h_flex()
                    .gap(px(6.))
                    .child(div().h(px(12.)).flex_1().rounded(px(4.)).bg(theme.muted))
                    .child(div().size(px(12.)).flex_none().rounded(px(4.)).bg(accent)),
            )
        });
    div()
        .relative()
        .size_full()
        .rounded(CORNER)
        .bg(theme.background)
        .children(light.picture_of(scheme).map(|glow| glow.rounded(CORNER)))
        .child(
            h_flex()
                .size_full()
                .p(px(8.))
                .gap(px(6.))
                .when(wide, |window| window.child(channels))
                .child(chat),
        )
}
