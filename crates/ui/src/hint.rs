//! A small sign that says more when it is pressed. What everybody has to know
//! is said without it.

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{ActiveTheme as _, Icon, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{Anchor, App, ElementId, FontWeight, SharedString, div};

use crate::look::{dp, gives_way};

pub fn hint(id: &'static str, title: &'static str, text: &'static str, cx: &App) -> Popover {
    let icon = Icon::from(IconName::Info).text_color(cx.theme().muted_foreground);
    sign(id.into(), icon, title, text)
}

/// Beside something that is not as it should be.
pub fn alarm(id: ElementId, title: &'static str, text: &'static str, cx: &App) -> Popover {
    let icon = Icon::from(IconName::TriangleAlert).text_color(cx.theme().danger);
    sign(id, icon, title, text)
}

fn sign(id: ElementId, icon: Icon, title: &'static str, text: &'static str) -> Popover {
    let bubble = (SharedString::from(id.to_string()), 0usize);
    let sign = Button::new(id)
        .active(gives_way)
        .ghost()
        .accessibility_label(title)
        .size(dp(24.))
        .p_0()
        .rounded_full()
        .child(icon.size(dp(16.)));
    Popover::new(bubble)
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
