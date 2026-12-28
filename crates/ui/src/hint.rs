//! A small sign that says more when it is pressed. What everybody has to know
//! is said without it.

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{ActiveTheme as _, Icon, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{Anchor, App, FontWeight, div};

use crate::look::{dp, gives_way};

pub fn hint(id: &'static str, title: &'static str, text: &'static str, cx: &App) -> Popover {
    let quiet = cx.theme().muted_foreground;
    let sign = Button::new(id)
        .active(gives_way)
        .ghost()
        .accessibility_label(title)
        .size(dp(24.))
        .p_0()
        .rounded_full()
        .child(Icon::from(IconName::Info).size(dp(16.)).text_color(quiet));
    Popover::new((id, 0usize))
        .anchor(Anchor::TopCenter)
        .arrow(true)
        .trigger(sign)
        .content(move |_, _, cx| {
            v_flex()
                .id("hint")
                .test_support()
                .aria_label(text)
                .w(dp(290.))
                .gap(dp(5.))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                .child(
                    div()
                        .text_size(dp(13.5))
                        .line_height(dp(20.))
                        .text_color(cx.theme().muted_foreground)
                        .child(text),
                )
        })
}
