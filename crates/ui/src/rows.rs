//! Rows that stand right on the landscape: the channels, and the tabs of the
//! settings in their place.

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::{ActiveTheme as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{App, FontWeight, Window, div};

use crate::look::{self, dp};
use crate::motion::slide;

/// How high a row is, and how far from the next one.
pub const ROW: f32 = 38.;
pub const BETWEEN: f32 = 2.;

/// Lies under the open row and slides to the next one. `place` is how many rows
/// there are above it.
pub fn mark(
    id: &'static str,
    place: f32,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let now = slide(id, place, window, cx);
    // Stretches on the way, like a drop.
    let stretch = ((place - now).abs() / 4.).min(0.35);
    let height = ROW * (1. + 0.6 * stretch);
    let top = now * (ROW + BETWEEN) - (height - ROW) / 2.;
    div()
        .id(id)
        .test_support()
        .absolute()
        .top(dp(top))
        .h(dp(height))
        .left(dp(12. * stretch))
        .right(dp(12. * stretch))
        .rounded(cx.theme().radius)
        .bg(look::mark())
        .border_1()
        .border_color(look::air(cx).hover)
}

/// What the rows below have in common.
pub fn caption(words: &'static str, cx: &App) -> impl IntoElement + use<> {
    h_flex()
        .id(words)
        .test_support()
        .aria_label(words)
        .h(dp(32.))
        .text_size(dp(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(look::air(cx).faint)
        .child(words)
}
